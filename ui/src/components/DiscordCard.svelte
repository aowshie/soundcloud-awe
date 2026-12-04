<script>
  import logo from '../assets/logo.png';
  let { preview, t, active } = $props();

  let now = $state(Date.now());
  $effect(() => {
    if (!active || !preview?.visible || preview.startMs == null) return;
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

{#if preview?.visible}
  <div class="card">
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
        {/if}
      </div>
    </div>
  </div>
{:else}
  <div class="card empty">{t('previewEmpty')}</div>
{/if}

<style>
  .card {
    padding: 12px;
    border-radius: 8px;
    background: #2b2d31;
    color: #dbdee1;
    font-family: "Segoe UI Variable Text", "Segoe UI", system-ui, sans-serif;
  }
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
  .empty { padding: 18px 16px; text-align: center; font-size: 13px; line-height: 18px; color: #949ba4; }
</style>
