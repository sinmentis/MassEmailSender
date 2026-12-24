import type { Account, Counts } from "./types";

export const total = (c: Counts) => c.pending + c.sending + c.sent + c.failed + c.unknown + c.skipped;
export const processed = (c: Counts) => total(c) - c.pending - c.sending;

export const remaining = (a: Account) => Math.max(0, a.dailyLimit - a.sent24h);

/** The shortest time a run can take, going by the pauses alone. */
export function leastMinutes(people: number, delayMs: number): number {
  return Math.ceil((Math.max(0, people - 1) * delayMs) / 60_000);
}

export function placeholder(field: string): string {
  return `{{${field}}}`;
}

/** Puts `insert` where the cursor is and returns the text and the new cursor position. */
export function insertAt(text: string, start: number, end: number, insert: string): [string, number] {
  return [text.slice(0, start) + insert + text.slice(end), start + insert.length];
}

export interface Provider {
  id: string;
  name: { zh: string; en: string };
  domains: string[];
  host: string;
  port: number;
  security: "tls" | "starttls";
  limit: number;
  password: "app" | "code" | "normal";
}

/** The limits are cautious starting points, not promises of the services. */
export const providers: Provider[] = [
  { id: "gmail", name: { zh: "Gmail", en: "Gmail" }, domains: ["gmail.com", "googlemail.com"], host: "smtp.gmail.com", port: 465, security: "tls", limit: 500, password: "app" },
  { id: "qq", name: { zh: "QQ 邮箱", en: "QQ Mail" }, domains: ["qq.com", "foxmail.com"], host: "smtp.qq.com", port: 465, security: "tls", limit: 100, password: "code" },
  { id: "163", name: { zh: "网易 163", en: "NetEase 163" }, domains: ["163.com"], host: "smtp.163.com", port: 465, security: "tls", limit: 50, password: "code" },
  { id: "126", name: { zh: "网易 126", en: "NetEase 126" }, domains: ["126.com"], host: "smtp.126.com", port: 465, security: "tls", limit: 50, password: "code" },
  { id: "icloud", name: { zh: "iCloud", en: "iCloud" }, domains: ["icloud.com", "me.com", "mac.com"], host: "smtp.mail.me.com", port: 587, security: "starttls", limit: 500, password: "app" },
  { id: "yahoo", name: { zh: "Yahoo", en: "Yahoo" }, domains: ["yahoo.com"], host: "smtp.mail.yahoo.com", port: 465, security: "tls", limit: 300, password: "app" },
];

export function providerOf(address: string): Provider | undefined {
  const domain = address.split("@").pop()?.trim().toLowerCase() ?? "";
  return providers.find((p) => p.domains.includes(domain));
}

/** These want OAuth, which this program does not offer. */
export function needsOauth(address: string): boolean {
  return /@(outlook|hotmail|live|msn)\.(com|[a-z]{2}|com?\.[a-z]{2})$/i.test(address.trim());
}
