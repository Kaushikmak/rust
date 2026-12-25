use std::{
    f32::consts::PI,
    io::Read,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

pub const BAND_COUNT: usize = 32;
const FFT_SIZE: usize = 1024;
const HOP_SIZE: usize = 512;
const SAMPLE_RATE: f32 = 22_050.0;

#[derive(Debug, Clone)]
struct SpectrumSnapshot {
    bands: [f32; BAND_COUNT],
    peak_env: f32,
    last_signal_at: Option<Instant>,
}

impl Default for SpectrumSnapshot {
    fn default() -> Self {
        Self {
            bands: [0.0; BAND_COUNT],
            peak_env: 0.08,
            last_signal_at: None,
        }
    }
}

/// Captures live PipeWire sink-monitor audio via `pw-record` and computes
/// 32 log-spaced FFT bands using a pure-Rust radix-2 Cooley-Tukey FFT.
/// Zero extra crates or C dev headers required.
#[derive(Clone)]
pub struct AudioSpectrum {
    state: Arc<Mutex<SpectrumSnapshot>>,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl AudioSpectrum {
    pub fn start(target_sink: Option<String>) -> Self {
        let state = Arc::new(Mutex::new(SpectrumSnapshot::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let bg_state = state.clone();
        let bg_stop = stop.clone();
        let bg_child = child.clone();

        thread::Builder::new()
            .name("synthtui-spectrum".to_string())
            .spawn(move || run_capture_loop(bg_state, bg_stop, bg_child, target_sink))
            .ok();

        Self { state, stop, child }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Ok(mut guard) = self.child.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }

    /// Returns the live smoothed FFT bands (32 log-spaced frequencies) from real
    /// PipeWire sink-monitor audio, or `None` when silent (bars settle flat — never fake waves).
    pub fn live_bands(&self) -> Option<[f32; BAND_COUNT]> {
        let guard = self.state.lock().ok()?;
        let last = guard.last_signal_at?;
        if last.elapsed().as_millis() > 1_200 {
            return None;
        }
        Some(guard.bands)
    }
}

impl Drop for AudioSpectrum {
    fn drop(&mut self) {
        // Only terminate the monitor process when the last handle drops.
        if Arc::strong_count(&self.child) == 1 {
            self.stop();
        }
    }
}

fn spawn_pw_monitor(target_sink: Option<&str>) -> Option<Child> {
    let mut cmd = Command::new("pw-record");
    cmd.args([
        "--raw",
        "--format=s16",
        "--rate=22050",
        "--channels=1",
        "--latency=25ms",
        "-P",
        "{ stream.capture.sink = true }",
    ]);
    if let Some(sink) = target_sink {
        cmd.args(["--target", sink]);
    }
    cmd.arg("-")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    cmd.spawn().ok()
}

fn run_capture_loop(
    state: Arc<Mutex<SpectrumSnapshot>>,
    stop: Arc<AtomicBool>,
    child_slot: Arc<Mutex<Option<Child>>>,
    target_sink: Option<String>,
) {
    let mut child = match spawn_pw_monitor(target_sink.as_deref()) {
        Some(c) => c,
        None => return,
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    };
    if let Ok(mut guard) = child_slot.lock() {
        *guard = Some(child);
    } else {
        let _ = child.kill();
        let _ = child.wait();
        return;
    }

    if stop.load(Ordering::Relaxed) {
        if let Ok(mut guard) = child_slot.lock() {
            if let Some(mut c) = guard.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
        return;
    }

    let window = hann_window(FFT_SIZE);
    let mut hop_raw = vec![0u8; HOP_SIZE * 2];
    let mut ring = vec![0.0f32; FFT_SIZE];
    let mut samples = vec![0.0f32; FFT_SIZE];
    let mut smoothed = [0.0f32; BAND_COUNT];
    let mut peak_env = 0.04f32;

    while !stop.load(Ordering::Relaxed) {
        if stdout.read_exact(&mut hop_raw).is_err() {
            break;
        }
        // Shift sliding window by HOP_SIZE (50% overlap -> ~43 FFT updates/sec).
        ring.copy_within(HOP_SIZE..FFT_SIZE, 0);
        let mut rms_sq = 0.0f32;
        for (i, chunk) in hop_raw.chunks_exact(2).enumerate() {
            let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f32 / i16::MAX as f32;
            rms_sq += s * s;
            ring[FFT_SIZE - HOP_SIZE + i] = s;
        }
        for i in 0..FFT_SIZE {
            samples[i] = ring[i] * window[i];
        }
        let rms = (rms_sq / HOP_SIZE as f32).sqrt();
        let raw_bands = compute_log_bands(&samples, SAMPLE_RATE);

        let frame_peak = raw_bands.iter().copied().fold(0.0f32, f32::max);
        if frame_peak > peak_env {
            peak_env = peak_env * 0.45 + frame_peak * 0.55;
        } else {
            peak_env = (peak_env * 0.975).max(0.04);
        }

        let has_signal = rms > 0.0008 || frame_peak > 0.008;
        for (dst, &val) in smoothed.iter_mut().zip(raw_bands.iter()) {
            let norm = if has_signal {
                (val / peak_env).clamp(0.0, 1.0).powf(0.65)
            } else {
                0.0
            };
            // Snappy attack on beats/transients, smooth musical decay.
            if norm > *dst {
                *dst = *dst * 0.25 + norm * 0.75;
            } else {
                *dst = *dst * 0.80 + norm * 0.20;
            }
        }

        if let Ok(mut guard) = state.lock() {
            guard.bands = smoothed;
            guard.peak_env = peak_env;
            if has_signal {
                guard.last_signal_at = Some(Instant::now());
            }
        }
    }

    if let Ok(mut guard) = child_slot.lock() {
        if let Some(mut c) = guard.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn hann_window(n: usize) -> Vec<f32> {
    if n <= 1 {
        return vec![1.0; n];
    }
    let denom = (n - 1) as f32;
    (0..n)
        .map(|i| 0.5 * (1.0 - (2.0 * PI * i as f32 / denom).cos()))
        .collect()
}

/// Computes `BAND_COUNT` log-spaced magnitude bands from a windowed real signal.
pub fn compute_log_bands(samples: &[f32], sample_rate: f32) -> [f32; BAND_COUNT] {
    let n = samples.len();
    assert!(n.is_power_of_two() && n >= 4);

    let mut re = samples.to_vec();
    let mut im = vec![0.0f32; n];
    fft_in_place(&mut re, &mut im);

    let half = n / 2;
    let bin_hz = sample_rate / n as f32;
    let f_min = 40.0f32;
    let f_max = (sample_rate * 0.45).max(f_min + 1.0);
    let ratio = (f_max / f_min).powf(1.0 / BAND_COUNT as f32);

    let mut bands = [0.0f32; BAND_COUNT];
    for (b, slot) in bands.iter_mut().enumerate() {
        let lo_hz = f_min * ratio.powi(b as i32);
        let hi_hz = f_min * ratio.powi(b as i32 + 1);
        let center_hz = (lo_hz * hi_hz).sqrt();
        let lo_f = lo_hz / bin_hz;
        let hi_f = hi_hz / bin_hz;
        let lo = (lo_f.floor() as usize).clamp(1, half - 1);
        let hi = (hi_f.ceil() as usize).clamp(lo + 1, half);
        let mut sum = 0.0f32;
        for k in lo..hi {
            sum += (re[k] * re[k] + im[k] * im[k]).sqrt();
        }
        // Subtle treble tilt so hi-hats/vocals balance naturally against louder bass.
        let tilt = (center_hz / 300.0).sqrt().clamp(0.7, 2.2);
        let avg = (sum / (hi - lo) as f32) * tilt;
        *slot = avg / (n as f32 * 0.22);
    }
    bands
}

fn fft_in_place(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    // Bit-reversal permutation.
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * PI / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let half = len / 2;
        let mut start = 0usize;
        while start < n {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..half {
                let u_re = re[start + k];
                let u_im = im[start + k];
                let v_re = re[start + k + half] * w_re - im[start + k + half] * w_im;
                let v_im = re[start + k + half] * w_im + im[start + k + half] * w_re;
                re[start + k] = u_re + v_re;
                im[start + k] = u_im + v_im;
                re[start + k + half] = u_re - v_re;
                im[start + k + half] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            start += len;
        }
        len <<= 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_440hz_sine_in_expected_band() {
        let window = hann_window(FFT_SIZE);
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|i| (2.0 * PI * 440.0 * i as f32 / SAMPLE_RATE).sin() * window[i])
            .collect();
        let bands = compute_log_bands(&samples, SAMPLE_RATE);
        let (peak_idx, &peak_val) = bands
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap();
        // 440 Hz on 45..7360 Hz log scale sits around band 13-16.
        assert!(
            (10..=18).contains(&peak_idx),
            "expected peak near 440Hz band, got idx={peak_idx} val={peak_val}"
        );
        assert!(peak_val > 0.3, "expected strong sine peak, got {peak_val}");
    }
}
