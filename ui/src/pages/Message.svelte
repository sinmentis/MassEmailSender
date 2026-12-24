<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount, tick } from "svelte";
  import { api } from "../lib/api";
  import { size, t } from "../lib/i18n.svelte";
  import { insertAt, placeholder } from "../lib/logic";
  import { ask, attempt } from "../lib/store.svelte";
  import type { Campaign, Preview } from "../lib/types";

  let { campaign = $bindable(), locked, changed, flush, reload }: {
    campaign: Campaign; locked: boolean; changed: () => void; flush: () => Promise<boolean>; reload: () => Promise<void>;
  } = $props();

  let mode = $state<"text" | "html">(campaign.html ? "html" : "text");
  let fields = $state<string[]>([]);
  let preview = $state<Preview | null>(null);
  let index = $state(0);
  let people = $state(0);
  let subject: HTMLInputElement;
  let body: HTMLTextAreaElement;
  /** Where a placeholder goes: the field that was used last. */
  let target = $state<"subject" | "body">("body");

  onMount(() => {
    void attempt(async () => {
      fields = await api.recipientFields(campaign.id);
      people = (await api.recipients(campaign.id, null, "", 0, 1)).total;
      await refresh();
    });
  });

  let latest = 0;
  async function refresh() {
    const request = ++latest;
    if (!(await flush())) return;
    const result = await attempt(() => api.preview(campaign.id, index));
    if (result && request === latest) preview = result;
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  function edited() {
    changed();
    clearTimeout(timer);
    timer = setTimeout(() => void refresh(), 400);
  }

  function step(by: number) {
    index += by;
    void refresh();
  }

  async function insert(field: string) {
    const element = target === "subject" ? subject : body;
    const key = target === "subject" ? "subject" : mode;
    const [text, cursor] = insertAt(campaign[key], element.selectionStart ?? 0, element.selectionEnd ?? 0, placeholder(field));
    campaign[key] = text;
    edited();
    await tick();
    element.focus();
    element.setSelectionRange(cursor, cursor);
  }

  async function openFile() {
    const path = await open({ filters: [{ name: "EML", extensions: ["eml"] }] });
    if (!path) return;
    if (campaign.subject || campaign.text || campaign.html || campaign.attachments.length) {
      const yes = await ask({ title: t("message.openTitle"), body: t("message.openBody"), confirm: t("message.replace") });
      if (!yes) return;
    }
    await flush();
    await attempt(async () => {
      await api.openMessage(campaign.id, path);
      await reload();
      mode = campaign.html ? "html" : "text";
      await refresh();
    });
  }

  async function attach() {
    const paths = await open({ multiple: true });
    if (!paths) return;
    await attempt(async () => {
      await flush();
      await api.addAttachments(campaign.id, paths);
      await reload();
    });
  }

  async function detach(attachmentId: number) {
    await attempt(async () => {
      await flush();
      await api.removeAttachment(campaign.id, attachmentId);
      await reload();
      await refresh();
    });
  }
</script>

<div class="columns">
  <div class="stack">
    <div class="field">
      <div class="row">
        <label class="label" for="subject">{t("message.subject")}</label>
        <span class="spacer"></span>
        <button onclick={openFile} disabled={locked}>{t("message.open")}</button>
      </div>
      <input id="subject" bind:this={subject} bind:value={campaign.subject} oninput={edited} onfocus={() => (target = "subject")} disabled={locked} />
    </div>

    <div class="field">
      <div class="row">
        <label class="label" for="body">{t("message.body")}</label>
        <div class="modes" role="group" aria-label={t("message.body")}>
          <button aria-pressed={mode === "text"} onclick={() => (mode = "text")}>{t("message.text")}</button>
          <button aria-pressed={mode === "html"} onclick={() => (mode = "html")}>{t("message.html")}</button>
        </div>
      </div>
      <textarea
        id="body" rows="14" class={{ code: mode === "html" }} spellcheck={mode === "text"} disabled={locked}
        bind:this={body} bind:value={campaign[mode]} oninput={edited} onfocus={() => (target = "body")}
      ></textarea>
      {#if campaign.html}<p class="hint">{t("message.both")}</p>{/if}
    </div>

    <div>
      <div class="row">
        <span class="label">{t("message.insert")}</span>
        {#each ["name", "email", ...fields] as field (field)}
          <button class="chip" onclick={() => insert(field)} disabled={locked}>
            {field === "name" || field === "email" ? t(`message.field.${field}`) : field}
          </button>
        {/each}
      </div>
      <p class="hint">{t("message.insertHint")}</p>
    </div>

    <div>
      <div class="row">
        <span class="label">{t("message.attachments")}</span>
        <button class="chip" onclick={attach} disabled={locked}>{t("message.attach")}</button>
      </div>
      <ul>
        {#each campaign.attachments as a (a.id)}
          <li>
            <span class="file">{a.filename}</span>
            <span class="hint">{size(a.size)}{a.inline ? ` · ${t("message.inline")}` : ""}</span>
            <button class="quiet" aria-label="{t('common.remove')} {a.filename}" onclick={() => detach(a.id)} disabled={locked}>{t("common.remove")}</button>
          </li>
        {/each}
      </ul>
    </div>
  </div>

  <section class="preview" aria-label={t("message.preview")}>
    <div class="row">
      <p class="hint to">{preview?.to ? t("message.previewFor", { email: preview.to }) : t("message.previewSample")}</p>
      {#if people > 1}
        <button class="quiet" aria-label={t("message.previous")} onclick={() => step(-1)} disabled={index === 0}>←</button>
        <button class="quiet" aria-label={t("message.next")} onclick={() => step(1)} disabled={index + 1 >= people}>→</button>
      {/if}
    </div>
    <div class="paper">
      <p class="subject">{preview?.subject || t("message.noSubject")}</p>
      {#if preview?.html.trim()}
        <!-- No scripts, no access to this program: the file may come from anyone. -->
        <iframe title={t("message.preview")} sandbox="" srcdoc={preview.html}></iframe>
      {:else if preview?.text.trim()}
        <div class="plain">{preview.text}</div>
      {:else}
        <p class="nothing">{t("message.previewEmpty")}</p>
      {/if}
    </div>
  </section>
</div>

<style>
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 28px;
    min-height: 100%;
  }
  @media (max-width: 920px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .modes {
    display: flex;
  }
  .modes button {
    min-height: 28px;
    padding: 1px 10px;
  }
  .modes button:first-child {
    border-radius: var(--radius) 0 0 var(--radius);
  }
  .modes button:last-child {
    margin-inline-start: -1px;
    border-radius: 0 var(--radius) var(--radius) 0;
  }
  .modes [aria-pressed="true"] {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-ink);
  }
  .code {
    font-family: var(--mono);
    font-size: 13px;
  }
  .chip {
    min-height: 28px;
    padding: 1px 10px;
  }
  ul {
    margin: 6px 0 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .file {
    overflow-wrap: anywhere;
  }
  .preview {
    display: grid;
    grid-template-rows: auto minmax(320px, 1fr);
    gap: 8px;
  }
  .to {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .preview .row {
    min-height: 34px;
  }
  /* Mail is read on white in nearly every program, so it is shown on white here too. */
  .paper {
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    border: 1px solid var(--line);
    border-radius: 8px;
    background: #fff;
    color: #1c1d17;
    color-scheme: light;
    overflow: hidden;
  }
  .subject {
    padding: 12px 16px;
    border-bottom: 1px solid #d9dbd1;
    font-size: 16px;
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  iframe {
    width: 100%;
    height: 100%;
    border: 0;
  }
  .plain {
    padding: 14px 16px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .nothing {
    padding: 14px 16px;
    color: #5e6053;
  }
</style>
