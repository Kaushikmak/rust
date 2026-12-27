(() => {
  'use strict';

  // Exact palettes from src/palette.rs
  const PALETTES = {
    aurora: [
      [128, 214, 202],
      [132, 208, 232],
      [138, 218, 176],
      [152, 162, 228],
      [148, 222, 208],
      [168, 202, 236],
    ],
    cyberpunk: [
      [255, 62, 165],
      [0, 232, 255],
      [232, 255, 82],
      [176, 86, 255],
      [255, 118, 72],
      [92, 186, 255],
    ],
  };

  const TRACKS = [
    {
      title: 'Blinding Lights',
      artist: 'The Weeknd',
      durationSec: 200,
      coverPalette: [
        [224, 52, 56],
        [235, 152, 62],
        [152, 188, 134],
        [68, 146, 176],
        [210, 74, 112],
        [242, 198, 92],
      ],
      lyrics: [
        "I've been tryna call",
        "I've been on my own for long enough",
        'Maybe you can show me how to love, maybe',
        "I said, ooh, I'm blinded by the lights",
        "No, I can't sleep until I feel your touch",
        "I said, ooh, I'm drowning in the night",
        "Oh, when I'm like this, you're the one I trust",
      ],
    },
    {
      title: 'Midnight City',
      artist: 'M83',
      durationSec: 243,
      coverPalette: [
        [192, 82, 214],
        [64, 162, 235],
        [255, 112, 142],
        [114, 96, 238],
        [92, 208, 228],
        [238, 178, 96],
      ],
      lyrics: [
        'Waiting in a car',
        'Waiting for a ride in the dark',
        'The night city grows',
        'Look at the horizon glow',
        'Waiting in a car',
        'Waiting for a ride in the dark',
        'Drinking in the lounge',
      ],
    },
    {
      title: 'Resonance',
      artist: 'HOME',
      durationSec: 212,
      coverPalette: [
        [242, 128, 72],
        [238, 86, 148],
        [124, 94, 218],
        [72, 188, 198],
        [248, 206, 112],
        [152, 124, 232],
      ],
      lyrics: [
        '♪ Instrumental synthwave track ♪',
        'Live PipeWire FFT reacts to real frequencies',
        '22.05 kHz · N = 1024 Hann window',
        '32 log-spaced bands from 40 Hz to 9.9 kHz',
        'Zero fake bars when local audio is silent',
        'Calm ambient wave when playing on remote device',
        '♪ ♪ ♪',
      ],
    },
    {
      title: 'Instant Crush',
      artist: 'Daft Punk, Julian Casablancas',
      durationSec: 337,
      coverPalette: [
        [142, 164, 212],
        [204, 184, 148],
        [88, 126, 188],
        [188, 116, 128],
        [112, 184, 182],
        [222, 210, 176],
      ],
      lyrics: [
        "I didn't want to be the one to forget",
        'I thought of everything I never regret',
        'A little time with you is all that I get',
        "That's all we need because it's all we can take",
        'One thing I never see the same when you are round',
        "I don't believe in him, his lips on the ground",
        'I wanna take you anywhere like maybe we can',
      ],
    },
  ];

  const DEVICES = [
    { id: 'soloist', name: 'synthTUI', kind: 'Connect · Speaker · Local Soloist', remote: false, supportsVolume: true, vol: 'VOL 82%' },
    { id: 'phone', name: 'Nothing Phone (1)', kind: 'Connect · Smartphone', remote: true, supportsVolume: false, vol: 'VOL ---' },
    { id: 'web', name: 'Web Player (Chrome)', kind: 'Connect · Computer', remote: true, supportsVolume: true, vol: 'VOL 65%' },
  ];

  const THEMES = ['cover', 'aurora', 'cyberpunk', 'off'];
  const THEME_LABELS = { cover: 'Cover Art', aurora: 'Aurora', cyberpunk: 'Cyberpunk', off: 'Off' };

  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

  const state = {
    theme: 'cover',
    trackIdx: 0,
    deviceId: 'soloist',
    playing: !reducedMotion.matches,
    progressSec: 88,
  };

  // DOM refs
  const root = document.documentElement;
  const announcer = document.getElementById('announcer');
  const canvas = document.getElementById('fft-canvas');
  const ctx = canvas.getContext('2d');
  const themeButtons = [...document.querySelectorAll('.pill-btn[data-theme]')];
  const playToggle = document.getElementById('play-toggle');
  const chromeTitle = document.getElementById('chrome-title');
  const chromeMeta = document.getElementById('chrome-meta');
  const trackRowsEl = document.getElementById('track-rows');
  const lyricsEl = document.getElementById('lyrics-lines');
  const deviceListEl = document.getElementById('device-list');
  const npGlyph = document.getElementById('np-glyph');
  const npTitle = document.getElementById('np-title');
  const npArtist = document.getElementById('np-artist');
  const npDeviceBadge = document.getElementById('np-device-badge');
  const npVol = document.getElementById('np-vol');
  const progressFill = document.getElementById('progress-fill');
  const npTime = document.getElementById('np-time');
  const npStatusText = document.getElementById('np-status-text');

  function announce(msg) {
    announcer.textContent = '';
    requestAnimationFrame(() => {
      announcer.textContent = msg;
    });
  }

  function formatTime(sec) {
    const s = Math.max(0, Math.floor(sec));
    return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
  }

  function getActivePalette() {
    if (state.theme === 'aurora') return PALETTES.aurora;
    if (state.theme === 'cyberpunk') return PALETTES.cyberpunk;
    return TRACKS[state.trackIdx].coverPalette;
  }

  function currentDevice() {
    return DEVICES.find((d) => d.id === state.deviceId) || DEVICES[0];
  }

  let fromPalette = getActivePalette().map((c) => [...c]);
  let targetPalette = getActivePalette().map((c) => [...c]);
  let paletteMixStart = performance.now();

  function setTargetPalette(next) {
    fromPalette = sampleCurrentPalette();
    targetPalette = next.map((c) => [...c]);
    paletteMixStart = performance.now();
    ensureLoop();
    const a = next[0];
    const b = next[1];
    const c = next[2];
    if (state.theme === 'off') {
      root.style.setProperty('--glow-a', 'rgb(40, 48, 44)');
      root.style.setProperty('--glow-b', 'rgb(40, 48, 44)');
      root.style.setProperty('--glow-c', 'rgb(40, 48, 44)');
    } else {
      root.style.setProperty('--glow-a', `rgb(${a[0]}, ${a[1]}, ${a[2]})`);
      root.style.setProperty('--glow-b', `rgb(${b[0]}, ${b[1]}, ${b[2]})`);
      root.style.setProperty('--glow-c', `rgb(${c[0]}, ${c[1]}, ${c[2]})`);
    }
  }

  function sampleCurrentPalette() {
    const t = Math.min(1, (performance.now() - paletteMixStart) / 900);
    return targetPalette.map((dst, i) => {
      const src = fromPalette[i] || dst;
      return [
        Math.round(src[0] + (dst[0] - src[0]) * t),
        Math.round(src[1] + (dst[1] - src[1]) * t),
        Math.round(src[2] + (dst[2] - src[2]) * t),
      ];
    });
  }

  // Accessible Tabs
  const tabs = [...document.querySelectorAll('[role="tab"]')];
  const panels = [...document.querySelectorAll('[role="tabpanel"]')];

  function selectTab(nextTab, moveFocus = false) {
    tabs.forEach((tab, idx) => {
      const active = tab === nextTab;
      tab.setAttribute('aria-selected', String(active));
      tab.tabIndex = active ? 0 : -1;
      const panel = panels[idx];
      if (active) {
        panel.removeAttribute('hidden');
        if (!panel.querySelector('button, a')) panel.tabIndex = 0;
      } else {
        panel.hidden = 'until-found';
        panel.removeAttribute('tabindex');
      }
    });
    if (moveFocus) nextTab.focus();
  }

  tabs.forEach((tab, idx) => {
    tab.addEventListener('click', () => selectTab(tab));
    tab.addEventListener('keydown', (e) => {
      let next = null;
      if (e.key === 'ArrowRight') next = tabs[(idx + 1) % tabs.length];
      if (e.key === 'ArrowLeft') next = tabs[(idx - 1 + tabs.length) % tabs.length];
      if (e.key === 'Home') next = tabs[0];
      if (e.key === 'End') next = tabs[tabs.length - 1];
      if (next) {
        e.preventDefault();
        selectTab(next, true);
      }
    });
  });

  panels.forEach((panel, idx) => {
    panel.addEventListener('beforematch', () => selectTab(tabs[idx]));
  });

  // Render interactive lists
  function renderTracks() {
    trackRowsEl.innerHTML = '';
    TRACKS.forEach((track, i) => {
      const tr = document.createElement('tr');
      tr.className = `track-row${i === state.trackIdx ? ' is-active' : ''}`;
      tr.innerHTML = `
        <td>${i === state.trackIdx ? '▸ ♪' : i + 1}</td>
        <td><button type="button" class="track-btn">${track.title}</button></td>
        <td class="col-artist">${track.artist}</td>
        <td class="col-time">${formatTime(track.durationSec)}</td>
      `;
      tr.querySelector('.track-btn').addEventListener('click', () => {
        state.trackIdx = i;
        state.progressSec = Math.min(32, Math.floor(track.durationSec * 0.25));
        if (state.theme === 'cover') setTargetPalette(track.coverPalette);
        updateUI();
        announce(`Now previewing ${track.title} by ${track.artist}`);
      });
      trackRowsEl.appendChild(tr);
    });
  }

  function renderLyrics() {
    const track = TRACKS[state.trackIdx];
    const ratio = state.progressSec / track.durationSec;
    const activeIdx = Math.min(track.lyrics.length - 1, Math.floor(ratio * track.lyrics.length));
    lyricsEl.innerHTML = '';
    track.lyrics.forEach((line, i) => {
      const div = document.createElement('div');
      div.className = `lyric-line${i === activeIdx ? ' is-active' : ''}`;
      div.textContent = i === activeIdx ? `▸ ${line.toUpperCase()} ◂` : line;
      lyricsEl.appendChild(div);
    });
  }

  function renderDevices() {
    deviceListEl.innerHTML = '';
    DEVICES.forEach((dev) => {
      const li = document.createElement('li');
      const btn = document.createElement('button');
      btn.type = 'button';
      btn.className = 'device-btn';
      btn.setAttribute('aria-pressed', String(dev.id === state.deviceId));
      btn.innerHTML = `
        <span>${dev.id === state.deviceId ? '▸ ● ' : '○ '}${dev.name}</span>
        <span class="device-meta">[${dev.kind}]</span>
      `;
      btn.addEventListener('click', () => {
        state.deviceId = dev.id;
        updateUI();
        announce(`Active playback device set to ${dev.name}`);
      });
      li.appendChild(btn);
      deviceListEl.appendChild(li);
    });
  }

  function updateUI() {
    const track = TRACKS[state.trackIdx];
    const dev = currentDevice();
    const label = THEME_LABELS[state.theme];

    themeButtons.forEach((btn) => {
      btn.setAttribute('aria-pressed', String(btn.dataset.theme === state.theme));
    });

    playToggle.textContent = state.playing ? 'Pause' : 'Play';
    npGlyph.textContent = state.playing ? '▸' : '❚❚';
    npTitle.textContent = track.title;
    npArtist.textContent = track.artist;

    const modeText = dev.remote ? `ON ${dev.name}` : 'LOSSLESS 24-BIT';
    chromeTitle.textContent = `synthtui — ${label} Theme · ${dev.remote ? 'Spotify Connect Remote Sync' : 'Local PipeWire FFT'}`;
    chromeMeta.textContent = modeText;
    npDeviceBadge.textContent = modeText;
    npVol.textContent = dev.vol;

    const pct = Math.min(100, (state.progressSec / track.durationSec) * 100);
    progressFill.style.inlineSize = `${pct.toFixed(1)}%`;
    npTime.textContent = `${formatTime(state.progressSec)} / ${formatTime(track.durationSec)}`;

    if (state.theme === 'off') {
      npStatusText.textContent = 'Visualizer theme: Off · Clean minimal canvas';
    } else if (dev.remote) {
      npStatusText.textContent = `Synced to ${dev.name} · Calm ambient wave active`;
    } else {
      npStatusText.textContent = `Visualizer theme: ${label} · Real-time PipeWire FFT preview`;
    }

    renderTracks();
    renderLyrics();
    renderDevices();
  }

  function setTheme(next) {
    if (!THEMES.includes(next)) return;
    state.theme = next;
    setTargetPalette(getActivePalette());
    updateUI();
    announce(`Visualizer theme: ${THEME_LABELS[next]}`);
  }

  function cycleTheme(dir) {
    const idx = THEMES.indexOf(state.theme);
    setTheme(THEMES[(idx + dir + THEMES.length) % THEMES.length]);
  }

  themeButtons.forEach((btn) => {
    btn.addEventListener('click', () => setTheme(btn.dataset.theme));
  });

  playToggle.addEventListener('click', () => {
    state.playing = !state.playing;
    updateUI();
    drawFrame(performance.now());
    ensureLoop();
  });

  // Keyboard shortcuts matching synthTUI
  document.addEventListener('keydown', (e) => {
    if (e.target.closest('input, textarea, dialog')) return;
    if (e.ctrlKey && e.key === 'ArrowRight') {
      e.preventDefault();
      cycleTheme(1);
    } else if (e.ctrlKey && e.key === 'ArrowLeft') {
      e.preventDefault();
      cycleTheme(-1);
    } else if (e.key === '1') {
      selectTab(tabs[0]);
    } else if (e.key === '3') {
      selectTab(tabs[1]);
    } else if (e.key === '5') {
      selectTab(tabs[2]);
    }
  });

  // Visualizer Canvas
  const BARS = 36;
  const barHeights = new Float32Array(BARS).fill(0.18);
  let lastTick = performance.now();

  function resizeCanvas() {
    const rect = canvas.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    canvas.width = Math.max(1, Math.floor(rect.width * dpr));
    canvas.height = Math.max(1, Math.floor(rect.height * dpr));
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  function drawFrame(now) {
    const dt = Math.max(0, Math.min(0.1, (now - lastTick) / 1000));
    lastTick = now;

    const w = canvas.getBoundingClientRect().width;
    const h = canvas.getBoundingClientRect().height;
    ctx.clearRect(0, 0, w, h);

    if (state.theme === 'off') return;

    const pal = sampleCurrentPalette();
    const dev = currentDevice();
    const t = now * 0.001;

    // Soft full-canvas aurora backdrop
    const grad = ctx.createLinearGradient(0, 0, w, h);
    grad.addColorStop(0, `rgba(${pal[0][0]}, ${pal[0][1]}, ${pal[0][2]}, 0.16)`);
    grad.addColorStop(0.5, `rgba(${pal[2][0]}, ${pal[2][1]}, ${pal[2][2]}, 0.09)`);
    grad.addColorStop(1, `rgba(${pal[4][0]}, ${pal[4][1]}, ${pal[4][2]}, 0.15)`);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, w, h);

    // Spectrum bars rising from the bottom with a gentle upward fade
    const barW = w / BARS;
    for (let i = 0; i < BARS; i++) {
      const norm = i / (BARS - 1);
      const palIdx = Math.min(pal.length - 1, Math.floor(norm * pal.length));
      const nextIdx = Math.min(pal.length - 1, palIdx + 1);
      const mix = norm * pal.length - palIdx;
      const r = Math.round(pal[palIdx][0] + (pal[nextIdx][0] - pal[palIdx][0]) * mix);
      const g = Math.round(pal[palIdx][1] + (pal[nextIdx][1] - pal[palIdx][1]) * mix);
      const b = Math.round(pal[palIdx][2] + (pal[nextIdx][2] - pal[palIdx][2]) * mix);

      let target = 0.05;
      if (state.playing) {
        if (dev.remote) {
          target = 0.11 + 0.07 * (0.5 + 0.5 * Math.sin(t * 1.4 + i * 0.35));
        } else {
          const bass = Math.exp(-norm * 2.1) * (0.24 + 0.12 * Math.sin(t * 5.2 + i * 0.25));
          const mid = 0.14 * (0.5 + 0.5 * Math.sin(t * 3.1 - i * 0.52));
          const air = 0.09 * (0.5 + 0.5 * Math.cos(t * 6.8 + i * 0.85));
          target = Math.min(0.36, Math.max(0.05, bass + mid + air));
        }
      }
      barHeights[i] = Math.max(
        0.04,
        Math.min(0.36, barHeights[i] + (target - barHeights[i]) * Math.min(1, dt * 8))
      );

      const bh = barHeights[i] * h;
      const barGrad = ctx.createLinearGradient(0, h - bh, 0, h);
      barGrad.addColorStop(0, `rgba(${r}, ${g}, ${b}, 0.04)`);
      barGrad.addColorStop(1, `rgba(${r}, ${g}, ${b}, ${dev.remote ? 0.28 : 0.38})`);
      ctx.fillStyle = barGrad;
      ctx.fillRect(i * barW + 1, h - bh, Math.max(1, barW - 2), bh);
    }

    if (state.playing) {
      const prevSec = Math.floor(state.progressSec);
      state.progressSec = (state.progressSec + dt) % TRACKS[state.trackIdx].durationSec;
      if (Math.floor(state.progressSec) !== prevSec) {
        const track = TRACKS[state.trackIdx];
        npTime.textContent = `${formatTime(state.progressSec)} / ${formatTime(track.durationSec)}`;
        progressFill.style.inlineSize = `${((state.progressSec / track.durationSec) * 100).toFixed(1)}%`;
        renderLyrics();
      }
    }
  }

  function loop(now) {
    drawFrame(now);
    // Keep animating smoothly while playing, during theme cross-fade, or until bars settle.
    if (state.playing || performance.now() - paletteMixStart < 950) {
      rafId = requestAnimationFrame(loop);
    } else {
      rafId = null;
    }
  }

  let rafId = null;
  function ensureLoop() {
    if (rafId === null) {
      lastTick = performance.now();
      rafId = requestAnimationFrame(loop);
    }
  }

  // Copy buttons
  document.querySelectorAll('.copy-btn').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const text = btn.dataset.copy || '';
      try {
        await navigator.clipboard.writeText(text);
        btn.textContent = 'Copied';
        announce('Command copied to clipboard');
      } catch {
        btn.textContent = 'Select';
        announce('Clipboard unavailable; please copy manually');
      }
      setTimeout(() => {
        btn.textContent = 'Copy';
      }, 1500);
    });
  });

  // Lightbox for real screenshots
  const lightbox = document.getElementById('lightbox');
  const lightboxImg = document.getElementById('lightbox-img');
  const lightboxCaption = document.getElementById('lightbox-caption');
  document.querySelectorAll('.shot-card').forEach((card) => {
    card.addEventListener('click', () => {
      lightboxImg.src = card.dataset.shot;
      lightboxImg.alt = card.querySelector('img').alt;
      lightboxCaption.textContent = card.dataset.caption;
      lightbox.showModal();
    });
  });
  document.getElementById('lightbox-close').addEventListener('click', () => lightbox.close());
  lightbox.addEventListener('click', (e) => {
    if (e.target === lightbox) lightbox.close();
  });

  // Fallback scroll-reveal for browsers without CSS scroll-driven animations
  if (
    !CSS.supports('(animation-timeline: view()) and (animation-range: entry)') &&
    !reducedMotion.matches
  ) {
    const items = document.querySelectorAll('.feature-card, .install-step');
    const io = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            entry.target.style.opacity = '1';
            entry.target.style.translate = '0 0';
            io.unobserve(entry.target);
          }
        }
      },
      { threshold: 0.1 }
    );
    items.forEach((el) => {
      el.style.transition = 'opacity 0.45s ease, translate 0.45s ease';
      el.style.opacity = '0';
      el.style.translate = '0 14px';
      io.observe(el);
    });
  }

  reducedMotion.addEventListener('change', (e) => {
    if (e.matches && state.playing) {
      state.playing = false;
      updateUI();
      drawFrame(performance.now());
    }
  });

  window.addEventListener('resize', () => {
    resizeCanvas();
    drawFrame(performance.now());
  });
  setTargetPalette(getActivePalette());
  updateUI();
  resizeCanvas();
  drawFrame(performance.now());
  ensureLoop();
})();
