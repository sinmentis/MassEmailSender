<script lang="ts">
  import { t } from "../lib/i18n.svelte";
  import { store } from "../lib/store.svelte";

  let { create }: { create: () => void } = $props();
  const hasAccount = $derived(store.accounts.length > 0);
</script>

<div class="page">
  <div class="empty">
    <h1>{t("welcome.title")}</h1>
    <p>{t("welcome.body")}</p>
    <ol>
      <li class={{ done: hasAccount }}>{t("welcome.step1")}</li>
      <li>{t("welcome.step2")}</li>
      <li>{t("welcome.step3")}</li>
    </ol>
    <div class="row">
      {#if hasAccount}
        <button class="primary" onclick={create}>{t("welcome.campaign")}</button>
      {:else}
        <button class="primary" onclick={() => (store.view = { page: "accounts" })}>{t("welcome.accounts")}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .empty {
    justify-items: start;
    text-align: start;
    gap: 16px;
    padding-top: 12vh;
  }
  ol {
    margin: 0;
    padding-inline-start: 22px;
    display: grid;
    gap: 6px;
  }
  .done {
    color: var(--muted);
    text-decoration: line-through;
  }
</style>
