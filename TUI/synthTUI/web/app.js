(() => {
  'use strict';

  const TRACKS = [
    {
      title: 'Blinding Lights',
      artist: 'The Weeknd',
      durationSec: 200,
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
    { id: 'soloist', name: 'synthTUI', kind: 'Connect · Speaker · Local Soloist', remote: false, vol: 'VOL 82%' },
    { id: 'phone', name: 'Nothing Phone (1)', kind: 'Connect · Smartphone', remote: true, vol: 'VOL ---' },
    { id: 'web', name: 'Web Player (Chrome)', kind: 'Connect · Computer', remote: true, vol: 'VOL 65%' },
  ];

  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');
  const state = {
    trackIdx: 0,
    deviceId: 'soloist',
    playing: !reducedMotion.matches,
    progressSec: 88,
  };

  // DOM refs
  const announcer = document.getElementById('announcer');
  const canvas = document.getElementById('fft-canvas');
  const ctx = canvas.getContext('2d');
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
  const seekSlider = document.getElementById('seek-slider');
  const npTime = document.getElementById('np-time');
  const npStatusText = document.getElementById('np-status-text');
  let isSeeking = false;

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

  function currentDevice() {
    return DEVICES.find((d) => d.id === state.deviceId) || DEVICES[0];
  }

  // Reusable accessible tab groups (demo views + install methods)
  const tabGroups = new Map();
  document.querySelectorAll('[role="tab"][data-group]').forEach((tab) => {
    const group = tab.dataset.group;
    if (!tabGroups.has(group)) tabGroups.set(group, []);
    tabGroups.get(group).push(tab);
  });

  function selectTab(group, nextTab, moveFocus = false) {
    const tabs = tabGroups.get(group) || [];
    const panels = [...document.querySelectorAll(`[role="tabpanel"][data-group="${group}"]`)];
    tabs.forEach((tab, idx) => {
      const active = tab === nextTab;
      tab.setAttribute('aria-selected', String(active));
      tab.tabIndex = active ? 0 : -1;
      const panel = panels[idx];
      if (!panel) return;
      if (active) {
        panel.removeAttribute('hidden');
        if (!panel.querySelector('button, a')) panel.tabIndex = 0;
        tab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      } else {
        panel.hidden = 'until-found';
        panel.removeAttribute('tabindex');
      }
    });
    if (moveFocus) nextTab.focus();
  }

  tabGroups.forEach((tabs, group) => {
    const panels = [...document.querySelectorAll(`[role="tabpanel"][data-group="${group}"]`)];
    tabs.forEach((tab, idx) => {
      tab.addEventListener('click', () => selectTab(group, tab));
      tab.addEventListener('keydown', (e) => {
        let next = null;
        if (e.key === 'ArrowRight') next = tabs[(idx + 1) % tabs.length];
        if (e.key === 'ArrowLeft') next = tabs[(idx - 1 + tabs.length) % tabs.length];
        if (e.key === 'Home') next = tabs[0];
        if (e.key === 'End') next = tabs[tabs.length - 1];
        if (next) {
          e.preventDefault();
          selectTab(group, next, true);
        }
      });
    });
    panels.forEach((panel, idx) => {
      panel.addEventListener('beforematch', () => selectTab(group, tabs[idx]));
    });
  });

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

  function syncProgressUI() {
    const track = TRACKS[state.trackIdx];
    const maxSec = Math.max(1, track.durationSec);
    const clamped = Math.max(0, Math.min(maxSec, state.progressSec));
    const rounded = Math.floor(clamped);
    const formattedPos = formatTime(clamped);
    const formattedDur = formatTime(maxSec);

    seekSlider.max = String(maxSec);
    seekSlider.value = String(rounded);
    seekSlider.style.setProperty('--attr-min', seekSlider.min || '0');
    seekSlider.style.setProperty('--attr-max', String(maxSec));
    seekSlider.style.setProperty('--control-value', String(rounded));
    seekSlider.setAttribute('aria-valuetext', `${formattedPos} of ${formattedDur}`);
    npTime.textContent = `${formattedPos} / ${formattedDur}`;
  }

  function updateUI() {
    const track = TRACKS[state.trackIdx];
    const dev = currentDevice();
    playToggle.textContent = state.playing ? 'Pause' : 'Play';
    npGlyph.textContent = state.playing ? '▸' : '❚❚';
    npTitle.textContent = track.title;
    npArtist.textContent = track.artist;

    const modeText = dev.remote ? `ON ${dev.name}` : 'LOSSLESS 24-BIT';
    chromeTitle.textContent = dev.remote
      ? 'synthtui — Spotify Connect Remote Sync'
      : 'synthtui — Local PipeWire FFT';
    chromeMeta.textContent = modeText;
    npDeviceBadge.textContent = modeText;
    npVol.textContent = dev.vol;

    syncProgressUI();
    npStatusText.textContent = dev.remote
      ? `Synced to ${dev.name} · Calm ambient wave active`
      : 'Real-time PipeWire FFT active';

    renderTracks();
    renderLyrics();
    renderDevices();
  }

  // Keyboard shortcuts for preview views
  const demoTabs = tabGroups.get('demo') || [];
  document.addEventListener('keydown', (e) => {
    if (e.target.closest('input, textarea, dialog')) return;
    if (e.key === '1' && demoTabs[0]) selectTab('demo', demoTabs[0]);
    if (e.key === '3' && demoTabs[1]) selectTab('demo', demoTabs[1]);
    if (e.key === '5' && demoTabs[2]) selectTab('demo', demoTabs[2]);
  });

  // Single cohesive Spotify-green / charcoal FFT canvas
  const BARS = 36;
  const barHeights = new Float32Array(BARS).fill(0.14);
  let lastTick = performance.now();
  let rafId = null;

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

    const dev = currentDevice();
    const t = now * 0.001;

    const bgGrad = ctx.createLinearGradient(0, h, 0, 0);
    bgGrad.addColorStop(0, 'rgba(29, 185, 84, 0.14)');
    bgGrad.addColorStop(0.6, 'rgba(29, 185, 84, 0.03)');
    bgGrad.addColorStop(1, 'rgba(18, 18, 18, 0)');
    ctx.fillStyle = bgGrad;
    ctx.fillRect(0, 0, w, h);

    const barW = w / BARS;
    for (let i = 0; i < BARS; i++) {
      const norm = i / (BARS - 1);
      let target = 0.05;
      if (state.playing) {
        if (dev.remote) {
          target = 0.10 + 0.06 * (0.5 + 0.5 * Math.sin(t * 1.4 + i * 0.35));
        } else {
          const bass = Math.exp(-norm * 2.1) * (0.22 + 0.11 * Math.sin(t * 5.2 + i * 0.25));
          const mid = 0.13 * (0.5 + 0.5 * Math.sin(t * 3.1 - i * 0.52));
          const air = 0.08 * (0.5 + 0.5 * Math.cos(t * 6.8 + i * 0.85));
          target = Math.min(0.34, Math.max(0.05, bass + mid + air));
        }
      }
      barHeights[i] = Math.max(
        0.04,
        Math.min(0.34, barHeights[i] + (target - barHeights[i]) * Math.min(1, dt * 8))
      );

      const bh = barHeights[i] * h;
      const barGrad = ctx.createLinearGradient(0, h - bh, 0, h);
      barGrad.addColorStop(0, 'rgba(29, 185, 84, 0.04)');
      barGrad.addColorStop(1, `rgba(29, 185, 84, ${dev.remote ? 0.26 : 0.38})`);
      ctx.fillStyle = barGrad;
      ctx.fillRect(i * barW + 1, h - bh, Math.max(1, barW - 2), bh);
    }

    if (state.playing && !isSeeking) {
      const prevSec = Math.floor(state.progressSec);
      state.progressSec = (state.progressSec + dt) % TRACKS[state.trackIdx].durationSec;
      if (Math.floor(state.progressSec) !== prevSec) {
        syncProgressUI();
        renderLyrics();
      }
    }
  }

  function loop(now) {
    drawFrame(now);
    rafId = state.playing ? requestAnimationFrame(loop) : null;
  }

  function ensureLoop() {
    if (rafId === null && state.playing) {
      lastTick = performance.now();
      rafId = requestAnimationFrame(loop);
    }
  }

  playToggle.addEventListener('click', () => {
    state.playing = !state.playing;
    updateUI();
    drawFrame(performance.now());
    ensureLoop();
  });

  // Seekable playback progress slider
  const handleSeekInput = () => {
    state.progressSec = Number(seekSlider.value) || 0;
    syncProgressUI();
    renderLyrics();
  };
  seekSlider.addEventListener('pointerdown', () => {
    isSeeking = true;
  });
  seekSlider.addEventListener('pointerup', () => {
    isSeeking = false;
  });
  seekSlider.addEventListener('pointercancel', () => {
    isSeeking = false;
  });
  seekSlider.addEventListener('change', () => {
    isSeeking = false;
    handleSeekInput();
  });
  seekSlider.addEventListener('input', handleSeekInput);

  // Non-blocking latest GitHub release lookup with silent fallback to v0.1.0
  async function loadLatestRelease() {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 5000);
    const allowedPrefix = 'https://github.com/Kaushikmak/rust/releases/download/';

    try {
      const res = await fetch('https://api.github.com/repos/Kaushikmak/rust/releases/latest', {
        headers: { Accept: 'application/vnd.github+json' },
        signal: controller.signal,
      });
      if (!res.ok) return;
      const data = await res.json();
      if (!data || typeof data !== 'object') return;

      const badge = document.getElementById('release-badge');
      if (badge && typeof data.tag_name === 'string' && /^[\w.+-]{1,40}$/.test(data.tag_name)) {
        badge.textContent = data.tag_name;
      }

      if (!Array.isArray(data.assets)) return;
      const pickAsset = (suffix, prefer) => {
        const matches = data.assets.filter(
          (a) =>
            a &&
            typeof a.name === 'string' &&
            typeof a.browser_download_url === 'string' &&
            a.browser_download_url.startsWith(allowedPrefix) &&
            /^[\w.+-]+$/.test(a.name) &&
            /synthtui/i.test(a.name) &&
            a.name.endsWith(suffix)
        );
        if (!matches.length) return null;
        return matches.find((a) => a.name.includes(prefer)) || matches[0];
      };

      const applyInstall = (copyId, codeId, copyCmd, displayCmd) => {
        const copyBtn = document.getElementById(copyId);
        const codeEl = document.getElementById(codeId);
        if (copyBtn) copyBtn.dataset.copy = copyCmd;
        if (codeEl) codeEl.textContent = displayCmd;
      };

      const deb = pickAsset('.deb', 'amd64');
      if (deb) {
        const url = deb.browser_download_url;
        applyInstall(
          'inst-copy-deb',
          'inst-code-deb',
          `curl -fLO ${url} && sudo apt install ./${deb.name}`,
          `curl -fLO ${url}\nsudo apt install ./${deb.name}`
        );
      }

      const rpm = pickAsset('.rpm', 'x86_64');
      if (rpm) {
        const url = rpm.browser_download_url;
        applyInstall(
          'inst-copy-rpm',
          'inst-code-rpm',
          `curl -fLO ${url} && sudo dnf install ./${rpm.name}`,
          `curl -fLO ${url}\nsudo dnf install ./${rpm.name}`
        );
      }

      const tar = pickAsset('.tar.gz', 'x86_64-unknown-linux-gnu');
      if (tar) {
        const url = tar.browser_download_url;
        applyInstall(
          'inst-copy-tar',
          'inst-code-tar',
          `curl -fL ${url} | tar -xz && mkdir -p ~/.local/bin && install -m 755 synthtui ~/.local/bin/synthtui`,
          `curl -fL ${url} | tar -xz\nmkdir -p ~/.local/bin && install -m 755 synthtui ~/.local/bin/synthtui`
        );
      }
    } catch {
      // Offline, timed out, or rate-limited — keep hardcoded v0.1.0 defaults.
    } finally {
      clearTimeout(timer);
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

  // Screenshot lightbox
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

  // Fallback scroll progress & reveal animations for browsers without CSS scroll-driven timelines
  const supportsScrollTimeline = CSS.supports('(animation-timeline: scroll()) and (animation-range: 0% 100%)');
  if (!supportsScrollTimeline && !reducedMotion.matches) {
    const progressEl = document.querySelector('.scroll-progress');
    const updateProgress = () => {
      const max = Math.max(1, document.documentElement.scrollHeight - window.innerHeight);
      progressEl.style.setProperty('--scroll-p', (window.scrollY / max).toFixed(4));
    };
    window.addEventListener('scroll', updateProgress, { passive: true });
    updateProgress();

    const targets = document.querySelectorAll('.reveal-block, .scroll-stage, .stagger-group > *');
    targets.forEach((el) => el.classList.add('reveal-pending'));
    const io = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) {
            entry.target.classList.add('is-visible');
            io.unobserve(entry.target);
          }
        }
      },
      { threshold: 0.12 }
    );
    targets.forEach((el) => io.observe(el));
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

  updateUI();
  resizeCanvas();
  drawFrame(performance.now());
  ensureLoop();
  loadLatestRelease();
})();
