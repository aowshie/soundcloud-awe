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
    width: 36px;
    height: 20px;
    border: 0;
    padding: 0;
    border-radius: 10px;
    background: var(--toggle-off);
    cursor: pointer;
    transition: background-color var(--motion-standard), scale var(--motion-fast);
  }
  button.on { background: var(--accent); }
  span {
    position: absolute;
    top: 2px;
    left: 2px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: transform var(--motion-standard) cubic-bezier(0.3, 0.7, 0.4, 1);
  }
  .on span { transform: translateX(16px); }
</style>
