<script>
  import { onMount, tick } from 'svelte';
  import { fade, fly } from 'svelte/transition';
  import { cubicOut } from 'svelte/easing';
  import { invoke } from '@tauri-apps/api/core';
  import { listen } from '@tauri-apps/api/event';
  import { app, applySettings, flushSave, loadSettings, scheduleSave, typing } from './lib/store.svelte.js';
  import { tr } from './lib/i18n.js';
  import Toggle from './components/Toggle.svelte';
  import Segmented from './components/Segmented.svelte';
  import DiscordCard from './components/DiscordCard.svelte';
  import Icon from './components/Icon.svelte';
  import { appIcons } from './lib/appIcons.js';

  let loadError = $state('');
  let loading = $state(false);
  let revealed = false;
  let closing = false;
  let panelOpen = $state(false);
  let pageVisible = $state(!document.hidden);
  let preview = $state(null);
  let update = $state({ available: null, installing: false, error: null });
  let checking = $state(false);
  let upToDate = $state(false);
  let checkError = $state('');
  let authorError = $state('');
  let screen = $state('main');
  let scrollTops = $state({ main: 0, discord: 0 });
  const scrolled = $derived(scrollTops[screen] > 30);

  const reduced = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const still = () => reduced || !panelOpen;
  const slide = (node, { x }) => fly(node, { x: still() ? 0 : x, duration: still() ? 0 : 280, easing: cubicOut, opacity: 0 });
  const appear = (node) => fade(node, { duration: still() ? 0 : 180 });

  function go(next) {
    if (next === screen) return;
    if (next !== 'main') scrollTops[next] = 0;
    screen = next;
  }

  function scroller(node, name) {
    node.scrollTop = scrollTops[name];
    const onScroll = () => { scrollTops[name] = node.scrollTop; };
    node.addEventListener('scroll', onScroll, { passive: true });
    return { destroy: () => node.removeEventListener('scroll', onScroll) };
  }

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
    let updateRevision = 0;
    const onKeydown = (e) => {
      if (e.key !== 'Escape' || e.isComposing || e.repeat) return;
      if (screen !== 'main') go('main');
      else close();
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
      listen('update-status', ({ payload }) => {
        updateRevision++;
        update = payload;
        checkError = '';
        if (payload.available) upToDate = false;
      }, { target: 'settings' }),
      listen('panel-open', () => {
        panelOpen = true;
        const revision = updateRevision;
        invoke('app_info').then((info) => {
          app.info = info;
          if (revision === updateRevision) update = info.update;
          setLight(info.light);
          if (info.themeMode) themeMode = info.themeMode;
        }).catch(console.error);
      }),
      listen('panel-close', () => {
        panelOpen = false;
        if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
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
        if (active) preview = { ...p, statusText: cfg.statusText };
      }).catch(console.error);
    }, typing() ? 150 : 0);
    return () => {
      active = false;
      clearTimeout(id);
    };
  });

  async function checkUpdate() {
    checking = true;
    upToDate = false;
    checkError = '';
    try {
      upToDate = !(await invoke('check_update'));
    } catch (e) {
      checkError = String(e);
    } finally {
      checking = false;
    }
  }
  async function installUpdate() {
    checkError = '';
    try { await invoke('install_update'); } catch (e) { checkError = String(e); }
  }

  async function openAuthor() {
    authorError = '';
    try { await invoke('plugin:opener|open_url', { url: 'https://aowshie.cc/' }); }
    catch (e) { authorError = String(e); }
  }

  const countFormat = $derived(new Intl.NumberFormat(lang === 'ru' ? 'ru-RU' : 'en-US'));
</script>


<main>
  <nav class="nav" class:scrolled={scrolled || loadError}>
    <div class="nav-l">
      {#if screen !== 'main'}
        <button class="back" onclick={() => go('main')} transition:appear>
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 5l-7 7 7 7" /></svg>
          {t('settings')}
        </button>
      {/if}
    </div>
    <div class="nav-t">
      <span class:on={screen === 'main' && (scrolled || loadError)}>{t('settings')}</span>
      <span class:on={screen === 'discord' && scrolled}>{t('discord')}</span>
      <span class:on={screen === 'appIcon' && scrolled}>{t('appIcon')}</span>
    </div>
    <div></div>
  </nav>

  {#if loadError}
    <div class="screen">
      <p class="foot err" role="alert">{t('loadFailed', { e: loadError })}</p>
      <button class="link" onclick={load} disabled={loading}>{t('retry')}</button>
    </div>
  {:else if app.settings}
    <div class="screens">
      {#if screen === 'main'}
        <div class="screen" use:scroller={'main'} transition:slide={{ x: -70 }}>
          <h1 class="large">{t('settings')}</h1>

          <section>
            <h2>{t('general')}</h2>
            <div class="group">
              <div class="row wrap">
                <Icon name="language" />
                <span class="name">{t('language')}</span>
                <Segmented label={t('language')} bind:value={app.settings.general.language} options={[
                  { value: 'en', label: 'English' },
                  { value: 'ru', label: 'Русский' },
                ]} />
              </div>
              <label class="row">
                <Icon name="tray" />
                <span class="name">{t('closeToTray')}</span>
                <Toggle bind:checked={app.settings.general.closeToTray} label={t('closeToTray')} />
              </label>
              <label class="row">
                <Icon name="minimized" />
                <span class="name">{t('startMinimized')}</span>
                <Toggle bind:checked={app.settings.general.startMinimized} label={t('startMinimized')} />
              </label>
              {#if app.info?.updateConfigured}
                <label class="row">
                  <Icon name="refresh" />
                  <span class="name">{t('checkUpdatesOnStartup')}</span>
                  <Toggle bind:checked={app.settings.general.checkUpdatesOnStartup} label={t('checkUpdatesOnStartup')} />
                </label>
              {/if}
            </div>
          </section>

          <section>
            <h2>{t('appearance')}</h2>
            <div class="group">
              <button class="row" onclick={() => go('appIcon')}>
                <Icon name="appIcon" />
                <span class="name">{t('appIcon')}</span>
                <img width="26" height="26" src={appIcons[app.settings.appIcon]} alt={t('iconVariant', { n: app.settings.appIcon })} />
                <svg class="chev" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5l7 7-7 7" /></svg>
              </button>
              <div class="row wrap">
                <Icon name="theme" />
                <span class="name">{t('theme')}</span>
                <Segmented label={t('theme')} bind:value={() => themeMode, setThemeMode} options={[
                  { value: 'light', label: t('themeLight') },
                  { value: 'dark', label: t('themeDark') },
                  { value: 'automatic', label: t('themeAuto') },
                ]} />
              </div>
              <div class="row wrap">
                <Icon name="buttons" />
                <span class="name">{t('windowButtons')}</span>
                <Segmented label={t('windowButtons')} bind:value={app.settings.titlebar.windowButtons} options={[
                  { value: 'macos', label: 'macOS' },
                  { value: 'windows', label: 'Windows' },
                ]} />
              </div>
              <label class="row">
                <Icon name="streamer" />
                <span class="name">{t('streamerMode')}</span>
                <Toggle bind:checked={app.settings.general.streamerMode} label={t('streamerMode')} />
              </label>
            </div>
            <p class="foot">{t('streamerFoot')}</p>
          </section>

          <section>
            <h2>{t('titlebar')}</h2>
            <div class="group">
              <label class="row">
                <Icon name="title" />
                <span class="name">{t('tbShowTitle')}</span>
                <Toggle bind:checked={app.settings.titlebar.showTitle} label={t('tbShowTitle')} />
              </label>
              {#if app.settings.titlebar.showTitle}
                <label class="row">
                  <Icon name="equalizer" />
                  <span class="name">{t('tbEqualizer')}</span>
                  <Toggle bind:checked={app.settings.titlebar.equalizer} label={t('tbEqualizer')} />
                </label>
                <div class="row wrap">
                  <Icon name="pause" />
                  <span class="name">{t('tbOnPause')}</span>
                  <Segmented label={t('tbOnPause')} bind:value={app.settings.titlebar.onPause} options={[
                    { value: 'track', label: t('tbPauseTrack') },
                    { value: 'page', label: t('tbPausePage') },
                  ]} />
                </div>
              {/if}
            </div>
            <p class="foot">{t('titlebarFoot')}</p>
          </section>

          <section>
            <h2>{t('integrations')}</h2>
            <div class="group">
              <button class="row" onclick={() => go('discord')}>
                <Icon name="discord" />
                <span class="name">{t('discord')}</span>
                <span class="value">{app.settings.discord.enabled ? t('on') : t('off')}</span>
                <svg class="chev" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5l7 7-7 7" /></svg>
              </button>
              <label class="row">
                <Icon name="shield" />
                <span class="name">{t('blockAds')}</span>
                <Toggle bind:checked={app.settings.adblock.enabled} label={t('blockAds')} />
              </label>
            </div>
            <p class="foot">
              {app.settings.adblock.enabled && app.info?.blocked ? t('blocked', { n: countFormat.format(app.info.blocked) }) : t('blockedNone')}
            </p>
          </section>

          <footer>
            <span>SoundCloud ℮ {app.info?.version ?? ''}</span>
            {#if app.info?.updateConfigured}
              <div class="footer-actions">
                {#if update.installing}
                  <span>{t('installing')}</span>
                {:else if checking}
                  <span>{t('checking')}</span>
                {:else}
                  {#if checkError || update.error}<span class="err" role="alert">{checkError || update.error}</span>{/if}
                  {#if update.available}
                    <button class="link" onclick={installUpdate}>{t('updateAvailable', { v: update.available.version })}</button>
                  {:else}
                    {#if upToDate}<span>{t('upToDate')}</span>{/if}
                    <button class="link" onclick={checkUpdate}>{t('checkUpdates')}</button>
                  {/if}
                {/if}
              </div>
            {/if}
            <button class="link author" onclick={openAuthor}>by aowshie</button>
            {#if authorError}<span class="err" role="alert">{authorError}</span>{/if}
            {#if app.error}
              <div class="footer-actions">
                <span class="err" role="alert">{app.error}</span>
                <button class="link" onclick={flushSave}>{t('retrySave')}</button>
              </div>
            {/if}
          </footer>
        </div>
      {:else if screen === 'appIcon'}
        <div class="screen" use:scroller={'appIcon'} transition:slide={{ x: 90 }}>
          <h1 class="large">{t('appIcon')}</h1>
          <div class="group" role="radiogroup" aria-label={t('appIcon')}>
            {#each Object.entries(appIcons) as [id, src] (id)}
              <label class="row">
                <img width="48" height="48" {src} alt="" />
                <span class="name">{t('iconVariant', { n: id })}</span>
                <input type="radio" name="app-icon" value={id} bind:group={app.settings.appIcon} />
              </label>
            {/each}
          </div>
        </div>
      {:else}
        <div class="screen" use:scroller={'discord'} transition:slide={{ x: 90 }}>
          <h1 class="large">{t('discord')}</h1>

          <section>
            <div class="group">
              <label class="row">
                <Icon name="discord" />
                <span class="name">{t('showActivity')}</span>
                <Toggle bind:checked={app.settings.discord.enabled} label={t('showActivity')} />
              </label>
            </div>
            <p class="foot">{t('showActivityHint')}</p>
          </section>

          {#if app.settings.discord.enabled}
            <section>
              <h2>{t('preview')}</h2>
              <div class="preview"><DiscordCard {preview} {t} active={panelOpen && pageVisible} /></div>
            </section>

            <section>
              <h2>{t('text')}</h2>
              <div class="group plain">
                <label class="row stack">
                  <span class="name">{t('line1')}</span>
                  <input type="text" bind:value={app.settings.discord.details} spellcheck="false" maxlength="128" placeholder="{'{title}'}" />
                </label>
                <label class="row stack">
                  <span class="name">{t('line2')}</span>
                  <input type="text" bind:value={app.settings.discord.state} spellcheck="false" maxlength="128" placeholder="{'{artist}'}" />
                </label>
              </div>
              <p class="foot">{t('templatesNote')}</p>
            </section>

            <section>
              <h2>{t('display')}</h2>
              <div class="group plain">
                <div class="row wrap">
                  <span class="name">{t('time')}</span>
                  <Segmented label={t('time')} bind:value={app.settings.discord.timer} options={[
                    { value: 'remaining', label: t('timeBar') },
                    { value: 'elapsed', label: t('timeElapsed') },
                    { value: 'off', label: t('timeOff') },
                  ]} />
                </div>
                <div class="row wrap">
                  <span class="name">{t('onPause')}</span>
                  <Segmented label={t('onPause')} bind:value={app.settings.discord.onPause} options={[
                    { value: 'show', label: t('pauseShow') },
                    { value: 'hide', label: t('pauseHide') },
                  ]} />
                </div>
                <div class="row wrap">
                  <span class="name">{t('memberList')}</span>
                  <Segmented label={t('memberList')} bind:value={app.settings.discord.statusText} options={[
                    { value: 'name', label: t('statusApp') },
                    { value: 'state', label: t('statusArtist') },
                    { value: 'details', label: t('statusTrack') },
                  ]} />
                </div>
              </div>
            </section>
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</main>

<style>
  main { position: relative; height: 100%; overflow: hidden; }

  .nav {
    position: absolute;
    top: 0;
    left: 0;
    right: 0;
    z-index: 5;
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    align-items: center;
    height: 48px;
    padding: 0 12px;
  }
  .nav::before {
    content: '';
    position: absolute;
    inset: 0 0 -28px;
    z-index: -1;
    pointer-events: none;
    background: linear-gradient(to bottom, rgb(var(--nav-fade) / 0.94) 0%, rgb(var(--nav-fade) / 0.86) 40%, rgb(var(--nav-fade) / 0.5) 70%, rgb(var(--nav-fade) / 0.16) 88%, rgb(var(--nav-fade) / 0) 100%);
    opacity: 0;
    transition: opacity 220ms ease;
  }
  .nav.scrolled::before { opacity: 1; }
  .nav-l { justify-self: start; }
  .nav-t { display: grid; font-size: 14px; font-weight: 600; }
  .nav-t span { grid-area: 1 / 1; text-align: center; opacity: 0; transition: opacity 200ms ease; }
  .nav-t span.on { opacity: 1; }


  .back {
    display: flex;
    align-items: center;
    gap: 1px;
    border: 0;
    padding: 4px 6px 4px 0;
    background: none;
    color: var(--accent);
    font-size: 14px;
    cursor: pointer;
  }
  .back svg { width: 20px; height: 20px; fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; }
  .back:hover { filter: brightness(1.12); }

  .large { margin: 0 4px 18px; font-size: 28px; font-weight: 700; line-height: 1.15; letter-spacing: -0.02em; text-align: center; }

  .screens { position: absolute; inset: 0; }
  .screen { position: absolute; inset: 0; overflow-y: auto; overscroll-behavior: contain; padding: 48px 16px 28px; }

  section { margin-bottom: 26px; }
  h2 { margin: 0 0 7px; font-size: 13px; font-weight: 500; color: var(--fg-3); text-align: center; }

  .group { border-radius: 16px; background: var(--card); overflow: hidden; }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 46px;
    padding: 8px 16px;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
  }
  .row.wrap { flex-wrap: wrap; row-gap: 8px; }
  .row input[type="radio"] { accent-color: var(--accent); }
  .row input[type="radio"]:focus-visible { outline: 2px solid var(--accent); }
  .row.wrap > :global(.seg) { margin-left: auto; }
  .row + .row::before {
    content: "";
    position: absolute;
    top: 0;
    right: 0;
    left: 47px;
    height: 1px;
    background: var(--line);
  }
  .plain .row + .row::before { left: 16px; }
  label.row, button.row { cursor: pointer; transition: background-color 120ms ease; }
  label.row:not(.stack):active, button.row:active:not(:disabled) { background: var(--press); scale: 1; }
  label.row.stack { cursor: default; }
  button.row:disabled { cursor: default; }
  .name { flex: 1 1 auto; min-width: 0; }
  .row.stack { flex-direction: column; align-items: stretch; gap: 6px; padding: 10px 16px 12px; }
  .row.stack .name { font-size: 12.5px; color: var(--fg-2); text-align: center; }
  .value { flex: none; color: var(--fg-3); }
  .chev { flex: none; width: 15px; height: 15px; margin: 0 -3px 0 -6px; fill: none; stroke: var(--fg-3); stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; opacity: 0.7; }

  .foot { margin: 7px 16px 0; font-size: 12px; line-height: 1.4; color: var(--fg-3); overflow-wrap: anywhere; text-align: center; }
  .err { color: #ff453a; }
  .preview { border-radius: 16px; }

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
  .author {
    justify-self: center;
    opacity: 0.6;
    transition: opacity var(--motion-fast), scale var(--motion-fast);
  }
  .author:hover {
    color: var(--fg-2);
    opacity: 0.85;
    text-decoration: none;
  }
</style>
