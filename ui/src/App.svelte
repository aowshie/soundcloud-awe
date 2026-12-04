<script>
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { app, applySettings, flushSave, loadSettings, scheduleSave } from './lib/store.svelte.js';
  import { tr } from './lib/i18n.js';
  import Toggle from './components/Toggle.svelte';
  import Segmented from './components/Segmented.svelte';
  import DiscordCard from './components/DiscordCard.svelte';

  let loadError = $state('');
  let loading = $state(false);
  let revealed = false;
  let closing = false;
  let panelOpen = $state(false);
  let pageVisible = $state(!document.hidden);
  let preview = $state(null);
  let update = $state({ state: 'idle', version: '', error: '' });

  const lang = $derived(app.settings?.general.language ?? 'en');
  const t = (key, vars) => tr(lang, key, vars);

  async function load() {
    if (loading) return;
    loading = true;
    try {
      await loadSettings();
      loadError = '';
    } catch (e) {
      loadError = String(e);
    } finally {
      loading = false;
    }
    if (!revealed) {
      revealed = true;
      await tick();
      invoke('settings_panel', { action: 'ready' }).catch(console.error);
    }
  }
  async function close() {
    if (closing) return;
    closing = true;
    try {
      await flushSave();
      await invoke('settings_panel', { action: 'close' });
    } catch (e) {
      console.error(e);
    } finally {
      closing = false;
    }
  }

  let themeMode = $state(null);

  function setThemeMode(mode) {
    themeMode = mode;
    invoke('site_theme', { mode }).catch(console.error);
  }

  function setLight(light) {
    document.documentElement.classList.toggle('theme-light', !!light);
  }

  onMount(() => {
    let mounted = true;
    let trackRevision = 0;
    const onKeydown = (e) => {
      if (e.key === 'Escape' && !e.isComposing && !e.repeat) close();
    };
    const onVisibility = () => {
      pageVisible = !document.hidden;
      if (!pageVisible) flushSave();
    };
    document.addEventListener('keydown', onKeydown);
    document.addEventListener('visibilitychange', onVisibility);
    const subscriptions = [
      listen('track', ({ payload }) => {
        trackRevision++;
        app.track = payload;
      }),
      listen('settings', ({ payload }) => applySettings(payload)),
      listen('site-theme', ({ payload }) => setLight(payload)),
      listen('site-theme-mode', ({ payload }) => { themeMode = payload; }),
      listen('panel-open', () => {
        panelOpen = true;
        invoke('app_info').then((info) => {
          app.info = info;
          setLight(info.light);
          if (info.themeMode) themeMode = info.themeMode;
        }).catch(console.error);
      }),
      listen('panel-close', () => {
        panelOpen = false;
        flushSave();
      }),
    ];
    Promise.allSettled(subscriptions).then((results) => {
      for (const result of results) {
        if (result.status === 'rejected') console.error(result.reason);
      }
      if (!mounted) return;
      const revision = trackRevision;
      invoke('get_track').then((track) => {
        if (mounted && trackRevision === revision) app.track = track;
      }).catch(console.error);
      load();
    });
    return () => {
      mounted = false;
      document.removeEventListener('keydown', onKeydown);
      document.removeEventListener('visibilitychange', onVisibility);
      for (const subscription of subscriptions) {
        subscription.then((unsubscribe) => unsubscribe(), () => {}).catch(console.error);
      }
    };
  });

  $effect(() => {
    document.documentElement.lang = lang;
  });

  $effect(scheduleSave);

  $effect(() => {
    if (!panelOpen || !pageVisible || !app.settings?.discord.enabled) return;
    const cfg = JSON.parse(JSON.stringify(app.settings.discord));
    app.track;
    let active = true;
    const id = setTimeout(() => {
      invoke('discord_preview', { cfg }).then((p) => {
        if (active) preview = p;
      }).catch(console.error);
    }, 150);
    return () => {
      active = false;
      clearTimeout(id);
    };
  });

  async function checkUpdate() {
    update = { state: 'checking', version: '', error: '' };
    try {
      const u = await invoke('check_update');
      update = u ? { state: 'available', version: u.version, error: '' } : { state: 'none', version: '', error: '' };
    } catch (e) {
      update = { state: 'error', version: '', error: String(e) };
    }
  }
  async function installUpdate() {
    update = { ...update, state: 'installing' };
    try { await invoke('install_update'); } catch (e) { update = { state: 'error', version: '', error: String(e) }; }
  }

  const countFormat = $derived(new Intl.NumberFormat(lang === 'ru' ? 'ru-RU' : 'en-US'));
</script>

<main>
  {#if loadError || app.settings}
    <header>
      <h1>{t('settings')}</h1>
      <button class="close" onclick={close} title={t('close')} aria-label={t('close')}>&#xE8BB;</button>
    </header>
  {/if}

  {#if loadError}
    <p class="err" role="alert">{t('loadFailed', { e: loadError })}</p>
    <button class="link" onclick={load} disabled={loading}>{t('retry')}</button>
  {:else if app.settings}
    <section>
      <h2>{t('general')}</h2>
      <div class="group">
        <div class="row">
          <span class="name">{t('language')}</span>
          <Segmented label={t('language')} bind:value={app.settings.general.language} options={[
            { value: 'en', label: 'English' },
            { value: 'ru', label: 'Русский' },
          ]} />
        </div>
        <label class="row">
          <span class="name">{t('closeToTray')}</span>
          <Toggle bind:checked={app.settings.general.closeToTray} label={t('closeToTray')} />
        </label>
        <label class="row">
          <span class="name">{t('startMinimized')}</span>
          <Toggle bind:checked={app.settings.general.startMinimized} label={t('startMinimized')} />
        </label>
        <label class="row">
          <span class="txt">
            <span class="name">{t('streamerMode')}</span>
            <span class="hint">{t('streamerModeHint')}</span>
          </span>
          <Toggle bind:checked={app.settings.general.streamerMode} label={t('streamerMode')} />
        </label>
      </div>
    </section>

    <section>
      <h2>{t('appearance')}</h2>
      <div class="group">
        <div class="row">
          <span class="name">{t('theme')}</span>
          <Segmented label={t('theme')} bind:value={() => themeMode, setThemeMode} options={[
            { value: 'light', label: t('themeLight') },
            { value: 'dark', label: t('themeDark') },
            { value: 'automatic', label: t('themeAuto') },
          ]} />
        </div>
        <div class="row">
          <span class="name">{t('windowButtons')}</span>
          <Segmented label={t('windowButtons')} bind:value={app.settings.titlebar.windowButtons} options={[
            { value: 'macos', label: 'macOS' },
            { value: 'windows', label: 'Windows' },
          ]} />
        </div>
      </div>
    </section>

    <section>
      <h2>{t('titlebar')}</h2>
      <div class="group">
        <label class="row">
          <span class="txt">
            <span class="name">{t('tbShowTitle')}</span>
            <span class="hint">{t('tbShowTitleHint')}</span>
          </span>
          <Toggle bind:checked={app.settings.titlebar.showTitle} label={t('tbShowTitle')} />
        </label>
        {#if app.settings.titlebar.showTitle}
          <label class="row">
            <span class="txt">
              <span class="name">{t('tbEqualizer')}</span>
              <span class="hint">{t('tbEqualizerHint')}</span>
            </span>
            <Toggle bind:checked={app.settings.titlebar.equalizer} label={t('tbEqualizer')} />
          </label>
          <div class="row">
            <span class="name">{t('tbOnPause')}</span>
            <Segmented label={t('tbOnPause')} bind:value={app.settings.titlebar.onPause} options={[
              { value: 'track', label: t('tbPauseTrack') },
              { value: 'page', label: t('tbPausePage') },
            ]} />
          </div>
        {/if}
      </div>
    </section>

    <section>
      <h2>{t('discord')}</h2>
      <div class="group">
        <label class="row">
          <span class="txt">
            <span class="name">{t('showActivity')}</span>
            <span class="hint">{t('showActivityHint')}</span>
          </span>
          <Toggle bind:checked={app.settings.discord.enabled} label={t('showActivity')} />
        </label>

        {#if app.settings.discord.enabled}
          <div class="row preview"><DiscordCard {preview} {t} active={panelOpen && pageVisible} /></div>
          <label class="row stack">
            <span class="name">{t('line1')}</span>
            <input type="text" bind:value={app.settings.discord.details} spellcheck="false" maxlength="128" placeholder="{'{title}'}" />
          </label>
          <label class="row stack">
            <span class="name">{t('line2')}</span>
            <input type="text" bind:value={app.settings.discord.state} spellcheck="false" maxlength="128" placeholder="{'{artist}'}" />
          </label>
          <div class="row">
            <span class="name">{t('time')}</span>
            <Segmented label={t('time')} bind:value={app.settings.discord.timer} options={[
              { value: 'remaining', label: t('timeBar') },
              { value: 'elapsed', label: t('timeElapsed') },
              { value: 'off', label: t('timeOff') },
            ]} />
          </div>
          <div class="row">
            <span class="name">{t('onPause')}</span>
            <Segmented label={t('onPause')} bind:value={app.settings.discord.onPause} options={[
              { value: 'show', label: t('pauseShow') },
              { value: 'hide', label: t('pauseHide') },
            ]} />
          </div>
          <div class="row">
            <span class="name">{t('memberList')}</span>
            <Segmented label={t('memberList')} bind:value={app.settings.discord.statusText} options={[
              { value: 'name', label: t('statusApp') },
              { value: 'state', label: t('statusArtist') },
              { value: 'details', label: t('statusTrack') },
            ]} />
          </div>
        {/if}
      </div>
      {#if app.settings.discord.enabled}
        <p class="note">{t('templatesNote')}</p>
      {/if}
    </section>

    <section>
      <h2>{t('ads')}</h2>
      <div class="group">
        <label class="row">
          <span class="txt">
            <span class="name">{t('blockAds')}</span>
            {#if app.settings.adblock.enabled && app.info?.blocked}
              <span class="hint">{t('blocked', { n: countFormat.format(app.info.blocked) })}</span>
            {/if}
          </span>
          <Toggle bind:checked={app.settings.adblock.enabled} label={t('blockAds')} />
        </label>
      </div>
    </section>

    <footer>
      <span>SoundCloud Awe {app.info?.version ?? ''}</span>
      {#if app.info?.updateConfigured || app.error}
        <div class="footer-actions">
          {#if app.info?.updateConfigured}
            {#if update.state === 'available'}
              <button class="link" onclick={installUpdate}>{t('updateAvailable', { v: update.version })}</button>
            {:else if update.state === 'checking'}
              <span>{t('checking')}</span>
            {:else if update.state === 'installing'}
              <span>{t('installing')}</span>
            {:else}
              {#if update.state === 'none'}<span>{t('upToDate')}</span>{/if}
              {#if update.state === 'error'}<span class="err" role="alert">{update.error}</span>{/if}
              <button class="link" onclick={checkUpdate}>{t('checkUpdates')}</button>
            {/if}
          {/if}
          {#if app.error}
            <span class="err" role="alert">{app.error}</span>
            <button class="link" onclick={flushSave}>{t('retrySave')}</button>
          {/if}
        </div>
      {/if}
    </footer>
  {/if}
</main>

<style>
  main { padding: 16px 18px 20px; }
  header { display: flex; align-items: center; justify-content: space-between; margin-bottom: 18px; }
  h1 { margin: 0; font-size: 17px; font-weight: 600; letter-spacing: -0.01em; }
  .close {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--fg-2);
    font-family: "Segoe Fluent Icons", "Segoe MDL2 Assets";
    font-size: 10px;
    cursor: pointer;
    transition: background-color var(--motion-fast), color var(--motion-fast), scale var(--motion-fast);
  }
  .close:hover { background: var(--hover); color: var(--fg); }
  section { margin-bottom: 22px; }
  h2 { margin: 0 0 8px 2px; font-size: 12px; font-weight: 600; color: var(--fg-3); text-transform: uppercase; letter-spacing: 0.06em; }
  .group { border-radius: 10px; background: var(--card); overflow: hidden; }
  .row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px 14px; min-height: 46px; padding: 8px 12px; }
  .row.stack { flex-direction: column; align-items: stretch; gap: 6px; padding: 10px 12px; }
  .row + .row { border-top: 1px solid var(--line); }
  label.row { cursor: pointer; }
  .row.preview { display: block; padding: 10px 12px; }
  .txt { display: flex; flex-direction: column; min-width: 0; }
  .name { color: var(--fg); }
  .hint { margin-top: 1px; font-size: 12px; color: var(--fg-3); }
  .note { margin: 8px 2px 0; font-size: 12px; color: var(--fg-3); }
  footer {
    display: grid;
    gap: 6px;
    padding: 4px 2px;
    font-size: 12px;
    color: var(--fg-3);
    text-align: center;
    overflow-wrap: anywhere;
  }
  .footer-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 6px;
  }
  .link {
    border: 0;
    padding: 0;
    background: none;
    color: var(--fg-2);
    font-size: 12px;
    cursor: pointer;
    transition: color var(--motion-fast), scale var(--motion-fast);
  }
  .link:hover { color: var(--fg); text-decoration: underline; }
  .err { color: #ff6b5b; }
</style>
