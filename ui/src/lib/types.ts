// Mirrors crates/core/src/model.rs.

export type Security = "tls" | "starttls" | "none";
export type CampaignState = "draft" | "sending" | "paused" | "done";
export type Status = "pending" | "sending" | "sent" | "failed" | "unknown" | "skipped";

export interface Account {
  id: number;
  label: string;
  host: string;
  port: number;
  security: Security;
  username: string;
  fromName: string;
  fromAddress: string;
  replyTo: string;
  dailyLimit: number;
  passwordState: "saved" | "session" | "missing";
  sent24h: number;
}

export interface AccountInput extends Omit<Account, "id" | "passwordState" | "sent24h"> {
  id: number | null;
  /** `null` keeps the stored password. */
  password: string | null;
}

export type Counts = Record<Status, number>;

export interface CampaignSummary {
  id: number;
  name: string;
  state: CampaignState;
  pauseReason: "" | "user" | "quota" | "accounts" | "rejected" | "interrupted" | "error";
  resumeAt: number | null;
  updatedAt: number;
  counts: Counts;
}

export interface CampaignEdit {
  name: string;
  subject: string;
  text: string;
  html: string;
  delayMs: number;
  unsubscribe: boolean;
  accountIds: number[];
}

export interface Attachment {
  id: number;
  filename: string;
  mime: string;
  size: number;
  inline: boolean;
}

export interface Campaign extends CampaignSummary, CampaignEdit {
  attachments: Attachment[];
}

export interface NewRecipient {
  email: string;
  name: string;
  fields: Record<string, string>;
}

export interface Recipient extends NewRecipient {
  id: number;
  status: Status;
  attempts: number;
  via: string;
  error: string;
  finishedAt: number | null;
  nextAttemptAt: number;
}

export interface Page<T> {
  total: number;
  rows: T[];
}

export interface ImportReport {
  added: number;
  duplicates: number;
  rejected: { line: number; value: string }[];
}

export interface Issue {
  code: string;
  blocking: boolean;
  detail: string;
}

export interface LogEntry {
  at: number;
  level: "info" | "warning" | "error";
  code: string;
  detail: string;
}

export interface Preview {
  to: string;
  subject: string;
  text: string;
  html: string;
}

export interface CoreError {
  code: string;
  detail: string;
}
