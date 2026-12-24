import { invoke } from "@tauri-apps/api/core";
import type {
  Account, AccountInput, Campaign, CampaignEdit, CampaignSummary, ImportReport, Issue, LogEntry, NewRecipient, Page,
  Preview, Recipient, Status,
} from "./types";

/** One function per command in app/src/commands.rs. All of them reject with a `CoreError`. */
export const api = {
  accounts: () => invoke<Account[]>("accounts"),
  saveAccount: (input: AccountInput) => invoke<number>("save_account", { input }),
  deleteAccount: (id: number) => invoke<void>("delete_account", { id }),
  checkAccount: (id: number) => invoke<void>("check_account", { id }),
  importAccounts: (path: string) => invoke<number>("import_accounts", { path }),

  campaigns: () => invoke<CampaignSummary[]>("campaigns"),
  campaign: (id: number) => invoke<Campaign>("campaign", { id }),
  createCampaign: (name: string) => invoke<number>("create_campaign", { name }),
  duplicateCampaign: (id: number, name: string) => invoke<number>("duplicate_campaign", { id, name }),
  saveCampaign: (id: number, edit: CampaignEdit) => invoke<void>("save_campaign", { id, edit }),
  deleteCampaign: (id: number) => invoke<void>("delete_campaign", { id }),

  openMessage: (id: number, path: string) => invoke<void>("open_message", { id, path }),
  addAttachments: (id: number, paths: string[]) => invoke<void>("add_attachments", { id, paths }),
  removeAttachment: (id: number, attachmentId: number) => invoke<void>("remove_attachment", { id, attachmentId }),
  preview: (id: number, index: number) => invoke<Preview>("preview", { id, index }),
  preflight: (id: number) => invoke<Issue[]>("preflight_check", { id }),
  sendTest: (id: number, accountId: number, to: string) => invoke<void>("send_test", { id, accountId, to }),

  recipients: (id: number, status: Status | null, search: string, offset: number, limit: number) =>
    invoke<Page<Recipient>>("recipients", { id, status, search, offset, limit }),
  recipientFields: (id: number) => invoke<string[]>("recipient_fields", { id }),
  addRecipients: (id: number, text: string) => invoke<ImportReport>("add_recipients", { id, text }),
  addFound: (id: number, people: NewRecipient[]) => invoke<ImportReport>("add_found", { id, people }),
  importRecipients: (id: number, paths: string[]) => invoke<ImportReport>("import_recipients", { id, paths }),
  removeRecipients: (id: number, ids: number[] | null) => invoke<void>("remove_recipients", { id, ids }),
  requeue: (id: number, status: Status) => invoke<number>("requeue", { id, status }),
  exportRecipients: (id: number, path: string) => invoke<void>("export_recipients", { id, path }),

  start: (id: number) => invoke<void>("start", { id }),
  pause: (id: number) => invoke<void>("pause", { id }),
  log: (id: number) => invoke<LogEntry[]>("log_entries", { id }),

  suppressions: (search: string) => invoke<Page<{ email: string; at: number }>>("suppressions", { search }),
  suppress: (text: string) => invoke<ImportReport>("suppress", { text }),
  importSuppressions: (path: string) => invoke<ImportReport>("import_suppressions", { path }),
  unsuppress: (email: string) => invoke<void>("unsuppress", { email }),

  hasHunterKey: () => invoke<boolean>("has_hunter_key"),
  setHunterKey: (key: string) => invoke<boolean>("set_hunter_key", { key }),
  findHunter: (domain: string) => invoke<NewRecipient[]>("find_hunter", { domain }),
  findSite: (domain: string) => invoke<NewRecipient[]>("find_site", { domain }),
};
