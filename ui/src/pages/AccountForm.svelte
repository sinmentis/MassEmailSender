<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { untrack } from "svelte";
  import { api } from "../lib/api";
  import { describeError, language, t } from "../lib/i18n.svelte";
  import { needsOauth, type Provider, providerOf, providers } from "../lib/logic";
  import Modal from "../lib/Modal.svelte";
  import { attempt, refreshAccounts } from "../lib/store.svelte";
  import type { Account, AccountInput, Security } from "../lib/types";

  let { account, onclose }: { account: Account | null; onclose: () => void } = $props();
  const existing = untrack(() => account);

  let form = $state({
    label: existing?.label ?? "",
    host: existing?.host ?? "",
    port: existing?.port ?? 465,
    security: existing?.security ?? ("tls" as Security),
    username: existing?.username ?? "",
    fromName: existing?.fromName ?? "",
    fromAddress: existing?.fromAddress ?? "",
    replyTo: existing?.replyTo ?? "",
    dailyLimit: existing?.dailyLimit ?? 500,
  });
  let password = $state("");
  let problem = $state("");
  let saving = $state(false);
  // Until someone changes the user name, it follows the address, as it does with most services.
  let ownUsername = $state(existing !== null);
  const provider = $derived(providerOf(form.fromAddress));
  let advanced = $state(existing !== null && !providerOf(existing.fromAddress));

  function use(p: Provider) {
    form.host = p.host;
    form.port = p.port;
    form.security = p.security;
    form.dailyLimit = p.limit;
  }

  function addressChanged() {
    if (existing) return;
    if (!ownUsername) form.username = form.fromAddress.trim();
    if (provider) use(provider);
    else if (/@.+\../.test(form.fromAddress)) advanced = true;
  }

  function choose(id: string) {
    const p = providers.find((p) => p.id === id);
    if (p) use(p);
    else advanced = true;
  }

  const service = $derived(providers.find((p) => p.host === form.host));
  const passwordLabel = $derived(
    service?.password === "app" ? t("account.passwordApp") : service?.password === "code" ? t("account.passwordCode") : t("account.password"),
  );

  async function save(e: SubmitEvent) {
    e.preventDefault();
    saving = true;
    problem = "";
    // Google shows app passwords in groups of four; the spaces are not part of them.
    const typed = service?.password === "app" ? password.replace(/\s/g, "") : password;
    const input: AccountInput = {
      ...form,
      port: Number(form.port) || 0,
      dailyLimit: Number(form.dailyLimit) || 0,
      id: existing?.id ?? null,
      password: typed || null,
    };
    try {
      await api.saveAccount(input);
      await attempt(refreshAccounts);
      onclose();
    } catch (e) {
      problem = describeError(e);
    } finally {
      saving = false;
    }
  }
</script>

<Modal title={existing ? t("account.editTitle") : t("account.new")} {onclose}>
  <form class="stack" onsubmit={save} novalidate>
    <div class="field">
      <label for="address">{t("account.fromAddress")}</label>
      <!-- svelte-ignore a11y_autofocus -- the dialog was opened to fill this in -->
      <input id="address" type="email" autocomplete="off" spellcheck="false" autofocus bind:value={form.fromAddress} oninput={addressChanged} />
      {#if needsOauth(form.fromAddress)}<p class="problem">{t("account.outlook")}</p>{/if}
    </div>
    <div class="field">
      <label for="provider">{t("account.provider")}</label>
      <select id="provider" value={service?.id ?? ""} onchange={(e) => choose(e.currentTarget.value)}>
        {#each providers as p (p.id)}<option value={p.id}>{p.name[language()]}</option>{/each}
        <option value="">{t("account.other")}</option>
      </select>
    </div>
    <div class="field">
      <label for="password">{passwordLabel}</label>
      <input
        id="password" type="password" autocomplete="off" aria-describedby="password-hint" bind:value={password}
        placeholder={existing && existing.passwordState !== "missing" ? t("account.passwordKeep") : ""}
      />
      <p class="hint" id="password-hint">
        {#if service?.id === "gmail"}
          <button type="button" class="link" onclick={() => attempt(() => openUrl("https://myaccount.google.com/apppasswords"))}>
            {t("account.gmailHelp")}
          </button>
        {:else if service?.password === "code"}
          {t("account.codeHelp")}
        {/if}
      </p>
    </div>
    <div class="field">
      <label for="from-name">{t("account.fromName")} <span class="hint">({t("account.optional")})</span></label>
      <input id="from-name" autocomplete="off" bind:value={form.fromName} />
    </div>
    <div class="field">
      <label for="limit">{t("account.limit")}</label>
      <input id="limit" type="number" min="1" bind:value={form.dailyLimit} aria-describedby="limit-hint" />
      <p class="hint" id="limit-hint">{t("account.limitHint")}</p>
    </div>

    <details bind:open={advanced}>
      <summary>{t("account.advanced")}</summary>
      <div class="grid">
        <div class="field">
          <label for="host">{t("account.host")}</label>
          <input id="host" spellcheck="false" autocomplete="off" placeholder="smtp.example.com" bind:value={form.host} />
        </div>
        <div class="field">
          <label for="port">{t("account.port")}</label>
          <input id="port" type="number" min="1" max="65535" bind:value={form.port} />
        </div>
        <div class="field wide">
          <label for="security">{t("account.security")}</label>
          <select id="security" bind:value={form.security}>
            <option value="tls">{t("account.security.tls")}</option>
            <option value="starttls">{t("account.security.starttls")}</option>
            <option value="none">{t("account.security.none")}</option>
          </select>
        </div>
        <div class="field wide">
          <label for="username">{t("account.username")}</label>
          <input
            id="username" spellcheck="false" autocomplete="off" placeholder={t("account.usernameHint")}
            bind:value={form.username} oninput={() => (ownUsername = true)}
          />
        </div>
        <div class="field wide">
          <label for="reply-to">{t("account.replyTo")} <span class="hint">({t("account.optional")})</span></label>
          <input id="reply-to" spellcheck="false" autocomplete="off" bind:value={form.replyTo} />
        </div>
        <div class="field wide">
          <label for="label">{t("account.label")} <span class="hint">({t("account.optional")})</span></label>
          <input id="label" autocomplete="off" bind:value={form.label} />
        </div>
      </div>
    </details>

    <p class="problem" role="alert">{problem}</p>
    <div class="row actions">
      <button type="button" onclick={onclose}>{t("common.cancel")}</button>
      <button class="primary" disabled={saving}>{t("common.save")}</button>
    </div>
  </form>
</Modal>

<style>
  .stack {
    gap: 14px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 110px;
    gap: 12px;
    padding-top: 12px;
  }
  .wide {
    grid-column: 1 / -1;
  }
  summary {
    cursor: pointer;
    font-weight: 600;
  }
  .problem {
    color: var(--bad);
  }
  .problem:empty,
  .hint:empty {
    display: none;
  }
  .actions {
    justify-content: flex-end;
  }
</style>
