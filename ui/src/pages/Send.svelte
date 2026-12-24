<script lang="ts">
  import { api } from "../lib/api";
  import { t, tCode, time } from "../lib/i18n.svelte";
  import { leastMinutes, processed, remaining, total } from "../lib/logic";
  import { ask, attempt, clearNotices, notify, refreshAccounts, refreshCampaigns, store } from "../lib/store.svelte";
  import type { Account, Campaign, CampaignSummary, Issue, LogEntry, Status } from "../lib/types";

  let { campaign = $bindable(), summary, locked, changed, flush, show }: {
    campaign: Campaign; summary: CampaignSummary; locked: boolean; changed: () => void; flush: () => Promise<boolean>;
    show: (status: Status) => void;
  } = $props();

  /** `null` until the first check is back. */
  let issues = $state<Issue[] | null>(null);
  let log = $state<LogEntry[]>([]);
  let retryAt = $state<number | null>(null);
  let pausing = $state(false);
  let testTo = $state("");
  let testing = $state(false);

  const counts = $derived(summary.counts);
  const all = $derived(total(counts));
  const done = $derived(processed(counts));
  const started = $derived(summary.state !== "draft");
  const blocked = $derived(!issues || issues.some((i) => i.blocking));
  /** The order of use, then the accounts that are not used. */
  const accounts = $derived([
    ...campaign.accountIds.flatMap((id) => store.accounts.find((a) => a.id === id) ?? []),
    ...store.accounts.filter((a) => !campaign.accountIds.includes(a.id)),
  ]);
  const position = (a: Account) => campaign.accountIds.indexOf(a.id);
  const shown: Status[] = ["sent", "failed", "unknown", "skipped", "pending"];

  async function refresh() {
    await attempt(async () => {
      // Nothing can be changed while sending, so there is nothing to check either.
      [issues, log] = await Promise.all([locked ? [] : api.preflight(summary.id), api.log(summary.id)]);
      const next = (await api.recipients(summary.id, "pending", "", 0, 1)).rows[0];
      retryAt = next && next.nextAttemptAt > Date.now() ? next.nextAttemptAt : null;
    });
  }

  $effect(() => {
    void [JSON.stringify(summary), JSON.stringify(store.accounts)];
    void refresh();
  });
  $effect(() => {
    if (!locked) pausing = false;
  });

  async function saveNow() {
    changed();
    if (await flush()) await refresh();
  }

  async function toggle(id: number, on: boolean) {
    campaign.accountIds = on ? [...campaign.accountIds, id] : campaign.accountIds.filter((a) => a !== id);
    await saveNow();
  }

  async function moveUp(id: number) {
    const ids = [...campaign.accountIds];
    const at = ids.indexOf(id);
    [ids[at - 1], ids[at]] = [ids[at]!, ids[at - 1]!];
    campaign.accountIds = ids;
    await saveNow();
  }

  function duration(people: number): string {
    const minutes = leastMinutes(people, campaign.delayMs);
    if (minutes <= 1) return t("send.underMinute");
    return minutes < 90 ? t("send.minutes", { n: minutes }) : t("send.hours", { n: Math.round(minutes / 6) / 10 });
  }

  async function start() {
    if (!(await flush())) return;
    const n = counts.pending;
    const yes = await ask({
      title: t("send.confirmTitle", { n }), body: t("send.confirmBody", { time: duration(n) }), confirm: t("send.confirmNow"),
    });
    if (!yes) return;
    clearNotices();
    await attempt(() => api.start(summary.id));
    await attempt(refreshCampaigns);
  }

  async function pause() {
    pausing = true;
    await attempt(() => api.pause(summary.id));
  }

  async function retry(status: "failed" | "unknown") {
    if (status === "unknown") {
      const yes = await ask({
        title: t("send.unknownTitle"), body: t("send.unknownBody"), confirm: t("send.unknownConfirm"), danger: true,
      });
      if (!yes) return;
    }
    await attempt(() => api.requeue(summary.id, status));
    await attempt(refreshCampaigns);
  }

  async function test(e: SubmitEvent) {
    e.preventDefault();
    const account = campaign.accountIds[0];
    if (account === undefined || !(await flush())) return;
    clearNotices();
    testing = true;
    await attempt(async () => {
      await api.sendTest(summary.id, account, testTo);
      notify(t("send.tested", { email: testTo.trim() }));
      await refreshAccounts();
    });
    testing = false;
  }
</script>

<div class="stack">
  {#if started}
    <section class="panel stack" aria-label={t("send.progress")}>
      <div class="row">
        <h2 class="number">{t("send.progressText", { done, total: all })}</h2>
        <span class="spacer"></span>
        {#if locked}
          <button class="primary" onclick={pause} disabled={pausing}>{pausing ? t("send.pausing") : t("send.pause")}</button>
        {:else if counts.pending}
          <button class="primary" onclick={start} disabled={blocked}>{t("send.resume", { n: counts.pending })}</button>
        {/if}
      </div>
      <div class="bar" role="progressbar" aria-valuemin="0" aria-valuemax={all} aria-valuenow={done} aria-label={t("send.progress")}>
        {#each ["sent", "failed", "unknown", "skipped"] as const as s (s)}
          <span class={s} style:width="{all ? (counts[s] / all) * 100 : 0}%"></span>
        {/each}
      </div>
      <div class="counts">
        {#each shown.filter((s) => counts[s] > 0 || s === "sent") as s (s)}
          <button class="count" title={t("send.showList", { status: t(`status.${s}`) })} onclick={() => show(s)}>
            <span class={["key", s]}></span>{t(`status.${s}`)} <strong class="number">{counts[s].toLocaleString()}</strong>
          </button>
        {/each}
      </div>
      {#if summary.state === "paused" && summary.pauseReason}
        <p class="reason">{tCode("pause", summary.pauseReason, { time: summary.resumeAt ? time(summary.resumeAt) : "" })}</p>
      {:else if locked && retryAt}
        <p class="reason">{t("send.waiting", { time: time(retryAt) })}</p>
      {/if}
      {#if !locked && (counts.failed || counts.unknown)}
        <div class="row">
          {#if counts.failed}<button onclick={() => retry("failed")}>{t("send.retryFailed", { n: counts.failed })}</button>{/if}
          {#if counts.unknown}<button onclick={() => retry("unknown")}>{t("send.retryUnknown", { n: counts.unknown })}</button>{/if}
        </div>
      {/if}
    </section>
  {/if}

  {#if !locked && (counts.pending > 0 || !started)}
    <section class="stack">
      <div>
        <h2>{t("send.accounts")}</h2>
        {#if accounts.length > 1}<p class="hint">{t("send.accountsHint")}</p>{/if}
      </div>
      {#if accounts.length}
        <ul class="panel accounts">
          {#each accounts as a (a.id)}
            <li>
              <label class="row">
                <input type="checkbox" checked={position(a) >= 0} onchange={(e) => toggle(a.id, e.currentTarget.checked)} />
                <span class="account">{a.label}</span>
              </label>
              <span class="hint number">{t("send.remaining", { n: remaining(a) })}</span>
              {#if position(a) > 0}
                <button class="quiet" aria-label={t("send.moveUp", { account: a.label })} onclick={() => moveUp(a.id)}>↑</button>
              {/if}
            </li>
          {/each}
        </ul>
      {:else}
        <p class="row">
          {t("send.noAccounts")}
          <button onclick={() => (store.view = { page: "accounts" })}>{t("send.addAccount")}</button>
        </p>
      {/if}
    </section>

    <section class="options">
      <div class="field">
        <label for="delay">{t("send.delay")}</label>
        <div class="row">
          <input
            id="delay" class="delay" type="number" min="0" max="3600" step="0.5" aria-describedby="delay-hint" value={campaign.delayMs / 1000}
            oninput={(e) => {
              const seconds = Math.min(3600, Math.max(0, e.currentTarget.valueAsNumber || 0));
              campaign.delayMs = Math.round(seconds * 1000);
              changed();
            }}
          />
          {t("send.seconds")}
        </div>
        <p class="hint" id="delay-hint">{t("send.delayHint")}</p>
      </div>
      <div>
        <label class="row label">
          <input type="checkbox" bind:checked={campaign.unsubscribe} onchange={saveNow} />
          {t("send.unsubscribe")}
        </label>
        <p class="hint">{t("send.unsubscribeHint")}</p>
      </div>
    </section>

    <section class="stack tight">
      <h2>{t("send.check")}</h2>
      {#if !issues}
        <p class="hint">{t("send.checking")}</p>
      {:else if issues.length}
        <ul class="issues">
          {#each issues as issue (issue.code + issue.detail)}
            <li class={{ blocking: issue.blocking }}>{tCode("issue", issue.code, { detail: issue.detail })}</li>
          {/each}
        </ul>
      {:else}
        <p class="ok">{t("send.checkOk")}</p>
      {/if}
    </section>

    <form class="stack tight" onsubmit={test}>
      <h2>{t("send.test")}</h2>
      <div class="row">
        <label class="visually-hidden" for="test-to">{t("send.testTo")}</label>
        <input id="test-to" class="test" type="email" placeholder={t("send.testTo")} autocomplete="off" bind:value={testTo} />
        <button disabled={testing || !testTo.trim() || !campaign.accountIds.length}>{testing ? t("send.testing") : t("send.testButton")}</button>
      </div>
    </form>

    {#if !started}
      <div>
        <button class="primary go" onclick={start} disabled={blocked}>{t("send.start", { n: counts.pending })}</button>
      </div>
    {/if}
  {/if}

  {#if log.length}
    <section class="stack tight">
      <h2>{t("send.log")}</h2>
      <ol class="log">
        {#each log as entry, i (log.length - i)}
          <li>
            <span class="hint number">{time(entry.at)}</span>
            <span class={entry.level}>{tCode("log", entry.code)}</span>
            {#if entry.detail}<span class="detail">{entry.detail}</span>{/if}
          </li>
        {/each}
      </ol>
    </section>
  {/if}
</div>

<style>
  .stack {
    gap: 22px;
    max-width: 780px;
  }
  .panel.stack,
  section.stack {
    gap: 12px;
  }
  .stack.tight {
    gap: 8px;
  }
  .bar {
    display: flex;
    height: 10px;
    overflow: hidden;
    border-radius: 5px;
    background: var(--line);
  }
  .sent {
    background: var(--good);
  }
  .failed {
    background: var(--bad);
  }
  .unknown {
    background: var(--doubt);
  }
  .skipped {
    background: var(--line-strong);
  }
  .counts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-inline-start: -8px;
  }
  .count {
    min-height: 30px;
    padding: 2px 8px;
    border: 0;
    background: none;
  }
  .key {
    width: 10px;
    height: 10px;
    border-radius: 3px;
  }
  .key.pending {
    background: var(--line);
  }
  .reason {
    padding: 8px 12px;
    border-radius: var(--radius);
    background: var(--doubt-soft);
  }
  .accounts {
    margin: 0;
    padding: 4px 16px;
    list-style: none;
  }
  .accounts li {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 40px;
  }
  .accounts li + li {
    border-top: 1px solid var(--line);
  }
  .accounts label {
    flex: 1;
    min-width: 0;
  }
  .account {
    overflow-wrap: anywhere;
  }
  .options {
    display: grid;
    grid-template-columns: minmax(180px, auto) minmax(0, 1fr);
    gap: 32px;
    align-items: start;
  }
  .options .label {
    flex-wrap: nowrap;
  }
  @media (max-width: 920px) {
    .options {
      grid-template-columns: minmax(0, 1fr);
      gap: 16px;
    }
  }
  .delay {
    width: 90px !important;
  }
  .test {
    width: 280px !important;
  }
  .issues {
    margin: 0;
    padding-inline-start: 20px;
    display: grid;
    gap: 4px;
  }
  .issues li::marker {
    color: var(--doubt);
  }
  .issues .blocking,
  .issues .blocking::marker,
  .error {
    color: var(--bad);
  }
  .ok {
    color: var(--good);
  }
  .warning {
    color: var(--doubt);
  }
  .go {
    min-height: 42px;
    padding: 0 22px;
    font-size: 15px;
  }
  .log {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: 4px;
  }
  .log li {
    display: flex;
    flex-wrap: wrap;
    gap: 2px 10px;
  }
  .detail {
    color: var(--muted);
    overflow-wrap: anywhere;
    min-width: 0;
  }
</style>
