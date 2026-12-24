<script lang="ts">
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { t, time } from "../lib/i18n.svelte";
  import { total } from "../lib/logic";
  import Modal from "../lib/Modal.svelte";
  import StatusPill from "../lib/StatusPill.svelte";
  import { ask, attempt, notify, refreshCampaigns, store } from "../lib/store.svelte";
  import type { CampaignSummary, ImportReport, Page, Recipient, Status } from "../lib/types";
  import Find from "./Find.svelte";

  let { id, summary, locked, filter = $bindable() }: {
    id: number; summary: CampaignSummary; locked: boolean; filter: Status | null;
  } = $props();

  const SIZE = 100;
  const statuses: Status[] = ["pending", "sending", "sent", "failed", "unknown", "skipped"];
  let search = $state("");
  let offset = $state(0);
  let page = $state<Page<Recipient> | null>(null);
  let selected = $state<number[]>([]);
  let pasting = $state(false);
  let finding = $state(false);
  let text = $state("");
  let latest = 0;

  const all = $derived(total(summary.counts));

  async function load() {
    const request = ++latest;
    const result = await attempt(() => api.recipients(id, filter, search, offset, SIZE));
    // Answers can overtake each other while someone types.
    if (!result || request !== latest) return;
    if (result.rows.length === 0 && result.total > 0) {
      offset = Math.floor((result.total - 1) / SIZE) * SIZE;
      return;
    }
    page = result;
    selected = selected.filter((s) => result.rows.some((r) => r.id === s));
  }

  // The counts change whenever anything about a recipient does.
  $effect(() => {
    void [filter, search, offset, JSON.stringify(summary.counts)];
    void load();
  });

  async function report(r: ImportReport | undefined) {
    if (!r) return;
    if (r.rejected.length) store.report = r;
    else notify([t("import.added", { n: r.added }), r.duplicates ? t("import.duplicates", { n: r.duplicates }) : ""].filter(Boolean).join(" · "));
    await attempt(refreshCampaigns);
  }

  async function importFiles() {
    const paths = await open({ multiple: true, filters: [{ name: "CSV, TXT, JSON", extensions: ["csv", "txt", "json"] }] });
    if (paths) await report(await attempt(() => api.importRecipients(id, paths)));
  }

  async function paste(e: SubmitEvent) {
    e.preventDefault();
    const r = await attempt(() => api.addRecipients(id, text));
    if (!r) return;
    text = "";
    pasting = false;
    await report(r);
  }

  async function exportList() {
    const path = await save({
      defaultPath: `${summary.name}.csv`,
      filters: [{ name: "CSV", extensions: ["csv"] }, { name: "JSON", extensions: ["json"] }],
    });
    if (!path) return;
    await attempt(async () => {
      await api.exportRecipients(id, path);
      notify(t("recipients.exported"));
    });
  }

  async function remove(ids: number[] | null) {
    if (ids === null) {
      const yes = await ask({
        title: t("recipients.removeAllTitle", { n: all }), body: t("recipients.removeAllBody"), confirm: t("recipients.removeAll"), danger: true,
      });
      if (!yes) return;
    }
    await attempt(() => api.removeRecipients(id, ids));
    selected = [];
    await attempt(refreshCampaigns);
  }

  const details = (r: Recipient) => Object.entries(r.fields).map(([k, v]) => `${k}: ${v}`).join(" · ");
  const allSelected = $derived(!!page?.rows.length && selected.length === page.rows.length);
</script>

<div class="stack">
  <div class="row">
    <button class={all === 0 ? "primary" : ""} onclick={importFiles} disabled={locked}>{t("recipients.import")}</button>
    <button onclick={() => (pasting = true)} disabled={locked}>{t("recipients.paste")}</button>
    <button onclick={() => (finding = true)} disabled={locked}>{t("recipients.find")}</button>
    <span class="spacer"></span>
    {#if all > 0}
      <button class="quiet" onclick={exportList}>{t("recipients.export")}</button>
      <button class="quiet" onclick={() => remove(null)} disabled={locked}>{t("recipients.removeAll")}</button>
    {/if}
  </div>

  {#if all === 0}
    <div class="empty">
      <h2>{t("recipients.emptyTitle")}</h2>
      <p class="hint">{t("recipients.emptyBody")}</p>
    </div>
  {:else}
    <div class="row">
      <label class="visually-hidden" for="search">{t("recipients.search")}</label>
      <input id="search" class="search" type="search" placeholder={t("recipients.search")} bind:value={search} oninput={() => (offset = 0)} />
      <label class="visually-hidden" for="filter">{t("recipients.filter")}</label>
      <select id="filter" value={filter ?? ""} onchange={(e) => { filter = (e.currentTarget.value || null) as Status | null; offset = 0; }}>
        <option value="">{t("common.all")} ({all.toLocaleString()})</option>
        {#each statuses.filter((s) => summary.counts[s] > 0 || s === filter) as s (s)}
          <option value={s}>{t(`status.${s}`)} ({summary.counts[s].toLocaleString()})</option>
        {/each}
      </select>
      {#if selected.length}
        <button class="danger" onclick={() => remove(selected)} disabled={locked}>{t("recipients.removeSelected", { n: selected.length })}</button>
      {/if}
    </div>

    {#if page && page.rows.length}
      <div class="table">
        <table>
          <thead>
            <tr>
              <th class="check">
                <input
                  type="checkbox" aria-label={t("recipients.selectPage")} checked={allSelected} disabled={locked}
                  indeterminate={selected.length > 0 && !allSelected}
                  onchange={(e) => (selected = e.currentTarget.checked ? page!.rows.map((r) => r.id) : [])}
                />
              </th>
              <th>{t("recipients.email")}</th>
              <th>{t("recipients.name")}</th>
              <th>{t("recipients.details")}</th>
              <th>{t("recipients.status")}</th>
            </tr>
          </thead>
          <tbody>
            {#each page.rows as r (r.id)}
              <tr>
                <td class="check">
                  <input type="checkbox" aria-label={t("recipients.select", { email: r.email })} value={r.id} bind:group={selected} disabled={locked} />
                </td>
                <td>{r.email}</td>
                <td>{r.name}</td>
                <td class="hint">{details(r)}</td>
                <td>
                  <StatusPill status={r.status} />
                  {#if r.finishedAt}<span class="hint">{time(r.finishedAt)}</span>{/if}
                  {#if r.status === "sent" && r.via}<span class="hint">{t("recipients.via", { account: r.via })}</span>{/if}
                  {#if r.status === "pending" && r.nextAttemptAt > Date.now()}
                    <span class="hint">{t("recipients.retryAt", { time: time(r.nextAttemptAt) })}</span>
                  {/if}
                  {#if r.error}<div class="error">{r.error === "interrupted" ? t("status.unknown") : r.error}</div>{/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
      <div class="row">
        <span class="hint number">{t("recipients.range", { from: offset + 1, to: offset + page.rows.length, total: page.total })}</span>
        <span class="spacer"></span>
        {#if page.total > SIZE}
          <button onclick={() => (offset = Math.max(0, offset - SIZE))} disabled={offset === 0}>{t("recipients.previous")}</button>
          <button onclick={() => (offset += SIZE)} disabled={offset + SIZE >= page.total}>{t("recipients.next")}</button>
        {/if}
      </div>
    {:else if page}
      <p class="empty hint">{t("recipients.none")}</p>
    {/if}
  {/if}
</div>

{#if pasting}
  <Modal title={t("paste.title")} onclose={() => (pasting = false)}>
    <form class="stack" onsubmit={paste}>
      <div class="field">
        <label for="paste">{t("paste.label")}</label>
        <!-- svelte-ignore a11y_autofocus -- the dialog was opened to fill this in -->
        <textarea id="paste" rows="10" spellcheck="false" autofocus placeholder={"ann@example.com\nBob Lee <bob@example.com>"} bind:value={text}></textarea>
      </div>
      <div class="row actions">
        <button type="button" onclick={() => (pasting = false)}>{t("common.cancel")}</button>
        <button class="primary" disabled={!text.trim()}>{t("paste.add")}</button>
      </div>
    </form>
  </Modal>
{/if}

{#if finding}
  <Find
    onclose={() => (finding = false)}
    add={async (people) => {
      const r = await attempt(() => api.addFound(id, people));
      if (r) finding = false;
      await report(r);
    }}
  />
{/if}

<style>
  .search {
    width: 260px;
  }
  select {
    width: auto;
  }
  .table {
    overflow-x: auto;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--surface);
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 7px 12px;
    text-align: start;
    vertical-align: top;
    overflow-wrap: anywhere;
  }
  th {
    border-bottom: 1px solid var(--line);
    color: var(--muted);
    font-weight: 500;
    white-space: nowrap;
  }
  tbody tr + tr td {
    border-top: 1px solid var(--line);
  }
  .check {
    width: 40px;
    padding-inline-end: 0;
  }
  .check input {
    vertical-align: -3px;
  }
  .error {
    color: var(--bad);
    font-size: 13px;
  }
  .actions {
    justify-content: flex-end;
  }
</style>
