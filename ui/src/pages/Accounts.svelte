<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { api } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import { ask, attempt, clearNotices, notify, refreshAccounts, store } from "../lib/store.svelte";
  import type { Account } from "../lib/types";
  import AccountForm from "./AccountForm.svelte";

  let editing = $state<Account | "new" | null>(null);
  let checking = $state<number | null>(null);

  async function importOld() {
    const path = await open({ filters: [{ name: "JSON", extensions: ["json"] }] });
    if (!path) return;
    await attempt(async () => {
      const n = await api.importAccounts(path);
      notify(n ? t("accounts.imported", { n }) : t("accounts.importedNone"));
    });
    await attempt(refreshAccounts);
  }

  async function check(a: Account) {
    clearNotices();
    checking = a.id;
    await attempt(async () => {
      await api.checkAccount(a.id);
      notify(t("accounts.checked", { account: a.label }));
    });
    checking = null;
  }

  async function remove(a: Account) {
    const yes = await ask({
      title: t("accounts.deleteTitle", { name: a.label }), body: t("accounts.deleteBody"), confirm: t("common.delete"), danger: true,
    });
    if (yes) await attempt(() => api.deleteAccount(a.id));
    await attempt(refreshAccounts);
  }
</script>

<div class="page stack">
  <header class="row">
    <h1>{t("accounts.title")}</h1>
    <span class="spacer"></span>
    <button onclick={importOld}>{t("accounts.import")}</button>
    <button class="primary" onclick={() => (editing = "new")}>{t("accounts.add")}</button>
  </header>

  {#if store.accounts.length === 0}
    <div class="empty">
      <h2>{t("accounts.emptyTitle")}</h2>
      <p class="hint">{t("accounts.emptyBody")}</p>
    </div>
  {:else}
    <ul class="panel">
      {#each store.accounts as a (a.id)}
        <li>
          <div class="who">
            <strong>{a.label}</strong>
            {#if a.label !== a.fromAddress}<span class="hint">{a.fromAddress}</span>{/if}
            <span class="hint number">{t("accounts.usage", { sent: a.sent24h, limit: a.dailyLimit })}</span>
            {#if a.username && a.passwordState !== "saved"}
              <span class={a.passwordState}>
                {a.passwordState === "missing" ? t("accounts.passwordMissing") : t("accounts.passwordSession")}
              </span>
            {/if}
          </div>
          <div class="row">
            <button onclick={() => check(a)} disabled={checking !== null}>
              {checking === a.id ? t("accounts.checking") : t("accounts.check")}
            </button>
            <button onclick={() => (editing = a)}>{t("accounts.edit")}</button>
            <button class="danger" onclick={() => remove(a)}>{t("common.delete")}</button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</div>

{#if editing}
  <AccountForm account={editing === "new" ? null : editing} onclose={() => (editing = null)} />
{/if}

<style>
  ul {
    margin: 0;
    padding: 0 16px;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 0;
  }
  li + li {
    border-top: 1px solid var(--line);
  }
  .who {
    display: grid;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .missing {
    color: var(--bad);
  }
  .session {
    color: var(--doubt);
  }
</style>
