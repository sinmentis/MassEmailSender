<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { total } from "../lib/logic";
  import StatusPill from "../lib/StatusPill.svelte";
  import { ask, attempt, refreshCampaigns, store } from "../lib/store.svelte";
  import type { Campaign, Status } from "../lib/types";
  import Message from "./Message.svelte";
  import Recipients from "./Recipients.svelte";
  import Send from "./Send.svelte";

  const props: { id: number } = $props();
  // Read once, because the prop already belongs to the next page when this one is closed
  // and saves its last changes. App creates a new instance for each campaign.
  const id = untrack(() => props.id);

  const tabs = ["recipients", "message", "send"] as const;
  let tab = $state<(typeof tabs)[number]>("recipients");
  /** The copy being edited. Its counts and state are not used: those come from the store. */
  let campaign = $state<Campaign | null>(null);
  let filter = $state<Status | null>(null);
  let saveState = $state<"saved" | "saving" | "unsaved" | "">("");

  const summary = $derived(store.campaigns.find((c) => c.id === id));
  const locked = $derived(summary?.state === "sending");

  async function load() {
    campaign = (await attempt(() => api.campaign(id))) ?? null;
  }

  // ---- Saving: a moment after the last change, and at once when something depends on it ----

  let timer: ReturnType<typeof setTimeout> | undefined;
  let dirty = false;
  let lastSave: Promise<unknown> = Promise.resolve();

  function changed() {
    dirty = true;
    saveState = "saving";
    clearTimeout(timer);
    timer = setTimeout(() => void flush(), 500);
  }

  /** Resolves to whether everything typed so far is stored. */
  async function flush(): Promise<boolean> {
    clearTimeout(timer);
    if (dirty && campaign) {
      dirty = false;
      const { name, subject, text, html, delayMs, unsubscribe, accountIds } = $state.snapshot(campaign);
      const edit = { name, subject, text, html, delayMs, unsubscribe, accountIds };
      // One after the other, so that an older text never overtakes a newer one.
      lastSave = lastSave.then(async () => {
        const saved = await attempt(async () => {
          await api.saveCampaign(id, edit);
          await refreshCampaigns();
          return true;
        });
        if (!saved) dirty = true;
        saveState = !saved ? "unsaved" : dirty ? "saving" : "saved";
      });
    }
    await lastSave;
    return !dirty;
  }

  onMount(() => {
    void load().then(() => {
      if (summary && summary.state !== "draft") tab = "send";
    });
    const save = () => void flush();
    window.addEventListener("blur", save);
    return () => {
      window.removeEventListener("blur", save);
      save();
    };
  });

  async function open(next: (typeof tabs)[number]) {
    await flush();
    tab = next;
  }

  function onkeydown(e: KeyboardEvent) {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    const next = tabs[(tabs.indexOf(tab) + step + tabs.length) % tabs.length]!;
    void open(next);
    document.getElementById(`tab-${next}`)?.focus();
  }

  async function duplicate() {
    if (!campaign || !(await flush())) return;
    await attempt(async () => {
      const copy = await api.duplicateCampaign(id, t("campaign.copyName", { name: campaign!.name }));
      await refreshCampaigns();
      store.view = { page: "campaign", id: copy };
    });
  }

  async function remove() {
    const yes = await ask({
      title: t("campaign.deleteTitle", { name: campaign?.name ?? "" }), body: t("campaign.deleteBody"),
      confirm: t("common.delete"), danger: true,
    });
    if (!yes) return;
    clearTimeout(timer);
    dirty = false;
    await attempt(async () => {
      await api.deleteCampaign(id);
      await refreshCampaigns();
      const next = store.campaigns[0];
      store.view = next ? { page: "campaign", id: next.id } : { page: "home" };
    });
  }
</script>

{#if campaign && summary}
  <div class="campaign">
    <header>
      <div class="row">
        <label class="visually-hidden" for="name">{t("campaign.name")}</label>
        <input id="name" class="name" bind:value={campaign.name} oninput={changed} disabled={locked} placeholder={t("campaign.name")} />
        <StatusPill state={summary.state} />
        <span class={["hint", saveState]} role="status">{saveState ? t(`campaign.${saveState}`) : ""}</span>
        <div class="actions">
          <button class="quiet" onclick={duplicate}>{t("campaign.duplicate")}</button>
          <button class="quiet" onclick={remove} disabled={locked}>{t("campaign.delete")}</button>
        </div>
      </div>
      <div class="tabs" role="tablist" tabindex="-1" {onkeydown}>
        {#each tabs as name (name)}
          <button
            role="tab" id="tab-{name}" aria-selected={tab === name} aria-controls="panel" tabindex={tab === name ? 0 : -1}
            onclick={() => open(name)}
          >
            {t(`tab.${name}`)}
            {#if name === "recipients" && total(summary.counts)}<span class="count number">{total(summary.counts).toLocaleString()}</span>{/if}
          </button>
        {/each}
      </div>
    </header>
    <div class="body" id="panel" role="tabpanel" aria-labelledby="tab-{tab}">
      {#if locked && tab !== "send"}<p class="locked">{t("campaign.locked")}</p>{/if}
      {#if tab === "recipients"}
        <Recipients {id} {summary} {locked} bind:filter />
      {:else if tab === "message"}
        <Message bind:campaign {locked} {changed} {flush} reload={load} />
      {:else}
        <Send
          bind:campaign {summary} {locked} {changed} {flush}
          show={(status) => {
            filter = status;
            void open("recipients");
          }}
        />
      {/if}
    </div>
  </div>
{/if}

<style>
  .campaign {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    height: 100%;
  }
  header {
    padding: 16px 28px 0;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }
  .name:not(:focus) {
    border-color: transparent;
  }
  .name {
    width: 300px;
    margin-inline-start: -11px;
    background: none;
    font-size: 19px;
    font-weight: 650;
  }
  @supports (field-sizing: content) {
    .name {
      field-sizing: content;
      width: auto;
      min-width: 120px;
      max-width: 420px;
    }
  }
  .name:hover:not(:focus, :disabled) {
    border-color: var(--line);
  }
  .actions {
    display: flex;
    margin-inline-start: auto;
  }
  .unsaved {
    color: var(--bad);
  }
  .tabs {
    display: flex;
    gap: 22px;
    margin-top: 8px;
  }
  .tabs button {
    min-height: 40px;
    padding: 0 2px;
    border: 0;
    border-bottom: 3px solid transparent;
    border-radius: 0;
    background: none;
    color: var(--muted);
  }
  .tabs button:hover {
    background: none;
    color: var(--ink);
  }
  .tabs button[aria-selected="true"] {
    border-bottom-color: var(--accent);
    color: var(--ink);
    font-weight: 600;
  }
  .count {
    color: var(--muted);
    font-weight: 400;
  }
  .body {
    min-height: 0;
    overflow: auto;
    padding: 20px 28px;
  }
  .locked {
    margin-bottom: 14px;
    padding: 8px 12px;
    border-radius: var(--radius);
    background: var(--accent-soft);
  }
</style>
