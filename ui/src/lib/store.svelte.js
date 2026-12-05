import { invoke } from '@tauri-apps/api/core';

export const app = $state({
  settings: null,
  track: null,
  info: null,
  error: '',
});

let timer;
let saving;
let lastSaved = '';

export const typing = () => {
  const el = document.activeElement;
  return el?.tagName === 'TEXTAREA' || (el?.tagName === 'INPUT' && el.type === 'text');
};

export function scheduleSave() {
  const snap = JSON.stringify(app.settings);
  clearTimeout(timer);
  if (!app.settings) return;
  if (!saving && snap === lastSaved) {
    app.error = '';
    return;
  }
  if (typing()) timer = setTimeout(flushSave, 350);
  else flushSave();
}

export async function flushSave() {
  clearTimeout(timer);
  while (saving) await saving;
  const snap = JSON.stringify(app.settings);
  if (!app.settings || snap === lastSaved) {
    app.error = '';
    return;
  }

  saving = (async () => {
    try {
      const saved = await invoke('save_settings', { settings: JSON.parse(snap) });
      lastSaved = JSON.stringify(saved);
      if (snap !== lastSaved && JSON.stringify(app.settings) === snap) {
        app.settings = saved;
      }
      app.error = '';
    } catch (e) {
      app.error = String(e);
    }
  })().finally(() => { saving = null; });
  await saving;
}

export function applySettings(settings) {
  lastSaved = JSON.stringify(settings);
  app.settings = settings;
}

export async function loadSettings() {
  const settings = await invoke('get_settings');
  lastSaved = JSON.stringify(settings);
  app.settings = settings;
}
