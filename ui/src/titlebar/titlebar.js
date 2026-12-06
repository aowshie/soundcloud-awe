import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { tr } from '../lib/i18n.js';
import { appIcons } from '../lib/appIcons.js';

const win = getCurrentWindow();
const $ = (id) => document.getElementById(id);
const label = $('label');
const icon = $('icon');
const text = $('text');
const equalizer = $('eq');
const settings = $('settings');
const updateButton = $('update');
const maxButton = $('max');
const arrows = document.querySelector('.arrows');
const leftSide = document.querySelector('.side.left');
const center = document.querySelector('.center');
const tips = document.querySelectorAll('[data-tip]');
const titleText = document.createElement('span');
const artistText = document.createElement('span');
artistText.className = 'artist';

let config = { language: 'en', showTitle: true, equalizer: true, onPause: 'track', windowButtons: 'windows' };
let maximized = false;
let page = 'SoundCloud';
let track = null;
let wave = null;
let artwork = '';
let updateStatus;
let previewUpdate = false;

settings.addEventListener('pointerenter', () => invoke('titlebar_action', { action: 'prewarm' }).catch(console.error), { once: true });
updateButton.addEventListener('click', () => {
  if (!previewUpdate) invoke('install_update').catch(console.error);
});
const refocus = () => invoke('titlebar_action', { action: 'focus' }).catch(console.error);

document.addEventListener('mousedown', (e) => {
  if (e.target instanceof Element && e.target.closest('button')) e.preventDefault();
});

document.addEventListener('click', (e) => {
  const btn = e.target instanceof Element ? e.target.closest('button') : null;
  if (!btn || btn.disabled) return;
  if (btn.dataset.act) invoke('titlebar_action', { action: btn.dataset.act }).catch(console.error);
  else if (btn.dataset.win === 'min') win.minimize().catch(console.error);
  else if (btn.dataset.win === 'max') win.toggleMaximize().then(() => { refocus(); return syncMax(); }).catch(console.error);
  else if (btn.dataset.win === 'close') win.close().catch(console.error);
});

function applyTips() {
  const lang = config.language;
  for (const b of tips) {
    let key = b.dataset.tip;
    if (key === 'maximize' && maximized) key = 'restore';
    const text = tr(lang, key);
    b.title = text;
    b.setAttribute('aria-label', text);
  }
}

let maxRequest = 0;
let resizeTimer;

async function syncMax() {
  const request = ++maxRequest;
  const next = await win.isMaximized();
  if (request !== maxRequest || next === maximized) return;
  maximized = next;
  maxButton.textContent = maximized ? '' : '';
  applyTips();
}

function onResize() {
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => syncMax().catch(console.error), 75);
}

const bars = document.querySelectorAll('#eq i');
const SPEED = [7.1, 9.3, 8.2, 10.4];
const PHASE = [0, 1.7, 3.1, 4.6];
const LAG = [0, -0.3, 0.2, -0.12];
let timer = 0;
let eqMode = 'off';

function level(pos) {
  if (!wave || !track || track.waveform !== wave.url || !track.duration) return null;
  const s = wave.samples;
  const x = Math.min(Math.max(pos / track.duration, 0), 1) * (s.length - 1);
  const i = Math.floor(x);
  const f = x - i;
  return ((s[i] ?? 0) * (1 - f) + (s[i + 1] ?? s[i] ?? 0) * f) / 255;
}

const FRAME_MS = Math.round(1000 / 24);
const shown = [0, 0, 0, 0];

function frame() {
  if (document.hidden) return;
  const now = performance.now();
  const pos = (track.position ?? 0) + Math.max(0, Date.now() - track.atMs) / 1000;
  const t = now / 1000;
  for (let i = 0; i < bars.length; i++) {
    const a = level(pos + LAG[i]) ?? 0.65;
    const wobble = 0.5 + 0.5 * Math.abs(Math.sin(t * SPEED[i] + PHASE[i]));
    const h = Math.round((0.16 + 0.84 * Math.pow(a, 0.8) * wobble) * 50) / 50;
    if (h !== shown[i]) {
      shown[i] = h;
      bars[i].style.transform = `scaleY(${h})`;
    }
  }
}

const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');

function syncEqualizer() {
  const active = !document.hidden && !equalizer.hidden && track?.state === 'playing';
  const mode = !active ? 'off' : reducedMotion.matches ? 'static' : 'animated';
  if (mode === eqMode) return;

  eqMode = mode;
  clearInterval(timer);
  shown.fill(0);
  equalizer.classList.toggle('animating', mode === 'animated');
  if (mode === 'animated') {
    frame();
    timer = setInterval(frame, FRAME_MS);
  } else {
    timer = 0;
    const transform = mode === 'static' ? 'scaleY(0.6)' : '';
    for (const b of bars) b.style.transform = transform;
  }
}

document.addEventListener('visibilitychange', syncEqualizer);
reducedMotion.addEventListener('change', syncEqualizer);

function render() {
  const playing = track?.state === 'playing';
  const paused = track?.state === 'paused';
  label.hidden = !config.showTitle;
  const showTrack = config.showTitle && (playing || (paused && config.onPause === 'track'));
  label.disabled = !showTrack;
  label.title = showTrack ? tr(config.language, 'openTrack') : '';
  equalizer.hidden = !(showTrack && config.equalizer);
  const src = (showTrack && track.artwork) || appIcons[config.appIcon ?? '3'];
  if (src !== artwork) {
    artwork = src;
    icon.src = src;
  }
  if (showTrack) {
    const artist = track.artist ? ' · ' + track.artist : '';
    if (titleText.textContent !== track.title) titleText.textContent = track.title;
    if (artistText.textContent !== artist) artistText.textContent = artist;
    if (text.firstChild !== titleText) text.replaceChildren(titleText, artistText);
  } else if (text.firstChild === titleText || text.textContent !== page) {
    text.textContent = page;
  }
  syncEqualizer();
}

icon.onerror = () => {
  const fallback = appIcons[config.appIcon ?? '3'];
  if (icon.getAttribute('src') !== fallback) icon.src = fallback;
};

function setTrack(next) {
  const prev = track;
  track = next;
  if (prev?.state !== next?.state || prev?.title !== next?.title ||
      prev?.artist !== next?.artist || prev?.artwork !== next?.artwork) render();
}

function setLight(light) {
  document.documentElement.classList.toggle('theme-light', !!light);
}

function setUpdate(status) {
  updateStatus = status;
  updateButton.hidden = !previewUpdate && !status.available && !status.installing;
  updateButton.disabled = status.installing;
  updateButton.dataset.tip = status.installing ? 'installing' : 'installUpdate';
  applyTips();
}

function setConfig(next) {
  config = next;
  document.documentElement.lang = config.language;
  document.body.classList.toggle('mac', config.windowButtons !== 'windows');
  if (config.showTitle && config.windowButtons !== 'windows') center.prepend(arrows);
  else leftSide.append(arrows);
  applyTips();
  render();
}

let blurTimer = 0;
function setFocused(focused) {
  clearTimeout(blurTimer);
  if (focused) document.body.classList.remove('blurred');
  else blurTimer = setTimeout(() => document.body.classList.add('blurred'), 120);
}

async function loadState() {
  const observed = new Set();
  const watch = (event, apply, options) => listen(event, ({ payload }) => {
    observed.add(event);
    apply(payload);
  }, options);
  const listeners = await Promise.allSettled([
    win.onResized(onResize),
    win.onFocusChanged(({ payload }) => setFocused(payload)),
    watch('track', setTrack),
    watch('page-title', (title) => { page = title; if (label.disabled) render(); }),
    watch('waveform', (value) => { wave = value; }),
    watch('titlebar-config', setConfig),
    watch('site-theme', setLight),
    watch('settings-panel', (open) => settings.classList.toggle('active', !!open)),
    watch('update-status', setUpdate, { target: 'titlebar' }),
  ]);
  for (const result of listeners) {
    if (result.status === 'rejected') console.error(result.reason);
  }

  syncMax().catch(console.error);
  observed.clear();
  const state = await invoke('titlebar_state');
  if (!observed.has('track')) track = state.track;
  if (!observed.has('page-title')) page = state.page;
  if (!observed.has('waveform')) wave = state.waveform;
  if (!observed.has('site-theme')) setLight(state.light);
  if (!observed.has('settings-panel')) settings.classList.toggle('active', state.settingsOpen);
  previewUpdate = state.previewUpdate === true;
  setUpdate(observed.has('update-status') ? updateStatus : state.update);
  if (!observed.has('titlebar-config')) setConfig(state.config);
  else render();
}

applyTips();
render();
loadState().catch(console.error);
