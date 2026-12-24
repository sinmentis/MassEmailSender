<script lang="ts">
  import type { Snippet } from "svelte";

  let { title, onclose, children }: { title: string; onclose: () => void; children: Snippet } = $props();
  let dialog: HTMLDialogElement;
  const id = $props.id();

  $effect(() => dialog.showModal());
</script>

<!-- The browser keeps the focus inside, closes on Escape and gives the focus back. -->
<dialog bind:this={dialog} aria-labelledby={id} {onclose}>
  <h2 {id}>{title}</h2>
  {@render children()}
</dialog>

<style>
  h2 {
    margin-bottom: 14px;
    font-size: 17px;
  }
</style>
