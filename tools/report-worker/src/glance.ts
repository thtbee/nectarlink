// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// What /stats makes of the totals: which counts are failures, how versions
// compare, and what changed since last week. Only sums, no database.

/** A version's features show only for days on which this many devices of it reported: fewer could point at someone. */
export const MIN_DEVICES = 50;

/**
 * Outcomes that aren't failures: it worked, how it connected, the user
 * stopped it, a pairing code nobody used, why a PC's app ended with it, or
 * a connection that was cut, which leaving the house does too.
 */
export const NOT_FAILED = [
  "ok", "lan", "usb", "relay", "bluetooth", "usbnet", "cancelled", "expired", "shutdown", "update", "power", "cut",
];

/** Why a phone couldn't reach a PC to pair, and what apps before 0.1.8 say for all of them. */
export const UNREACHED: Record<string, string> = {
  no_network: "The phone wasn't on Wi-Fi",
  other_network: "The two were on different networks",
  shut_out: "The PC's firewall kept the phone out",
  no_answer: "The PC didn't answer",
  unreachable: "Not said (older apps, or lost halfway)",
};

/** Devices that reported a version on a day. */
export interface Devices {
  day: string;
  platform: string;
  app: string;
  n: number;
}

/** A day's total for one "feature/code". */
export interface Count {
  day: string;
  platform: string;
  key: string;
  n: number;
}

/** What went wrong in one version on one day. */
export interface VersionDay {
  day: string;
  platform: string;
  app: string;
  crashes: number;
  unexplained: number;
  failures: number;
  cuts: number;
}

export interface VersionRates {
  platform: string;
  app: string;
  /** Reports over the days that count. */
  devices: number;
  days: number;
  crashes: number;
  unexplained: number;
  failures: number;
  cuts: number;
}

/** What happened on one maker's phones on one day. */
export interface MakerDay {
  day: string;
  maker: string;
  devices: number;
  kills: number;
  cuts: number;
  relayed: number;
  crashes: number;
}

export type MakerRates = Omit<MakerDay, "day"> & { days: number };

/**
 * How each maker's phones did, the most devices first. As with versions, only
 * days with MIN_DEVICES or more of them count.
 */
export function makerRates(days: MakerDay[]): MakerRates[] {
  const rates = new Map<string, MakerRates>();
  for (const d of days) {
    if (d.devices < MIN_DEVICES) continue;
    const sum = rates.get(d.maker) ?? { maker: d.maker, devices: 0, days: 0, kills: 0, cuts: 0, relayed: 0, crashes: 0 };
    sum.days += 1;
    sum.devices += d.devices;
    sum.kills += d.kills;
    sum.cuts += d.cuts;
    sum.relayed += d.relayed;
    sum.crashes += d.crashes;
    rates.set(d.maker, sum);
  }
  return [...rates.values()].sort((a, b) => b.devices / b.days - a.devices / a.days);
}

export function shiftDay(day: string, by: number): string {
  return new Date(Date.parse(`${day}T00:00:00Z`) + by * 86_400_000).toISOString().slice(0, 10);
}

export const isFailure = (code: string): boolean => !NOT_FAILED.includes(code);

/** Whether `key` is something that went wrong. An app that ended or crashed is counted as `ok`. */
export function wentWrong(key: string): boolean {
  const [feature, code] = split(key);
  return feature === "crash" || feature === "unclean_exit" ? code === "ok" : isFailure(code);
}

export function split(key: string): [string, string] {
  const at = key.indexOf("/");
  return [key.slice(0, at), key.slice(at + 1)];
}

export const per1000 = (n: number, devices: number): number => (devices > 0 ? (n * 1000) / devices : 0);

/**
 * How each version did over `from`..`to`, newest version first. Only days
 * with MIN_DEVICES or more of it count, and not the first such day: a report
 * carries the day before's counts, which an updated app made as the version
 * before. `devices` starts at `since`; a version already that common then
 * isn't new.
 */
export function versionRates(devices: Devices[], days: VersionDay[], since: string, from: string, to: string): VersionRates[] {
  const id = (r: { platform: string; app: string }) => `${r.platform}|${r.app}`;
  const enough = devices.filter((d) => d.n >= MIN_DEVICES);
  const first = new Map<string, string>();
  for (const d of enough) {
    const known = first.get(id(d));
    if (known === undefined || d.day < known) first.set(id(d), d.day);
  }
  const wrong = new Map(days.map((d) => [`${d.day}|${id(d)}`, d]));
  const rates = new Map<string, VersionRates>();
  for (const d of enough) {
    const began = first.get(id(d));
    if (d.day < from || d.day > to || (d.day === began && began !== since)) continue;
    const row = wrong.get(`${d.day}|${id(d)}`);
    // Totals from before versions were kept apart: nothing known, which isn't "no crashes".
    if (row === undefined) continue;
    const sum = rates.get(id(d)) ?? { platform: d.platform, app: d.app, devices: 0, days: 0, crashes: 0, unexplained: 0, failures: 0, cuts: 0 };
    sum.devices += d.n;
    sum.days += 1;
    sum.crashes += row.crashes;
    sum.unexplained += row.unexplained;
    sum.failures += row.failures;
    sum.cuts += row.cuts;
    rates.set(id(d), sum);
  }
  return [...rates.values()].sort((a, b) => a.platform.localeCompare(b.platform) || compareVersions(b.app, a.app));
}

const STABLE = /^\d+\.\d+\.\d+$/;

/** Orders versions as releases go: 0.1.9 before 0.1.10, a Nightly before its release. */
export function compareVersions(a: string, b: string): number {
  return a.localeCompare(b, "en", { numeric: true }) * (a.startsWith(`${b}-`) || b.startsWith(`${a}-`) ? -1 : 1);
}

/** Crashes per 1,000 devices of the newest release and the one before it, over every platform. */
export function crashesByRelease(rates: VersionRates[]): { app: string; rate: number }[] {
  const releases = new Map<string, { crashes: number; devices: number }>();
  for (const r of rates.filter((r) => STABLE.test(r.app))) {
    const sum = releases.get(r.app) ?? { crashes: 0, devices: 0 };
    sum.crashes += r.crashes;
    sum.devices += r.devices;
    releases.set(r.app, sum);
  }
  return [...releases]
    .sort(([a], [b]) => compareVersions(b, a))
    .slice(0, 2)
    .map(([app, sum]) => ({ app, rate: per1000(sum.crashes, sum.devices) }));
}

/** Failures of each feature in `counts` over `from`..`to`. */
function failuresByFeature(counts: Count[], from: string, to: string): Map<string, number> {
  const sums = new Map<string, number>();
  for (const c of counts) {
    if (c.day < from || c.day > to || c.key.startsWith("people/") || !wentWrong(c.key)) continue;
    const [feature] = split(c.key);
    sums.set(feature, (sums.get(feature) ?? 0) + c.n);
  }
  return sums;
}

/** Fewer extra failures than this in a week is chance. */
const WORSE_BY = 20;

/**
 * The feature that failed more per device in the week to `latest` than in the
 * one before, by the most; null when none did by a fifth or more.
 */
export function gotWorse(counts: Count[], devices: Devices[], latest: string): { feature: string; now: number; before: number } | null {
  const [from, wasFrom, wasTo] = [shiftDay(latest, -6), shiftDay(latest, -13), shiftDay(latest, -7)];
  const reports = (a: string, b: string) => devices.filter((d) => d.day >= a && d.day <= b).reduce((s, d) => s + d.n, 0);
  const [n, was] = [reports(from, latest), reports(wasFrom, wasTo)];
  if (n === 0 || was === 0) return null;
  const earlier = failuresByFeature(counts, wasFrom, wasTo);
  let worst: { feature: string; now: number; before: number } | null = null;
  for (const [feature, failures] of failuresByFeature(counts, from, latest)) {
    const [now, before] = [per1000(failures, n), per1000(earlier.get(feature) ?? 0, was)];
    const extra = ((now - before) * n) / 1000;
    if (extra < WORSE_BY || now < before * 1.2) continue;
    if (worst === null || now - before > worst.now - worst.before) worst = { feature, now, before };
  }
  return worst;
}

/** What failed, most first. Every way of not reaching a PC to pair is one line, whichever name the app sent. */
export function failed(counts: Count[], from: string): { platform: string; feature: string; code: string; n: number }[] {
  const sums = new Map<string, { platform: string; feature: string; code: string; n: number }>();
  for (const c of counts) {
    const [feature, sent] = split(c.key);
    if (c.day < from || feature === "people" || !isFailure(sent)) continue;
    const code = feature === "pairing" && sent in UNREACHED ? "unreachable" : sent;
    const id = `${c.platform}|${feature}|${code}`;
    const row = sums.get(id) ?? { platform: c.platform, feature, code, n: 0 };
    row.n += c.n;
    sums.set(id, row);
  }
  return [...sums.values()].sort((a, b) => b.n - a.n).slice(0, 30);
}

/** An arrow and how much `now` differs from `before`; empty without a `before`. */
export function trend(now: number, before: number | undefined): string {
  if (before === undefined || before === 0) return "";
  const change = Math.round(((now - before) / before) * 100);
  return change === 0 ? "same as a week before" : `${change > 0 ? "▲" : "▼"} ${Math.abs(change)}% in a week`;
}
