<script>
  import { tick } from 'svelte';

  let { value = $bindable(), options, label } = $props();

  let root;
  let pill = $state({ x: 0, w: 0, ready: false });

  async function place() {
    await tick();
    const index = options.findIndex((o) => o.value === value);
    const button = root?.children[index + 1];
    if (!button) {
      pill = { ...pill, w: 0 };
      return;
    }
    pill = { x: button.offsetLeft, w: button.offsetWidth, ready: pill.ready || pill.w > 0 };
  }

  $effect(() => {
    value;
    options.map((o) => o.label).join();
    place();
  });

  $effect(() => {
    const observer = new ResizeObserver(() => place());
    observer.observe(root);
    return () => observer.disconnect();
  });
</script>

<div class="seg" role="group" aria-label={label} bind:this={root}>
  <span class="pill" class:animate={pill.ready} class:hidden={!pill.w} style:width="{pill.w}px" style:transform="translateX({pill.x}px)"></span>
  {#each options as o (o.value)}
    <button type="button" class:active={o.value === value} aria-pressed={o.value === value} onclick={() => (value = o.value)}>{o.label}</button>
  {/each}
</div>

<style>
  .seg {
    position: relative;
    display: flex;
    flex-shrink: 0;
    padding: 2px;
    border-radius: 9px;
    background: var(--field);
  }
  .pill {
    position: absolute;
    top: 2px;
    bottom: 2px;
    left: 0;
    border-radius: 7px;
    background: var(--seg-active);
    box-shadow: var(--seg-shadow);
  }
  .pill.hidden { opacity: 0; }
  .pill.animate { transition: transform 260ms cubic-bezier(0.32, 0.72, 0.28, 1), width 260ms cubic-bezier(0.32, 0.72, 0.28, 1); }
  button {
    position: relative;
    border: 0;
    padding: 4px 11px;
    border-radius: 7px;
    background: transparent;
    color: var(--fg-2);
    font-size: 12.5px;
    font-weight: 500;
    cursor: pointer;
    white-space: nowrap;
    transition: color 200ms ease;
  }
  button:hover { color: var(--fg); }
  button.active { color: var(--fg); }
  @media (prefers-reduced-motion: reduce) {
    .pill.animate { transition: none; }
  }
</style>
