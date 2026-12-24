<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import { api } from "../lib/api";
  import { language, setLanguage, t } from "../lib/i18n.svelte";
  import { attempt, notify } from "../lib/store.svelte";

  let key = $state("");
  let hasKey = $state(false);
  let version = $state("");

  onMount(() => {
    void attempt(async () => {
      hasKey = await api.hasHunterKey();
      version = await getVersion();
    });
  });

  async function save(e: SubmitEvent) {
    e.preventDefault();
    await attempt(async () => {
      const kept = await api.setHunterKey(key);
      notify(kept ? t("settings.keySaved") : t("settings.keySession"));
      key = "";
      hasKey = true;
    });
  }

  async function remove() {
    await attempt(async () => {
      await api.setHunterKey("");
      hasKey = false;
    });
  }
</script>

<div class="page stack">
  <h1>{t("settings.title")}</h1>
  <div class="field">
    <label for="language">{t("settings.language")}</label>
    <select id="language" value={language()} onchange={(e) => setLanguage(e.currentTarget.value === "zh" ? "zh" : "en")}>
      <option value="zh" lang="zh-CN">简体中文</option>
      <option value="en" lang="en">English</option>
    </select>
  </div>
  <form class="field" onsubmit={save}>
    <label for="hunter">{t("settings.hunter")}</label>
    <div class="row">
      <input id="hunter" type="password" autocomplete="off" aria-describedby="hunter-hint" bind:value={key} />
      <button disabled={!key.trim()}>{t("common.save")}</button>
      {#if hasKey}<button type="button" class="danger" onclick={remove}>{t("common.remove")}</button>{/if}
    </div>
    <p class="hint" id="hunter-hint">
      {#if hasKey}{t("settings.hunterSaved")}{/if}
      {t("settings.hunterHint")}
      <button type="button" class="link" onclick={() => attempt(() => openUrl("https://hunter.io/api-keys"))}>{t("settings.hunterGet")}</button>
    </p>
  </form>
  {#if version}<p class="hint">{t("settings.version", { version })}</p>{/if}
</div>

<style>
  .stack {
    max-width: 620px;
    gap: 24px;
  }
  select {
    width: 220px;
  }
  .row input {
    flex: 1;
    width: auto;
  }
</style>
