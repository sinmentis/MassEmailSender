import { en, type Key, zh } from "./messages";
import type { CoreError } from "./types";

export type Language = "zh" | "en";
const STORED = "language";

const locale = $state({ language: initial() });

function initial(): Language {
  const stored = localStorage.getItem(STORED);
  if (stored === "zh" || stored === "en") return stored;
  return navigator.language.toLowerCase().startsWith("zh") ? "zh" : "en";
}

export const language = () => locale.language;
const tag = () => (locale.language === "zh" ? "zh-CN" : "en");

export function setLanguage(language: Language) {
  locale.language = language;
  localStorage.setItem(STORED, language);
}

export function t(key: Key, values: Record<string, string | number> = {}): string {
  const text = (locale.language === "zh" ? zh : en)[key];
  // Double braces are the placeholders of messages and are left as they are.
  return text.replace(/(?<!\{)\{(\w+)\}(?!\})/g, (whole, name: string) => {
    const value = values[name];
    return value === undefined ? whole : typeof value === "number" ? value.toLocaleString(tag()) : value;
  });
}

/** For keys that are put together from a code of the core, which may be newer than the texts. */
export function tCode(prefix: "issue" | "log" | "error" | "pause", code: string, values?: Record<string, string | number>) {
  const key = `${prefix}.${code}`;
  return key in zh ? t(key as Key, values) : code;
}

export function describeError(e: unknown): string {
  if (typeof e === "object" && e !== null && "code" in e && "detail" in e) {
    const { code, detail } = e as CoreError;
    if (`error.${code}.${detail}` in zh) return t(`error.${code}.${detail}` as Key);
    const text = `error.${code}` in zh ? tCode("error", code) : `${t("error.unexpected")} (${code})`;
    return detail ? `${text}${locale.language === "zh" ? "：" : ": "}${detail}` : text;
  }
  return `${t("error.unexpected")}: ${String(e)}`;
}

export function time(at: number): string {
  const date = new Date(at);
  const today = new Date().toDateString() === date.toDateString();
  return date.toLocaleString(tag(), {
    ...(today ? {} : { month: "short", day: "numeric" }),
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function day(at: number): string {
  return new Date(at).toLocaleDateString(tag(), { month: "short", day: "numeric" });
}

export function size(bytes: number): string {
  return bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}
