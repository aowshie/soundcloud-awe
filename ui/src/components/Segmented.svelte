<script>
  let { value = $bindable(), options, label } = $props();
</script>

<div class="seg" role="group" aria-label={label}>
  {#each options as o (o.value)}
    <button type="button" class:active={o.value === value} aria-pressed={o.value === value} onclick={() => (value = o.value)}>{o.label}</button>
  {/each}
</div>

<style>
  .seg { display: flex; gap: 2px; padding: 2px; border-radius: 8px; background: var(--field); }
  button {
    border: 0;
    padding: 4px 11px;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-2);
    font-size: 12.5px;
    cursor: pointer;
    white-space: nowrap;
    transition: background-color var(--motion-fast), color var(--motion-fast), scale var(--motion-fast);
  }
  button:hover { color: var(--fg); }
  button.active { background: var(--seg-active); color: var(--fg); box-shadow: var(--seg-shadow); }
</style>
