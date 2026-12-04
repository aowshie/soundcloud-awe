<script>
  let { checked = $bindable(false), label = '' } = $props();
</script>

<button type="button" role="switch" aria-checked={checked} aria-label={label} class:on={checked} onclick={() => (checked = !checked)}>
  <span></span>
</button>

<style>
  button {
    position: relative;
    flex-shrink: 0;
    width: 40px;
    height: 24px;
    border: 0;
    padding: 0;
    border-radius: 12px;
    background: var(--toggle-off);
    cursor: pointer;
    transition: background-color 220ms ease;
  }
  button.on { background: var(--accent); }
  span {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 20px;
    height: 20px;
    border-radius: 50%;
    background: #fff;
    box-shadow: 0 2px 5px rgba(0, 0, 0, 0.18), 0 0 1px rgba(0, 0, 0, 0.2);
    transition: transform 260ms cubic-bezier(0.32, 0.72, 0.28, 1.08), width 160ms ease;
  }
  .on span { transform: translateX(16px); }
  @media (prefers-reduced-motion: no-preference) {
    button:active span { width: 24px; }
    .on:active span { transform: translateX(12px); }
  }
  @media (prefers-reduced-motion: reduce) {
    button, span { transition: none; }
  }
</style>
