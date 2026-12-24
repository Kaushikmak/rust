use librespot_playback::{
    audio_backend::{Sink, SinkError, SinkResult},
    convert::Converter,
    decoder::AudioPacket,
};
use std::{
    io::Write,
    process::{Child, ChildStdin, Command, Stdio},
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone)]
pub struct AudioDevice {
    pub id: Option<String>,
    pub label: String,
    pub backend: &'static str,
}

pub fn list_audio_devices() -> Vec<AudioDevice> {
    let mut devices = vec![AudioDevice {
        id: None,
        label: "System Default Output".to_string(),
        backend: detect_backend_name(),
    }];

    if command_exists("pw-dump") {
        if let Ok(output) = Command::new("pw-dump").output() {
            if output.status.success() {
                if let Ok(json) = serde_json::from_slice::<serde_json::Value>(&output.stdout) {
                    if let Some(arr) = json.as_array() {
                        for obj in arr {
                            let props = &obj["info"]["props"];
                            if props["media.class"].as_str() == Some("Audio/Sink") {
                                let name = props["node.name"].as_str();
                                let desc = props["node.description"]
                                    .as_str()
                                    .or_else(|| props["node.nick"].as_str())
                                    .or(name);
                                if let (Some(name), Some(desc)) = (name, desc) {
                                    devices.push(AudioDevice {
                                        id: Some(name.to_string()),
                                        label: desc.to_string(),
                                        backend: "PipeWire",
                                    });
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if devices.len() == 1 && command_exists("aplay") {
        if let Ok(output) = Command::new("aplay").arg("-l").output() {
            let text = String::from_utf8_lossy(&output.stdout);
            for line in text.lines() {
                if line.starts_with("card ") {
                    if let Some(card_part) = line.split(':').next() {
                        let card_num = card_part.trim_start_matches("card ").trim();
                        let label = line.split(':').nth(1).unwrap_or(line).trim().to_string();
                        devices.push(AudioDevice {
                            id: Some(format!("plughw:{card_num},0")),
                            label,
                            backend: "ALSA",
                        });
                    }
                }
            }
        }
    }

    devices
}

fn command_exists(bin: &str) -> bool {
    Command::new("which")
        .arg(bin)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn detect_backend_name() -> &'static str {
    if command_exists("pw-play") {
        "PipeWire"
    } else if command_exists("aplay") {
        "ALSA"
    } else {
        "None"
    }
}

/// Lightweight local PCM sink piping librespot's decoded 44.1kHz stereo S16_LE audio
/// directly to `pw-play` (PipeWire) or `aplay` (ALSA).
/// Avoids compile-time `libasound2-dev` dependency while supporting instant pause/stop
/// and live local output device switching.
// ponytail: subprocess PCM pipe instead of native cpal/rodio; add optional rodio feature if sub-20ms latency or Windows/macOS support is needed.
pub struct SubprocessSink {
    target_device: Arc<Mutex<Option<String>>>,
    active_target: Option<String>,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    byte_buf: Vec<u8>,
}

impl SubprocessSink {
    pub fn new(target_device: Arc<Mutex<Option<String>>>) -> Self {
        Self {
            target_device,
            active_target: None,
            child: None,
            stdin: None,
            byte_buf: Vec::with_capacity(8192),
        }
    }

    fn current_target(&self) -> Option<String> {
        self.target_device.lock().ok().and_then(|g| g.clone())
    }

    fn spawn_player(&mut self, target: Option<&str>) -> SinkResult<()> {
        self.kill_player();

        let mut cmd = if command_exists("pw-play") {
            let mut c = Command::new("pw-play");
            c.args([
                "--raw",
                "--format=s16",
                "--rate=44100",
                "--channels=2",
                "--latency=100ms",
            ]);
            if let Some(dev) = target {
                c.arg(format!("--target={dev}"));
            }
            c.arg("-");
            c
        } else if command_exists("aplay") {
            let mut c = Command::new("aplay");
            c.args(["-q", "-f", "S16_LE", "-r", "44100", "-c", "2", "-t", "raw"]);
            if let Some(dev) = target {
                c.args(["-D", dev]);
            }
            c
        } else {
            return Err(SinkError::NotConnected(
                "Neither `pw-play` nor `aplay` found in PATH".to_string(),
            ));
        };

        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| SinkError::ConnectionRefused(format!("failed to spawn audio sink: {e}")))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| SinkError::ConnectionRefused("failed to open sink stdin".to_string()))?;

        self.stdin = Some(stdin);
        self.child = Some(child);
        self.active_target = target.map(ToOwned::to_owned);
        Ok(())
    }

    fn kill_player(&mut self) {
        self.stdin.take();
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for SubprocessSink {
    fn drop(&mut self) {
        self.kill_player();
    }
}

impl Sink for SubprocessSink {
    fn start(&mut self) -> SinkResult<()> {
        let target = self.current_target();
        self.spawn_player(target.as_deref())
    }

    fn stop(&mut self) -> SinkResult<()> {
        self.kill_player();
        Ok(())
    }

    fn write(&mut self, packet: AudioPacket, converter: &mut Converter) -> SinkResult<()> {
        let desired = self.current_target();
        if self.stdin.is_none() || self.active_target != desired {
            self.spawn_player(desired.as_deref())?;
        }

        let bytes = match packet {
            AudioPacket::Samples(samples) => {
                let s16 = converter.f64_to_s16(&samples);
                self.byte_buf.clear();
                self.byte_buf.reserve(s16.len() * 2);
                for sample in s16 {
                    self.byte_buf.extend_from_slice(&sample.to_le_bytes());
                }
                self.byte_buf.as_slice()
            }
            AudioPacket::Raw(raw) => {
                self.byte_buf = raw;
                self.byte_buf.as_slice()
            }
        };

        if let Some(stdin) = self.stdin.as_mut() {
            if let Err(e) = stdin.write_all(bytes) {
                // Retry once if pipe died (e.g. audio device hot-swapped).
                self.spawn_player(desired.as_deref())?;
                if let Some(stdin) = self.stdin.as_mut() {
                    stdin
                        .write_all(bytes)
                        .map_err(|e2| SinkError::OnWrite(format!("{e}; retry failed: {e2}")))?;
                }
            }
        }
        Ok(())
    }
}
