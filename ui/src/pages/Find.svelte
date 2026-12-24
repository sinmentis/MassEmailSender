<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { describeError, t } from "../lib/i18n.svelte";
  import Modal from "../lib/Modal.svelte";
  import type { NewRecipient } from "../lib/types";

  let { onclose, add }: { onclose: () => void; add: (people: NewRecipient[]) => Promise<void> } = $props();

  let domain = $state("");
  let hasKey = $state(false);
  let busy = $state(false);
  let problem = $state("");
  let found = $state<NewRecipient[] | null>(null);
  let chosen = $state<string[]>([]);

  onMount(async () => {
    hasKey = await api.hasHunterKey().catch(() => false);
  });

  async function search(where: (domain: string) => Promise<NewRecipient[]>) {
    busy = true;
    problem = "";
    found = null;
    try {
      found = await where(domain);
      chosen = [];
    } catch (e) {
      problem = describeError(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title={t("find.title")} {onclose}>
  <div class="stack">
    <p class="law">{t("find.law")}</p>
    <div class="field">
      <label for="domain">{t("find.domain")}</label>
      <input id="domain" placeholder="example.com" spellcheck="false" autocomplete="off" bind:value={domain} disabled={busy} />
    </div>
    <div class="row">
      <button onclick={() => search(api.findHunter)} disabled={busy || !hasKey || !domain.trim()}>{t("find.hunter")}</button>
      <button onclick={() => search(api.findSite)} disabled={busy || !domain.trim()}>{t("find.site")}</button>
    </div>
    <p class="hint">
      {t("find.siteNote")}
      {#if !hasKey}{t("find.noKey")}{/if}
    </p>

    <div role="status">
      {#if busy}{t("find.searching")}{:else if found}{found.length ? t("find.results", { n: found.length }) : t("find.none")}{/if}
    </div>
    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    {#if found?.length}
      <ul>
        {#each found as p (p.email)}
          <li>
            <label class="row">
              <input type="checkbox" value={p.email} bind:group={chosen} />
              <span>{p.email}</span>
              <span class="hint">{[p.name, p.fields.position].filter(Boolean).join(" · ")}</span>
            </label>
          </li>
        {/each}
      </ul>
    {/if}
    <div class="row actions">
      <button onclick={onclose}>{t("common.close")}</button>
      {#if found?.length}
        <button class="primary" disabled={!chosen.length} onclick={() => add(found!.filter((p) => chosen.includes(p.email)))}>
          {t("find.add", { n: chosen.length })}
        </button>
      {/if}
    </div>
  </div>
</Modal>

<style>
  .stack {
    gap: 12px;
  }
  .law {
    padding: 8px 12px;
    border-radius: var(--radius);
    background: var(--doubt-soft);
  }
  ul {
    max-height: 240px;
    overflow: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: 4px;
    overflow-wrap: anywhere;
  }
  .problem {
    color: var(--bad);
  }
  .actions {
    justify-content: flex-end;
  }
</style>
