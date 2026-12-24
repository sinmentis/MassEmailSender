<script lang="ts">
  import { t } from "./i18n.svelte";
  import type { CampaignState, Status } from "./types";

  let { status, state }: { status?: Status; state?: CampaignState } = $props();
  const text = $derived(status ? t(`status.${status}`) : t(`state.${state!}`));
</script>

<span class={["pill", status ?? state]}>{text}</span>

<style>
  .pill {
    display: inline-block;
    padding: 1px 8px;
    border-radius: 4px;
    background: var(--ground);
    color: var(--muted);
    font-size: 12.5px;
    white-space: nowrap;
  }
  .sent,
  .done {
    background: var(--good-soft);
    color: var(--good);
  }
  .failed {
    background: var(--bad-soft);
    color: var(--bad);
  }
  .unknown,
  .paused {
    background: var(--doubt-soft);
    color: var(--doubt);
  }
  .sending {
    background: var(--accent-soft);
    color: var(--accent);
  }
</style>
