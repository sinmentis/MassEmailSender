<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { onMount } from "svelte";
  import { api } from "./lib/api";
  import { day, language, t } from "./lib/i18n.svelte";
  import { processed, total } from "./lib/logic";
  import Modal from "./lib/Modal.svelte";
  import { attempt, dismiss, refreshAccounts, refreshCampaigns, store, type View } from "./lib/store.svelte";
  import Accounts from "./pages/Accounts.svelte";
  import Campaign from "./pages/Campaign.svelte";
  import Home from "./pages/Home.svelte";
  import Settings from "./pages/Settings.svelte";
  import Suppressions from "./pages/Suppressions.svelte";

  onMount(() => {
    attempt(async () => {
      await Promise.all([refreshCampaigns(), refreshAccounts()]);
      const latest = store.campaigns.find((c) => c.state === "sending") ?? store.campaigns[0];
      if (latest) store.view = { page: "campaign", id: latest.id };
      store.loaded = true;
    });
    // Fast servers report many changes a second; looking four times a second is enough.
    let waiting = false;
    const stop = listen("campaign-changed", () => {
      if (waiting) return;
      waiting = true;
      setTimeout(() => {
        waiting = false;
        attempt(() => Promise.all([refreshCampaigns(), refreshAccounts()]));
      }, 250);
    });
    return () => void stop.then((f) => f());
  });

  $effect(() => {
    document.documentElement.lang = language() === "zh" ? "zh-CN" : "en";
  });

  async function create() {
    await attempt(async () => {
      const id = await api.createCampaign(t("campaign.defaultName", { date: day(Date.now()) }));
      await refreshCampaigns();
      store.view = { page: "campaign", id };
    });
  }

  const q = $derived(store.question);
  const r = $derived(store.report);
  const pages = ["accounts", "suppressions", "settings"] as const;
  const isOpen = (page: View["page"]) => (store.view.page === page ? "page" : undefined);
  const isCampaign = (id: number) => (store.view.page === "campaign" && store.view.id === id ? "page" : undefined);
</script>

<div class="window">
  <nav aria-label={t("nav.campaigns")}>
    <div class="heading">
      <h2>{t("nav.campaigns")}</h2>
      <button class="new" onclick={create}>{t("nav.new")}</button>
    </div>
    <ul class="campaigns">
      {#each store.campaigns as c (c.id)}
        <li>
          <button class="item" aria-current={isCampaign(c.id)} onclick={() => (store.view = { page: "campaign", id: c.id })}>
            <span class="name">{c.name || t("campaign.name")}</span>
            <span class="state">
              {t(`state.${c.state}`)}
              {#if (c.state === "sending" || c.state === "paused") && total(c.counts) > 0}
                <span class="number">{Math.floor((processed(c.counts) / total(c.counts)) * 100)}%</span>
              {/if}
            </span>
          </button>
        </li>
      {:else}
        {#if store.loaded}<li class="none">{t("nav.empty")}</li>{/if}
      {/each}
    </ul>
    <ul>
      {#each pages as page (page)}
        <li>
          <button class="item" aria-current={isOpen(page)} onclick={() => (store.view = { page })}>{t(`nav.${page}`)}</button>
        </li>
      {/each}
    </ul>
  </nav>

  <main>
    {#if !store.loaded}
      <p class="empty hint">{t("common.loading")}</p>
    {:else if store.view.page === "campaign"}
      {#key store.view.id}
        <Campaign id={store.view.id} />
      {/key}
    {:else if store.view.page === "accounts"}
      <Accounts />
    {:else if store.view.page === "suppressions"}
      <Suppressions />
    {:else if store.view.page === "settings"}
      <Settings />
    {:else}
      <Home {create} />
    {/if}
  </main>
</div>

<div class="notices">
  <div role="status">
    {#each store.notices.filter((n) => !n.bad) as notice (notice.id)}
      <p class="notice">{notice.text}</p>
    {/each}
  </div>
  <div role="alert">
    {#each store.notices.filter((n) => n.bad) as notice (notice.id)}
      <p class="notice bad">
        <span>{notice.text}</span>
        <button class="quiet" onclick={() => dismiss(notice.id)}>{t("common.close")}</button>
      </p>
    {/each}
  </div>
</div>

{#if q}
  <Modal title={q.title} onclose={() => q.answer(false)}>
    <p>{q.body}</p>
    <div class="row actions">
      <!-- svelte-ignore a11y_autofocus -- the safe answer is the one that Enter gives -->
      <button autofocus onclick={() => q.answer(false)}>{t("common.cancel")}</button>
      <button class={q.danger ? "danger" : "primary"} onclick={() => q.answer(true)}>{q.confirm}</button>
    </div>
  </Modal>
{/if}

{#if r}
  <Modal title={t("import.title")} onclose={() => (store.report = null)}>
    <div class="stack">
      <p>
        {t("import.added", { n: r.added })}
        {#if r.duplicates}<br />{t("import.duplicates", { n: r.duplicates })}{/if}
        <br />{t("import.rejected", { n: r.rejected.length })}
      </p>
      <ul class="rejected">
        {#each r.rejected.slice(0, 100) as bad, i (i)}
          <li><span class="hint">{t("import.line", { line: bad.line })}</span> <code>{bad.value || "—"}</code></li>
        {/each}
      </ul>
      {#if r.rejected.length > 100}<p class="hint">{t("import.more", { n: r.rejected.length - 100 })}</p>{/if}
      <div class="row actions"><button onclick={() => (store.report = null)}>{t("common.close")}</button></div>
    </div>
  </Modal>
{/if}

<style>
  .window {
    display: grid;
    grid-template-columns: 224px minmax(0, 1fr);
    height: 100%;
  }
  nav {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    padding: 16px 10px;
    background: var(--frame);
    color: var(--frame-ink);
  }
  nav :focus-visible {
    outline-color: var(--frame-ink);
  }
  .heading {
    display: grid;
    gap: 10px;
    padding: 0 6px 4px;
  }
  .heading h2 {
    font-size: 14px;
    color: var(--frame-muted);
    font-weight: 500;
  }
  .new {
    border-color: var(--frame-ink);
    background: var(--frame-ink);
    color: #33341d;
    font-weight: 600;
  }
  .new:hover:not(:disabled) {
    background: #fff;
  }
  ul {
    display: grid;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .campaigns {
    flex: 1;
    align-content: start;
    min-height: 60px;
    overflow: auto;
    padding: 3px;
    margin: -3px;
  }
  .none {
    padding: 6px;
    color: var(--frame-muted);
  }
  .item {
    display: grid;
    width: 100%;
    justify-items: start;
    justify-content: stretch;
    gap: 0;
    padding: 6px 10px;
    border: 0;
    background: none;
    color: inherit;
    text-align: start;
  }
  .item:hover:not(:disabled) {
    background: color-mix(in srgb, var(--frame-active) 55%, transparent);
  }
  .item[aria-current] {
    background: var(--frame-active);
  }
  .name {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .state {
    color: var(--frame-muted);
    font-size: 12.5px;
  }
  main {
    min-width: 0;
    min-height: 0;
    height: 100vh;
  }
  .actions {
    justify-content: flex-end;
    margin-top: 18px;
  }
  .rejected {
    max-height: 240px;
    overflow: auto;
    gap: 4px;
  }
  .rejected code {
    font-family: var(--mono);
    overflow-wrap: anywhere;
  }
  .notices {
    position: fixed;
    right: 20px;
    bottom: 20px;
    width: min(420px, calc(100vw - 40px));
    display: grid;
    gap: 8px;
  }
  .notices > div {
    display: grid;
    gap: 8px;
  }
  .notice {
    display: flex;
    align-items: start;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 14px;
    border: 1px solid var(--good);
    border-radius: 8px;
    background: var(--good-soft);
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  .notice.bad {
    border-color: var(--bad);
    background: var(--bad-soft);
  }
  .notice button {
    min-height: 0;
    padding: 0 4px;
    text-decoration: underline;
  }
</style>
