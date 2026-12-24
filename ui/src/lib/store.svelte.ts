import { api } from "./api";
import { describeError } from "./i18n.svelte";
import type { Account, CampaignSummary, ImportReport } from "./types";

export type View = { page: "home" | "accounts" | "suppressions" | "settings" } | { page: "campaign"; id: number };

interface Question {
  title: string;
  body: string;
  confirm: string;
  danger: boolean;
  answer: (yes: boolean) => void;
}

/** What several parts of the window share. The database is the truth; this is the last look at it. */
export const store = $state({
  view: { page: "home" } as View,
  campaigns: [] as CampaignSummary[],
  accounts: [] as Account[],
  loaded: false,
  notices: [] as { id: number; text: string; bad: boolean }[],
  question: null as Question | null,
  report: null as ImportReport | null,
});

let nextNotice = 1;

export function notify(text: string, bad = false) {
  const id = nextNotice++;
  store.notices.push({ id, text, bad });
  // Problems stay until they are closed, so that nobody misses one.
  if (!bad) setTimeout(() => dismiss(id), 5000);
}

export function dismiss(id: number) {
  store.notices = store.notices.filter((n) => n.id !== id);
}

/** Old complaints are misleading once the same thing is tried again. */
export function clearNotices() {
  store.notices = [];
}

/** Runs an action and shows what went wrong, if anything. Returns `undefined` then. */
export async function attempt<T>(action: () => Promise<T>): Promise<T | undefined> {
  try {
    return await action();
  } catch (e) {
    notify(describeError(e), true);
    return undefined;
  }
}

export function ask(question: Omit<Question, "answer" | "danger"> & { danger?: boolean }): Promise<boolean> {
  return new Promise((resolve) => {
    store.question = {
      danger: false,
      ...question,
      answer: (yes) => {
        store.question = null;
        resolve(yes);
      },
    };
  });
}

export async function refreshCampaigns() {
  store.campaigns = await api.campaigns();
}

export async function refreshAccounts() {
  store.accounts = await api.accounts();
}
