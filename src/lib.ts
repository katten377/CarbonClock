import { invoke } from "@tauri-apps/api/core";
import { writable } from "svelte/store";
export type Subject = {
  id: string;
  name: string;
  color: string;
  daily: number;
  weekly: number;
  archived: boolean;
};
export type Rule = {
  id: string;
  name: string;
  days: number[];
  date?: string;
  start: number;
  end: number;
  enabled: boolean;
};
export type Prefs = {
  theme: string;
  accent: string;
  lang: string;
  pomo: boolean;
  sync_breaks?: boolean;
  work: number;
  short: number;
  long: number;
  cycles: number;
  auto_resume: boolean;
  eyes: boolean;
  interval: number;
  seconds: number;
  show_end: boolean;
  muted: boolean;
  rules: Rule[];
  opacity: number;
  title: boolean;
  through: boolean;
  hotkey: string;
  selected: string;
};
export type Profile = { prefs: Prefs; subjects: Subject[] };
export type Session = {
  id: string;
  subject: string;
  start: number;
  end: number;
  recovered: boolean;
  segments: {
    date: string;
    ms: number;
    start: number;
    end: number;
    offset: number;
  }[];
};
export type View = {
  eyeNext: boolean;
  longNext: boolean;
  hidden: boolean;
  profile: Profile;
  current: Session | null;
  running: boolean;
  mini: boolean;
  through: boolean;
  rest: null | { eye: boolean; pomo: boolean };
  remaining: number;
  next: number | null;
  blocked: boolean;
  screenPaused?: boolean;
  retrying?: boolean;
  ver: number;
  history: number;
  failed: boolean;
  saved: number;
  notice: string;
  ru: boolean;
  dark: boolean;
  startup: boolean;
  qa: boolean;
};
export const clock = writable<View>();
export const history = writable<Session[]>([]);
export const error = writable("");
export const lang = writable((ru: string, en: string) => ru);
export const mini = globalThis.location?.search.includes("mini");
export async function cmd(op: string, data: unknown = null) {
  try {
    return await invoke("dispatch", { op, data });
  } catch (e) {
    error.set(String(e) === "stale" ? "changed" : String(e));
    return undefined;
  }
}
export function update(
  v: View,
  patch: Partial<Prefs>,
  subjects = v.profile.subjects,
) {
  return cmd("profile", {
    ver: v.ver,
    value: { subjects, prefs: { ...v.profile.prefs, ...patch } },
  });
}
export function countLabel(
  count: number,
  russian: boolean,
  ru: [string, string, string],
  en: [string, string],
) {
  const last = count % 10, tens = count % 100;
  const word = russian
    ? tens >= 11 && tens <= 14 ? ru[2] : last === 1 ? ru[0] : last >= 2 && last <= 4 ? ru[1] : ru[2]
    : count === 1 ? en[0] : en[1];
  return count + " " + word;
}
export const pad = (n: number) => String(n).padStart(2, "0");
export const duration = (ms: number) => {
  const s = Math.floor(ms / 1000);
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60]
    .map(pad)
    .join(":");
};
export const countdown = (ms: number) =>
  duration(Math.max(0, Math.ceil(ms / 1000) * 1000)).replace(/^00:/, "");
export const localDay = (d = new Date()) =>
  [String(d.getFullYear()).padStart(4, "0"), pad(d.getMonth() + 1), pad(d.getDate())].join("-");
export const sum = (s: Session | null) =>
  s?.segments.reduce((a, x) => a + x.ms, 0) ?? 0;
export const hhmm = (m: number) => pad(Math.floor(m / 60)) + ":" + pad(m % 60);
export function until(p: Prefs, d = new Date()) {
  const day = (d.getDay() + 6) % 7,
    now = d.getHours() * 60 + d.getMinutes();
  const blocks = p.rules
    .filter((r) => r.enabled)
    .flatMap((r) => {
      if (r.date) {
        // Compare calendar dates without DST-dependent day lengths.
        const a = (Date.parse(r.date) - Date.parse(localDay(d))) / 60000;
        return [[a + r.start, a + r.end + (r.end < r.start ? 1440 : 0)]];
      }
      return r.days.flatMap((k) =>
        [-1, 0, 1].map((w) => {
          const a = (k - day + 7 * w) * 1440;
          return [a + r.start, a + r.end + (r.end < r.start ? 1440 : 0)];
        }),
      );
    })
    .sort((a, b) => a[0] - b[0]);
  let end = now;
  for (const [a, b] of blocks) if (a <= end && b > end) end = b;
  return end > now && end - now < 10080 ? hhmm(end % 1440) : "";
}
export const themes = ["amber", "mist", "steel", "brick", "mint"];
