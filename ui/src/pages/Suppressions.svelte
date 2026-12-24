<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { day, t } from "../lib/i18n.svelte";
  import { ask, attempt, notify, store } from "../lib/store.svelte";
  import type { ImportReport, Page } from "../lib/types";

  let search = $state("");
  let text = $state("");
  let page = $state<Page<{ email: string; at: number }> | null>(null);
  let latest = 0;

  async function load() {
    const request = ++latest;
    const result = await attempt(() => api.suppressions(search));
    if (result && request === latest) page = result;
  }
  $effect(() => {
    void search;
    void load();
  });

  function report(r: ImportReport | undefined) {
    if (!r) return;
    if (r.rejected.length) store.report = r;
    else notify([t("import.added", { n: r.added }), r.duplicates ? t("import.duplicates", { n: r.duplicates }) : ""].filter(Boolean).join(" · "));
    void load();
  }

  async function add(e: SubmitEvent) {
    e.preventDefault();
    const r = await attempt(() => api.suppress(text));
    if (r) text = "";
    report(r);
  }

  async function importFile() {
    const path = await open({ filters: [{ name: "CSV, TXT, JSON", extensions: ["csv", "txt", "json"] }] });
    if (path) report(await attempt(() => api.importSuppressions(path)));
  }

  async function remove(email: string) {
    const yes = await ask({ title: t("suppressions.removeTitle", { email }), body: "", confirm: t("common.remove"), danger: true });
    if (yes) await attempt(() => api.unsuppress(email));
    void load();
  }
</script>

<div class="page stack">
  <header class="row">
    <h1>{t("suppressions.title")}</h1>
    <span class="spacer"></span>
    <button onclick={importFile}>{t("suppressions.import")}</button>
  </header>
  <p class="hint">{t("suppressions.intro")}</p>

  <form class="row" onsubmit={add}>
    <label class="visually-hidden" for="add">{t("suppressions.addLabel")}</label>
    <input id="add" class="grow" placeholder="name@example.com" autocomplete="off" spellcheck="false" bind:value={text} />
    <button disabled={!text.trim()}>{t("suppressions.add")}</button>
  </form>

  {#if page && (page.total > 0 || search)}
    <div class="row">
      <span class="hint number">{t("suppressions.count", { n: page.total })}</span>
      {#if page.total > page.rows.length}<span class="hint">{t("suppressions.shown")}</span>{/if}
      <span class="spacer"></span>
      <label class="visually-hidden" for="search">{t("common.search")}</label>
      <input id="search" class="search" type="search" placeholder={t("common.search")} bind:value={search} />
    </div>
    <ul class="panel">
      {#each page.rows as s (s.email)}
        <li>
          <span class="email">{s.email}</span>
          <span class="hint">{day(s.at)}</span>
          <button class="quiet" aria-label="{t('common.remove')} {s.email}" onclick={() => remove(s.email)}>{t("common.remove")}</button>
        </li>
      {/each}
    </ul>
  {:else if page}
    <p class="empty hint">{t("suppressions.empty")}</p>
  {/if}
</div>

<style>
  .grow {
    flex: 1;
    width: auto;
  }
  .search {
    width: 220px;
  }
  ul {
    margin: 0;
    padding: 4px 16px;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 5px 0;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  .email {
    flex: 1;
    overflow-wrap: anywhere;
  }
</style>
