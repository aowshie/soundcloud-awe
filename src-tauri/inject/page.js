(() => {
  'use strict';
  if (window.top !== window.self || location.origin !== 'https://soundcloud.com') return;
  if (window.__scDesktop) return;

  const SEL = {
    playControls: '.playControls',
    play: '.playControls__play',
    next: '.playControls__next, .skipControl__next',
    prev: '.playControls__prev, .skipControl__previous',
    like: '.playbackSoundBadge__like',
    likeActive: 'sc-button-selected',
    titleLink: '.playbackSoundBadge__titleLink',
    artistLink: '.playbackSoundBadge__lightLink',
    timePassed: '.playbackTimeline__timePassed span[aria-hidden="true"]',
    duration: '.playbackTimeline__duration span[aria-hidden="true"]',
  };

  const warned = new Set();
  const q = (name) => {
    const el = document.querySelector(SEL[name]);
    if (!el && !warned.has(name)) {
      warned.add(name);
      send('log', { level: 'warn', msg: 'selector not found: ' + name });
    }
    return el;
  };

  function send(kind, data) {
    try {
      const internals = window.__TAURI_INTERNALS__;
      if (!internals) return Promise.resolve(null);
      return internals.invoke('page_report', { kind, data: JSON.stringify(data || {}) }).catch(() => null);
    } catch (_) {
      return Promise.resolve(null);
    }
  }

  let media = null;
  const tracked = new WeakSet();
  const MEDIA_EVENTS = ['play', 'pause', 'ended', 'seeked', 'durationchange', 'ratechange'];
  function onMediaEvent(event) {
    const el = event.currentTarget;
    const changed = media !== el;
    if (event.type === 'play') media = el;
    else if (changed) return;
    schedule(changed || event.type === 'seeked');
  }

  const attach = (el) => {
    if (tracked.has(el)) return;
    tracked.add(el);
    for (const ev of MEDIA_EVENTS) el.addEventListener(ev, onMediaEvent);
  };
  const origPlay = HTMLMediaElement.prototype.play;
  HTMLMediaElement.prototype.play = function (...args) {
    try { attach(this); } catch (_) {}
    return origPlay.apply(this, args);
  };
  document.addEventListener('play', (e) => { if (e.target instanceof HTMLMediaElement) attach(e.target); }, true);

  const hook = (proto, prop) => {
    const d = proto && Object.getOwnPropertyDescriptor(proto, prop);
    if (!d || !d.set) return;
    Object.defineProperty(proto, prop, {
      configurable: true,
      enumerable: d.enumerable,
      get() { return d.get.call(this); },
      set(v) { d.set.call(this, v); schedule(); },
    });
  };
  if (window.MediaSession) {
    hook(MediaSession.prototype, 'metadata');
    hook(MediaSession.prototype, 'playbackState');
  }

  let clientId = null;
  const findClientId = () => {
    if (clientId) return clientId;
    for (const e of performance.getEntriesByType('resource')) {
      if (!/^https:\/\/(?:[\w-]+\.)*soundcloud\.com\//.test(e.name)) continue;
      const m = /[?&]client_id=([A-Za-z0-9]{16,64})(?=[&#]|$)/.exec(e.name);
      if (m) { clientId = m[1]; break; }
    }
    return clientId;
  };
  const infoCache = new Map();
  let pendingInfo = null;
  const count = (value) => Number.isSafeInteger(value) && value >= 0 ? value : null;
  const text = (value) => typeof value === 'string' ? value : null;
  const fetchInfo = async (permalink, id, signal) => {
    try {
      const url = 'https://api-v2.soundcloud.com/resolve?url=' + encodeURIComponent(permalink) + '&client_id=' + id;
      const r = await fetch(url, { credentials: 'include', signal });
      if (!r.ok) return null;
      const t = await r.json();
      const duration = t.full_duration || t.duration;
      return {
        likes: count(t.likes_count),
        plays: count(t.playback_count),
        reposts: count(t.reposts_count),
        comments: count(t.comment_count),
        genre: text(t.genre),
        durationMs: Number.isFinite(duration) && duration > 0 ? duration : null,
        artwork: text(t.artwork_url) || text(t.user?.avatar_url),
        artistName: text(t.user?.username),
        artistUrl: text(t.user?.permalink_url),
        waveform: text(t.waveform_url),
      };
    } catch (_) {
      return null;
    }
  };

  function trackInfo(permalink) {
    if (pendingInfo && pendingInfo.permalink !== permalink) {
      pendingInfo.controller.abort();
      pendingInfo = null;
    }
    if (!permalink) return null;

    const cached = infoCache.get(permalink);
    if (cached && Date.now() < cached.retryAt) return cached.info;
    if (pendingInfo) return null;
    const id = findClientId();
    if (!id) return null;

    const request = { permalink, controller: new AbortController() };
    pendingInfo = request;
    const timeout = setTimeout(() => request.controller.abort(), 5_000);
    fetchInfo(permalink, id, request.controller.signal).then((info) => {
      clearTimeout(timeout);
      if (pendingInfo !== request) return;
      pendingInfo = null;
      infoCache.delete(permalink);
      infoCache.set(permalink, { info, retryAt: info ? Infinity : Date.now() + 15_000 });
      if (infoCache.size > 50) infoCache.delete(infoCache.keys().next().value);
      if (info) schedule();
    });
    return null;
  }

  const readLink = (link) => {
    const href = link?.getAttribute('href')?.trim();
    if (!href) return null;
    try {
      const url = new URL(href, location.href);
      if (url.origin !== location.origin) return null;
      url.hash = '';
      url.search = '';
      return url.href;
    } catch (_) {
      return null;
    }
  };

  const parseTime = (s) => {
    const time = s?.trim();
    if (!time || !/^\d+(?::[0-5]?\d){0,2}$/.test(time)) return null;
    return time.split(':').reduce((total, part) => total * 60 + Number(part), 0);
  };

  const isPlaying = () => media ? !media.paused && !media.ended : navigator.mediaSession?.playbackState === 'playing';

  const snapshot = () => {
    const ms = navigator.mediaSession;
    const md = ms?.metadata;
    const titleLink = document.querySelector(SEL.titleLink);
    const title = md?.title || (!ms && (titleLink?.getAttribute('title') || titleLink?.textContent));
    const permalink = title ? readLink(titleLink) : null;
    const info = trackInfo(permalink);
    if (!title) return { state: 'none' };

    const artistLink = q('artistLink');
    const likeBtn = q('like');
    let position = media && Number.isFinite(media.currentTime) ? media.currentTime : null;
    let duration = media && Number.isFinite(media.duration) ? media.duration : null;
    if (position == null) position = parseTime(q('timePassed')?.textContent);
    if (duration == null) duration = parseTime(q('duration')?.textContent);
    let artwork = md?.artwork?.at(-1)?.src || null;
    if (artwork) artwork = artwork.replace(/-t\d+x\d+\./, '-t500x500.');
    if (info && info.durationMs && !duration) duration = info.durationMs / 1000;
    if (!artwork && info?.artwork) artwork = info.artwork.replace(/-large\./, '-t500x500.');
    return {
      state: isPlaying() ? 'playing' : 'paused',
      title,
      artist: md?.artist || info?.artistName || artistLink?.textContent || '',
      album: md?.album || '',
      artwork,
      waveform: info ? info.waveform : null,
      url: permalink,
      artistUrl: readLink(artistLink) || info?.artistUrl || null,
      position,
      duration,
      liked: likeBtn ? likeBtn.classList.contains(SEL.likeActive) : null,
      likes: info ? info.likes : null,
      plays: info ? info.plays : null,
      reposts: info ? info.reposts : null,
      comments: info ? info.comments : null,
      genre: info ? info.genre : null,
    };
  };

  let timer = 0;
  let last = '';
  let reportPosition = false;
  function flush() {
    const forced = reportPosition;
    reportPosition = false;
    const snap = snapshot();
    const { position = null, ...details } = snap;
    const key = JSON.stringify({ ...details, positionKnown: position !== null });
    if (key === last && !(forced && position !== null)) return;
    last = key;
    send('track', snap);
  }
  function schedule(forcePosition = false) {
    reportPosition ||= forcePosition;
    if (timer) return;
    flush();
    timer = setTimeout(() => {
      timer = 0;
      flush();
    }, 200);
  }

  const likeObserver = new MutationObserver(() => schedule());

  let styleEl = null;
  const frameStyle = (frame) => {
    try {
      const doc = frame.contentDocument;
      if (!styleEl || !doc || doc.location.origin !== location.origin) return;
      const root = doc.head || doc.documentElement;
      if (!root) return;
      let el = doc.getElementById('sc-desktop-style');
      if (!el) {
        el = doc.createElement('style');
        el.id = 'sc-desktop-style';
      }
      if (el.textContent !== styleEl.textContent) el.textContent = styleEl.textContent;
      if (el.parentNode !== root) root.appendChild(el);
    } catch (_) {}
  };
  const styleFrames = () => {
    for (const frame of document.querySelectorAll('iframe')) {
      frameStyle(frame);
      watchFrame(frame);
    }
  };
  document.addEventListener('load', (e) => {
    if (!(e.target instanceof HTMLIFrameElement)) return;
    frameStyle(e.target);
    watchFrame(e.target);
  }, true);
  const api = {
    setCss(css) {
      if (!styleEl) {
        styleEl = document.createElement('style');
        styleEl.id = 'sc-desktop-style';
      }
      const content = String(css || '');
      if (styleEl.textContent !== content) styleEl.textContent = content;
      if (!styleEl.isConnected) (document.head || document.documentElement)?.appendChild(styleEl);
      styleFrames();
    },
    control(cmd) {
      const click = (name) => { const el = q(name); if (el) el.click(); };
      switch (cmd) {
        case 'toggle': click('play'); break;
        case 'play': if (!isPlaying()) click('play'); break;
        case 'pause': if (isPlaying()) click('play'); break;
        case 'next': click('next'); break;
        case 'prev': click('prev'); break;
        case 'back': history.back(); break;
        case 'forward': history.forward(); break;
        case 'openTrack': click('titleLink'); break;
        default: break;
      }
    },
    setTheme(mode) {
      if (!THEME_MODES.includes(mode)) return;
      const newValue = JSON.stringify({ theme: mode });
      const current = localStorage.getItem(THEME_KEY);
      const oldValue = current === newValue ? null : current;
      localStorage.setItem(THEME_KEY, newValue);
      window.dispatchEvent(new StorageEvent('storage', { key: THEME_KEY, oldValue, newValue, storageArea: localStorage }));
      setTimeout(() => reportTheme(true), 50);
    },
    syncTheme() {
      reportTheme(true);
    },
  };
  Object.defineProperty(window, '__scDesktop', { value: Object.freeze(api) });

  send('hello', {}).then((cfg) => {
    if (!styleEl && cfg && typeof cfg.css === 'string') api.setCss(cfg.css);
  });

  let bar = null;
  let likeBtn = null;
  let titleLink = null;
  let artistLink = null;
  const watchPlayer = () => {
    playerObserver.disconnect();
    bar = document.querySelector(SEL.playControls);
    if (bar) {
      playerObserver.observe(bar, { childList: true, subtree: true, attributes: true, attributeFilter: ['href', 'title'] });
      for (let parent = bar.parentElement; parent; parent = parent.parentElement) {
        playerObserver.observe(parent, { childList: true });
      }
    } else {
      playerObserver.observe(document.body, { childList: true, subtree: true });
    }
    updatePlayer();
    schedule();
  };
  const updatePlayer = () => {
    const nextLike = bar?.querySelector(SEL.like) || null;
    if (nextLike !== likeBtn) {
      likeBtn = nextLike;
      likeObserver.disconnect();
      if (likeBtn) likeObserver.observe(likeBtn, { attributes: true, attributeFilter: ['class'] });
      schedule();
    }
    const nextTitle = bar?.querySelector(SEL.titleLink) || null;
    const nextArtist = bar?.querySelector(SEL.artistLink) || null;
    if (nextTitle !== titleLink || nextArtist !== artistLink) {
      titleLink = nextTitle;
      artistLink = nextArtist;
      schedule();
    }
  };
  const playerObserver = new MutationObserver((records) => {
    if (!bar?.isConnected) {
      if (bar || document.querySelector(SEL.playControls)) watchPlayer();
      return;
    }
    if (records.some(({ target }) => titleLink?.contains(target) || artistLink?.contains(target))) schedule();
    if (records.some(({ addedNodes, removedNodes }) => {
      const hasElement = (nodes) => Array.prototype.some.call(nodes, (node) => node.nodeType === 1);
      return hasElement(addedNodes) || hasElement(removedNodes);
    })) updatePlayer();
  });
  let siteLight = null;
  let siteMode;
  const THEME_KEY = 'V2::local::theme';
  const THEME_MODES = ['light', 'dark', 'automatic'];
  const readMode = () => {
    try {
      const mode = JSON.parse(localStorage.getItem(THEME_KEY))?.theme;
      return THEME_MODES.includes(mode) ? mode : null;
    } catch (_) {
      return null;
    }
  };
  const bgIsLight = (el) => {
    const m = getComputedStyle(el).backgroundColor.match(/[\d.]+/g);
    if (!m || m.length < 3 || (m.length > 3 && Number(m[3]) === 0)) return null;
    return 0.299 * m[0] + 0.587 * m[1] + 0.114 * m[2] > 140;
  };
  const reportTheme = (force = false) => {
    const list = document.body?.classList;
    if (!list) return;
    const light = list.contains('theme-light') ? true : list.contains('theme-dark') ? false : bgIsLight(document.body);
    if (light === null) return;
    const mode = readMode();
    if (!force && light === siteLight && mode === siteMode) return;
    const changed = siteLight !== null && light !== siteLight;
    siteLight = light;
    siteMode = mode;
    send('theme', { light, mode });
    if (changed) setTimeout(syncFrames, 100);
  };
  const syncFrame = (frame) => {
    if (siteLight === null || !frame.classList.contains('webiIframe')) return;
    const theme = siteLight ? 'light' : 'dark';
    try {
      const win = frame.contentWindow;
      if (!win || win.location.origin !== location.origin) return;
      const list = win.document.documentElement.classList;
      if ((list.contains('mui-theme-light') || list.contains('mui-theme-dark')) && !list.contains('mui-theme-' + theme)) {
        win.postMessage({ kind: 'set-theme', theme }, location.origin);
      }
      const url = new URL(win.location.href);
      if (url.searchParams.has('theme') && url.searchParams.get('theme') !== theme) {
        url.searchParams.set('theme', theme);
        win.history.replaceState(win.history.state, '', url.href);
      }
    } catch (_) {}
  };
  const syncFrames = () => {
    for (const frame of document.querySelectorAll('iframe.webiIframe')) syncFrame(frame);
  };
  const watchedDocs = new WeakMap();
  const watchFrame = (frame) => {
    try {
      const doc = frame.contentDocument;
      if (!doc?.documentElement || watchedDocs.get(frame) === doc) return;
      watchedDocs.set(frame, doc);
      new MutationObserver(() => syncFrame(frame)).observe(doc.documentElement, { attributes: true, attributeFilter: ['class'] });
      syncFrame(frame);
    } catch (_) {}
  };
  const themeObserver = new MutationObserver(() => reportTheme());
  const onReady = () => {
    if (styleEl && !styleEl.isConnected) document.head.appendChild(styleEl);
    styleFrames();
    watchPlayer();
    themeObserver.observe(document.body, { attributes: true, attributeFilter: ['class'] });
    if (window.top === window && localStorage.getItem(THEME_KEY) === null) api.setTheme('automatic');
    reportTheme();
    window.addEventListener('load', () => reportTheme(), { once: true });
  };
  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', onReady, { once: true });
  else onReady();
})();
