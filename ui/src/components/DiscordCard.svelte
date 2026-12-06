<script>
  import logo from '../assets/icons/3.png';
  let { preview, t, active } = $props();

  const NOTE = 'M25.5.36A6.67 6.67 0 0 0 16.67 6.7v32.93a13.2 13.2 0 0 0-5-.97C5.23 38.66 0 43.13 0 48.66s5.23 10 11.67 10 11.66-4.47 11.66-10V13.33L60 26.03v23.6a13.2 13.2 0 0 0-5-.97c-6.43 0-11.67 4.47-11.67 10s5.24 10 11.67 10 11.67-4.47 11.67-10v-39.9c0-2.47-1.57-4.67-3.94-5.5z';

  let now = $state(Date.now());
  let pausedAt = $state(0);
  let tip = $state(null);
  let tipEl = $state();

  function showTip(e, text) {
    const r = e.currentTarget.getBoundingClientRect();
    tip = { text, anchor: r.left + r.width / 2, top: r.top, x: 0 };
  }

  $effect(() => {
    if (!tip || !tipEl) return;
    const w = tipEl.offsetWidth;
    const x = Math.min(Math.max(tip.anchor - w / 2, 8), window.innerWidth - w - 8);
    if (x !== tip.x) tip.x = x;
  });

  $effect(() => {
    if (preview?.visible && preview.paused) {
      if (!pausedAt) pausedAt = Date.now();
    } else {
      pausedAt = 0;
    }
  });

  $effect(() => {
    if (!active || !preview?.visible || (preview.startMs == null && !preview.paused)) return;
    const end = preview.endMs;
    const initial = Date.now();
    now = initial;
    if (end != null && initial >= end) return;
    const id = setInterval(() => {
      const current = Date.now();
      now = current;
      if (end != null && current >= end) clearInterval(id);
    }, 1000);
    return () => clearInterval(id);
  });

  const isUrl = (s) => typeof s === 'string' && s.startsWith('https://');
  function fallbackArtwork(e) {
    const img = e.currentTarget;
    if (img.getAttribute('src') !== logo) img.src = logo;
  }
  const fmt = (ms) => {
    const s = Math.max(0, Math.floor(ms / 1000));
    const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), sec = s % 60;
    return (h ? h + ':' + String(m).padStart(2, '0') : m) + ':' + String(sec).padStart(2, '0');
  };
  const elapsed = $derived(preview?.startMs == null ? 0 : Math.max(0, now - preview.startMs));
  const total = $derived(preview?.endMs == null || preview.startMs == null ? 0 : Math.max(0, preview.endMs - preview.startMs));
  const pct = $derived(total ? Math.min(100, (elapsed / total) * 100) : 0);
</script>

{#snippet hint(text)}
  <span class="hint" tabindex="0" role="note" aria-label={text} onmouseenter={(e) => showTip(e, text)} onfocus={(e) => showTip(e, text)} onmouseleave={() => (tip = null)} onblur={() => (tip = null)}><svg viewBox="0 0 14 14" aria-hidden="true"><path d="M5.1 5.1a1.9 1.9 0 1 1 2.6 1.75c-.5.22-.7.55-.7 1.05v.3" /><circle cx="7" cy="10" r=".8" /></svg></span>
{/snippet}

{#if tip}
  <div class="tip" bind:this={tipEl} style:left="{tip.x}px" style:top="{tip.top - 6}px">{tip.text}</div>
{/if}

{#if preview?.visible}
  <div class="card">
    <div class="member">
      <span class="avatar"></span>
      <div class="meta">
        <div class="you">{t('you')}</div>
        <div class="status">
          <svg viewBox="0 0 67 69" aria-hidden="true"><path d={NOTE} /></svg>
          <span class="clip">{preview.statusLine}</span>
          {#if preview.paused && preview.statusText === 'state'}{@render hint(t('artistPauseHint'))}{/if}
        </div>
      </div>
    </div>
    <div class="activity">
      <div class="head">{t('listeningTo')} {preview.name}</div>
      <div class="body">
        <img class="art" src={isUrl(preview.largeImage) ? preview.largeImage : logo} alt="" onerror={fallbackArtwork} />
        <div class="meta">
          <div class="details">{preview.details}</div>
          {#if preview.state}<div class="state">{preview.state}</div>{/if}
          {#if total}
            <div class="progress">
              <span class="time">{fmt(Math.min(elapsed, total))}</span>
              <div class="bar"><span style="width:{pct}%"></span></div>
              <span class="time">{fmt(total)}</span>
            </div>
          {:else if preview.startMs != null}
            <div class="time elapsed">{fmt(elapsed)}</div>
          {:else if preview.paused}
            <div class="own">
              <svg viewBox="0 0 67 69" aria-hidden="true"><path d={NOTE} /></svg>
              <span>{fmt(pausedAt ? now - pausedAt : 0)}</span>
              {@render hint(t('pauseTimerHint'))}
            </div>
          {/if}
        </div>
      </div>
    </div>
  </div>
{:else}
  <div class="card empty">{t('previewEmpty')}</div>
{/if}

<style>
  .card {
    border-radius: 16px;
    background: #2b2d31;
    color: #dbdee1;
    font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
  }
  .member { display: flex; align-items: center; gap: 10px; padding: 10px 12px; border-bottom: 1px solid #3f4147; }
  .avatar { flex: none; width: 32px; height: 32px; border-radius: 50%; background: #4e5058; }
  .you { font-size: 14px; line-height: 18px; font-weight: 500; color: #f2f3f5; }
  .status { display: flex; align-items: center; gap: 6px; min-width: 0; font-size: 12px; line-height: 16px; color: #b5bac1; }
  .status > svg { flex: none; width: 12px; height: 12px; fill: #23a55a; }
  .hint svg { display: block; width: 14px; height: 14px; }
  .hint path { fill: none; stroke: currentColor; stroke-width: 1.4; stroke-linecap: round; stroke-linejoin: round; }
  .hint circle { fill: currentColor; }
  .clip { min-width: 0; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .activity { padding: 12px; }
  .head { margin-bottom: 10px; font-size: 12px; line-height: 16px; font-weight: 600; color: #dbdee1; }
  .body { display: flex; align-items: center; gap: 12px; }
  .art { flex: none; width: 64px; height: 64px; border-radius: 8px; object-fit: cover; background: #1e1f22; }
  .meta { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .details, .state { overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
  .details { font-size: 14px; line-height: 18px; font-weight: 600; color: #f2f3f5; }
  .state { font-size: 13px; line-height: 17px; color: #b5bac1; }
  .progress { display: flex; align-items: center; gap: 8px; margin-top: 6px; }
  .bar { flex: 1; height: 4px; border-radius: 2px; background: #4e5058; overflow: hidden; }
  .bar span { display: block; height: 100%; background: #f2f3f5; }
  .time { flex: none; font-size: 12px; line-height: 16px; color: #b5bac1; }
  .elapsed { margin-top: 2px; }
  .own { display: flex; align-items: center; gap: 6px; margin-top: 2px; font-size: 12px; line-height: 16px; color: #23a55a; }
  .own > svg { width: 12px; height: 12px; fill: currentColor; }
  .hint {
    position: relative;
    flex: none;
    display: inline-block;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: #4e5058;
    color: #dbdee1;
    cursor: help;
    outline: none;
  }
  .tip {
    position: fixed;
    z-index: 20;
    width: max-content;
    max-width: min(240px, calc(100vw - 16px));
    padding: 6px 8px;
    border-radius: 8px;
    background: #111214;
    color: #dbdee1;
    font-size: 12px;
    font-weight: 400;
    line-height: 16px;
    white-space: normal;
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.3);
    pointer-events: none;
    transform: translateY(-100%);
    animation: tip-in 140ms ease;
  }
  @keyframes tip-in { from { opacity: 0; } }
  .empty { padding: 18px 16px; text-align: center; font-size: 13px; line-height: 18px; color: #949ba4; }
</style>
