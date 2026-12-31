// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The daily count: once a day each install says which version and platform
// it is and how its features did. Each report is added to daily totals and
// thrown away; the totals are read on /stats.
//
// From 0.1.7 it also carries `id`: 128 random bits the install made only for
// this count. To count distinct installs, a keyed hash of it (HMAC-SHA256 with
// the COUNT_KEY secret, never the ID itself) is kept per day, platform and
// channel, in a table of its own, for 30 days. With COUNT_CONNECTED on, a phone's
// row also says whether it connected to a paired device, yes or no, to count the
// different phones that did in a week.

import { readBody } from "./body";
import {
  type Count,
  type Devices,
  MIN_DEVICES,
  type MakerDay,
  NOT_FAILED,
  UNREACHED,
  type VersionDay,
  crashesByRelease,
  failed,
  gotWorse,
  makerRates,
  per1000,
  shiftDay,
  split,
  trend,
  versionRates,
} from "./glance";
import type { Env } from "./index";
import { hex, sha256, verify } from "./pow";

/** Zero bits the daily report's proof needs: a few milliseconds. */
export const PING_BITS = 16;
const MAX_PING = 8 * 1024;
/** Daily reports from one address: households and offices share one, and so do many of a mobile network's customers. */
const PER_SENDER = 50;
/**
 * How many of those count under their own version and maker. Fewer than MIN_DEVICES, so a
 * row about either is always about more than one address. The rest are in the day's totals
 * as version "other".
 */
const PER_SENDER_NAMED = 20;
const OTHER = "other";
/** The most a device adds to one outcome a day; more counts as this. */
const MOST = 1_000;
/** The same for what happens at most once each time the app runs. */
const MOST_ENDINGS = 20;
const ENDINGS = ["crash", "unclean_exit", "background_kill", "foreground", "watchdog", "app_update"];
const KEEP_DAYS = 400;

const PLATFORMS = ["windows", "linux", "macos", "android", "ios"];
const CHANNELS = ["stable", "nightly", "dev"];
const CANARY = /^\d{1,3}\.\d{1,3}\.\d{1,4}-nightly\.\d{1,10}\+canary\.[a-f0-9]{7}$/;
const VERSION = /^\d{1,3}\.\d{1,3}\.\d{1,4}(-[0-9A-Za-z.]{1,20})?$/;
const TEXT = /^[0-9A-Za-z ._()+/-]{0,60}$/;
const NAME = /^[a-z][a-z0-9_]{0,23}$/;
/**
 * What the apps count, and how it went: `Feature` and `Code` in
 * `core/nectarlink-core/src/diag/health.rs`. A new name goes in both; one
 * that isn't here isn't counted. A name no app sends any more stays while
 * older apps do.
 */
export const FEATURES = [
  "connect", "drop", "pairing", "files", "mirror", "app_window", "webcam", "mic",
  "clipboard", "crash", "unclean_exit", "background_kill", "foreground", "watchdog",
  // The PC app updating itself.
  "app_update",
];
export const CODES = [
  "ok", "lan", "usb", "relay", "bluetooth", "usbnet", "cancelled", "denied", "declined",
  "rejected", "expired", "unreachable", "no_space", "interrupted", "integrity", "queue_full", "other",
  // Why a phone couldn't reach a PC to pair, and why a PC's app ended without quitting (0.1.8).
  "no_network", "other_network", "shut_out", "no_answer", "shutdown", "update", "power",
  // A connection that went without either device ending it (0.1.8); "drop/ok" is one a device ended.
  "cut",
  // Why an update of the PC app didn't stay: the only thing said about it.
  "no_folder", "download", "not_started", "in_use", "unpack", "trial", "went_back", "taken_back",
];
/**
 * Phone makers told apart in `maker_counts`, by the first word of what the
 * phone says it is. Any other is "other".
 */
export const MAKERS = [
  "samsung", "xiaomi", "google", "vivo", "oneplus", "motorola", "realme", "oppo", "nothing", "infinix",
  "honor", "tecno", "huawei", "lenovo", "nubia", "sony", "itel", "asus", "zte", "meizu", "fairphone", "tcl",
];
/** The ways of connecting, as `connect` counts them: `path_code` in `health.rs`. */
const PATHS = ["lan", "usb", "relay", "bluetooth", "usbnet"];
/** An install's count ID: 128 random bits, lowercase hex. */
const ID = /^[0-9a-f]{32}$/;
/** Days of install hashes kept: today and the 29 before. */
export const INSTALL_DAYS = 30;
/**
 * Install hashes, with the days from before 0010 in the table they were in. UNION,
 * not UNION ALL: an install in both on the day of the change counts once.
 */
const INSTALLS = "(SELECT day, platform, channel, hash FROM installs UNION SELECT day, platform, channel, hash FROM day_installs)";

export interface Ping {
  app: string;
  channel: string;
  platform: string;
  os: string;
  hardware: string;
  features: Record<string, Record<string, number>>;
  /** The install's count ID; apps before 0.1.7 send none. */
  id?: string;
}

export function parsePing(value: unknown): Ping | string {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return "not an object";
  const v = value as Record<string, unknown>;
  if (v.v !== 1) return "v";
  if (typeof v.app !== "string" || (!VERSION.test(v.app) && !CANARY.test(v.app))) return "app";
  if (typeof v.channel !== "string" || !CHANNELS.includes(v.channel)) return "channel";
  if (typeof v.platform !== "string" || !PLATFORMS.includes(v.platform)) return "platform";
  if (typeof v.os !== "string" || !TEXT.test(v.os)) return "os";
  const hardware = v.hardware ?? "";
  if (typeof hardware !== "string" || !TEXT.test(hardware)) return "hardware";
  if (v.id !== undefined && (typeof v.id !== "string" || !ID.test(v.id))) return "id";
  const features: Record<string, Record<string, number>> = {};
  const raw = v.features ?? {};
  if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return "features";
  const entries = Object.entries(raw as Record<string, unknown>);
  if (entries.length > 16) return "features";
  for (const [feature, codes] of entries) {
    if (!NAME.test(feature) || typeof codes !== "object" || codes === null || Array.isArray(codes)) return "features";
    const list = Object.entries(codes as Record<string, unknown>);
    if (list.length > 16) return "features";
    const known: Record<string, number> = {};
    for (const [code, n] of list) {
      if (!NAME.test(code) || typeof n !== "number" || !Number.isInteger(n) || n < 0) return "features";
      if (CODES.includes(code)) known[code] = Math.min(n, ENDINGS.includes(feature) ? MOST_ENDINGS : MOST);
    }
    if (FEATURES.includes(feature)) features[feature] = known;
  }
  const ping: Ping = { app: v.app, channel: CANARY.test(v.app) ? "canary" : v.channel, platform: v.platform, os: v.os.trim(), hardware: hardware.trim(), features };
  if (typeof v.id === "string") ping.id = v.id;
  return ping;
}

/** Whether a switch kept as a secret is on: `PAUSED` and `COUNT_CONNECTED`. */
export function isOn(value: string | undefined): boolean {
  return !["", "0", "false", "off", "no"].includes((value ?? "").trim().toLowerCase());
}

/**
 * Whether the device was connected to a paired one at some time on the day the report is
 * about: it connected, or a connection it had ended, which one made the day before does too.
 */
export function wasConnected(features: Ping["features"]): boolean {
  const any = (feature: string, codes: string[]) => codes.some((code) => (features[feature]?.[code] ?? 0) > 0);
  return any("connect", PATHS) || any("drop", ["ok", "cut"]);
}

/** The install's count ID as it's kept: HMAC-SHA256 with the COUNT_KEY secret, hex. */
export async function installHash(key: string, id: string): Promise<string> {
  const encode = (text: string) => new TextEncoder().encode(text);
  const hmac = await crypto.subtle.importKey("raw", encode(key), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return hex(new Uint8Array(await crypto.subtle.sign("HMAC", hmac, encode(id))));
}

/**
 * The part of an address that stands for one sender: all of an IPv4 address,
 * and the first 64 bits of an IPv6 one, which is what a connection is given.
 */
export function senderNetwork(ip: string): string {
  const address = unmapped(ip);
  return address.includes(":") ? network6(address, 4) : address;
}

/**
 * The network around a sender's: the first 48 bits of an IPv6 address, and the first 24
 * of an IPv4 one. A mobile network can have thousands of customers in either.
 */
export function widerNetwork(ip: string): string {
  const address = unmapped(ip);
  return address.includes(":") ? network6(address, 3) : address.replace(/\.\d{1,3}$/, ".0/24");
}

/** An IPv4 address written as an IPv6 one, as itself. */
function unmapped(ip: string): string {
  return ip.match(/^::ffff:(\d{1,3}(?:\.\d{1,3}){3})$/i)?.[1] ?? ip;
}

/** The first `count` groups of 16 bits of an IPv6 address. */
function network6(ip: string, count: number): string {
  const groups = (part: string) => (part === "" ? [] : part.split(":"));
  const [head, tail] = ip.toLowerCase().split("::");
  const start = groups(head);
  if (tail !== undefined) {
    const end = groups(tail);
    // A dotted end takes the place of two groups.
    const used = start.length + end.length + (tail.includes(".") ? 1 : 0);
    start.push(...Array<string>(Math.max(0, 8 - used)).fill("0"), ...end);
  }
  return `${start.slice(0, count).map((g) => g.replace(/^0+(?=.)/, "")).join(":")}::/${count * 16}`;
}

/** Today's random salt, which is deleted tomorrow. */
export async function daySalt(env: Env, day: string): Promise<string> {
  const fresh = hex(crypto.getRandomValues(new Uint8Array(32)));
  await env.DB.prepare("INSERT OR IGNORE INTO salts (day, salt) VALUES (?1, ?2)").bind(day, fresh).run();
  const row = await env.DB.prepare("SELECT salt FROM salts WHERE day = ?1").bind(day).first<{ salt: string }>();
  return row?.salt ?? fresh;
}

/** A network hashed with the day's salt. */
export async function networkHash(salt: string, network: string): Promise<string> {
  return hex(await sha256(`${salt}|${network}`));
}

export async function receivePing(request: Request, env: Env, now: number): Promise<Response> {
  const raw = await readBody(request, MAX_PING);
  if (raw === null) return json(413, { error: "size" });
  const proofBits = Math.min(PING_BITS, Number(env.POW_BITS));
  if (!(await verify(request.headers.get("x-proof"), hex(await sha256(raw)), proofBits, now))) {
    return json(403, { error: "proof" });
  }
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(raw));
  } catch {
    return json(400, { error: "json" });
  }
  const ping = parsePing(value);
  if (typeof ping === "string") return json(400, { error: ping });

  const day = new Date(now * 1000).toISOString().slice(0, 10);
  const network = senderNetwork(request.headers.get("cf-connecting-ip") ?? "");
  const sender = await networkHash(await daySalt(env, day), network);
  const sent = await env.DB.prepare(
    `INSERT INTO day_senders (day, hash, count) VALUES (?1, ?2, 1)
     ON CONFLICT (day, hash) DO UPDATE SET count = count + 1 WHERE count < ?3 RETURNING count`,
  )
    .bind(day, sender, PER_SENDER)
    .first<{ count: number }>();
  if (!sent) return new Response(null, { status: 204 });
  const named = sent.count <= PER_SENDER_NAMED;
  const app = named ? ping.app : OTHER;

  const statements = [
    env.DB.prepare(
      `INSERT INTO usage (day, platform, app, channel, os, hardware, count) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
       ON CONFLICT (day, platform, app, channel, os, hardware) DO UPDATE SET count = count + 1`,
    ).bind(day, ping.platform, app, ping.channel, ping.os, ping.hardware),
  ];
  // Only to count distinct installs, and the phones among them that connected: its own
  // table, nothing from the sender or the rest of the report beside it. The same install
  // again that day writes only when it's the first to say it connected.
  if (ping.id !== undefined && env.COUNT_KEY) {
    const connected = ping.platform === "android" && isOn(env.COUNT_CONNECTED) ? Number(wasConnected(ping.features)) : null;
    statements.push(
      env.DB.prepare(
        `INSERT INTO day_installs (day, platform, channel, hash, connected) VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (day, platform, channel, hash) DO UPDATE SET connected = 1
         WHERE excluded.connected = 1 AND connected IS NOT 1`,
      ).bind(day, ping.platform, ping.channel, await installHash(env.COUNT_KEY, ping.id), connected),
    );
  }
  // All of this report's feature counts in one write for its version, and one
  // for a phone's maker: a row per feature and code made a report cost ten or
  // more. On their own, after the rest, so the day's totals don't depend on them.
  await env.DB.batch(statements);
  const features = featureCounts(ping.features);
  const counts = { ...features, ...pairingPeople(ping.features) };
  if (Object.keys(counts).length > 0) {
    await env.DB
      .prepare(
        `INSERT INTO version_counts (day, platform, app, counts) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (day, platform, app) DO UPDATE SET counts = (
           SELECT json_group_object(key, total) FROM (
             SELECT key, SUM(value) AS total FROM (
               SELECT key, value FROM json_each(version_counts.counts)
               UNION ALL
               SELECT key, value FROM json_each(excluded.counts)
             ) GROUP BY key
           )
         )`,
      )
      .bind(day, ping.platform, app, JSON.stringify(counts))
      .run()
      .catch((e) => console.error("feature counts failed", e instanceof Error ? e.message : "unknown"));
  }
  if (ping.platform === "android" && named) {
    // Also with no counts at all: the maker's devices are what its rates are per.
    await env.DB
      .prepare(
        `INSERT INTO maker_counts (day, maker, devices, counts) VALUES (?1, ?2, 1, ?3)
         ON CONFLICT (day, maker) DO UPDATE SET devices = devices + 1, counts = (
           SELECT json_group_object(key, total) FROM (
             SELECT key, SUM(value) AS total FROM (
               SELECT key, value FROM json_each(maker_counts.counts)
               UNION ALL
               SELECT key, value FROM json_each(excluded.counts)
             ) GROUP BY key
           )
         )`,
      )
      .bind(day, makerOf(ping.hardware), JSON.stringify(features))
      .run()
      .catch((e) => console.error("maker counts failed", e instanceof Error ? e.message : "unknown"));
  }
  return new Response(null, { status: 204 });
}

/** The maker a phone's report counts for: one of MAKERS or "other", never its model. */
export function makerOf(hardware: string): string {
  const first = hardware.trim().split(" ")[0].toLowerCase();
  return MAKERS.includes(first) ? first : OTHER;
}

/**
 * This device among the day's people: whether it couldn't reach a device to
 * pair, whether it paired, and whether both. One device each, however often
 * it tried.
 */
export function pairingPeople(features: Ping["features"]): Record<string, number> {
  const pairing = features.pairing ?? {};
  const unreached = Object.keys(UNREACHED).some((code) => (pairing[code] ?? 0) > 0);
  const paired = (pairing.ok ?? 0) > 0;
  const people: Record<string, number> = {};
  if (unreached) people["people/unreached"] = 1;
  if (paired) people["people/paired"] = 1;
  if (unreached && paired) people["people/both"] = 1;
  return people;
}

/**
 * A report's feature counts as one flat object, "feature/code" to count,
 * without zeros, and without pairing codes that ran out: those only mean a
 * pairing screen was open for five minutes. Apps before 0.1.8 still send them.
 */
export function featureCounts(features: Ping["features"]): Record<string, number> {
  const flat: Record<string, number> = {};
  for (const [feature, codes] of Object.entries(features)) {
    for (const [code, n] of Object.entries(codes)) {
      if (n > 0 && !(feature === "pairing" && code === "expired")) flat[`${feature}/${code}`] = n;
    }
  }
  return flat;
}

export function sweepUsage(env: Env, now: number): D1PreparedStatement[] {
  const today = new Date(now * 1000).toISOString().slice(0, 10);
  const oldest = new Date((now - KEEP_DAYS * 86_400) * 1000).toISOString().slice(0, 10);
  const oldestInstall = new Date((now - (INSTALL_DAYS - 1) * 86_400) * 1000).toISOString().slice(0, 10);
  return [
    env.DB.prepare("DELETE FROM day_senders WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM pingers WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM usage WHERE day < ?1").bind(oldest),
    env.DB.prepare("DELETE FROM feature_day WHERE day < ?1").bind(oldest),
    env.DB.prepare("DELETE FROM feature_counts WHERE day < ?1").bind(oldest),
    env.DB.prepare("DELETE FROM version_counts WHERE day < ?1").bind(oldest),
    env.DB.prepare("DELETE FROM maker_counts WHERE day < ?1").bind(oldest),
    env.DB.prepare("DELETE FROM day_installs WHERE day < ?1").bind(oldestInstall),
    env.DB.prepare("DELETE FROM installs WHERE day < ?1").bind(oldestInstall),
  ];
}

// ---- The stats page ----

/** Whether `given` is the stats key, compared in constant time. */
export async function isStatsKey(env: Env, given: string | null): Promise<boolean> {
  if (!env.STATS_KEY || !given) return false;
  const [a, b] = [await sha256(env.STATS_KEY), await sha256(given)];
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
  return diff === 0;
}

/** Different phones that connected, by the UTC days they did. */
export interface ConnectedPhones {
  /** The newest day whose reports are all in, and the first of the 7 to it. */
  to: string;
  from: string;
  day: number;
  week: number;
  /** The 7 days before those. */
  before: number;
  month: number;
  /** How many days of each were counted from start to end. */
  counted: { day: number; week: number; before: number; month: number };
  /** Phones' reports that came the day after `to`, and those with no count ID. */
  reports: number;
  unseen: number;
}

/**
 * How many different phones connected to a paired device on the newest whole day, and in the
 * 7, the 7 before and the 28 days to it. A report has the counts of the day before, so a
 * day's phones come in all through the next one and are all there when that's over.
 */
export async function connectedPhones(env: Env, now: number): Promise<ConnectedPhones> {
  // The days reports came; what they're about is the day before each.
  const came = (offset: number) => new Date((now - offset * 86_400) * 1000).toISOString().slice(0, 10);
  const [last, week, before, month] = [came(1), came(7), came(14), came(28)];
  const phones = await env.DB
    .prepare(
      `SELECT COUNT(DISTINCT CASE WHEN day = ?1 THEN hash END) AS day,
              COUNT(DISTINCT CASE WHEN day >= ?2 THEN hash END) AS week,
              COUNT(DISTINCT CASE WHEN day >= ?3 AND day < ?2 THEN hash END) AS before,
              COUNT(DISTINCT hash) AS month
       FROM day_installs WHERE platform = 'android' AND connected = 1 AND day >= ?4 AND day <= ?1`,
    )
    .bind(last, week, before, month)
    .first<{ day: number; week: number; before: number; month: number }>();
  // A day with a phone's row that doesn't say wasn't counted from start to end.
  const whole = (await env.DB
    .prepare(
      `SELECT day FROM day_installs WHERE platform = 'android' AND day >= ?1 AND day <= ?2
       GROUP BY day HAVING COUNT(*) = COUNT(connected)`,
    )
    .bind(month, last)
    .all<{ day: string }>()).results.map((r) => r.day);
  const reports = await env.DB
    .prepare("SELECT SUM(count) AS n FROM usage WHERE platform = 'android' AND day = ?1")
    .bind(last)
    .first<{ n: number | null }>();
  const known = await env.DB
    .prepare("SELECT COUNT(*) AS n FROM day_installs WHERE platform = 'android' AND day = ?1")
    .bind(last)
    .first<{ n: number }>();
  const sent = reports?.n ?? 0;
  return {
    to: shiftDay(last, -1),
    from: shiftDay(week, -1),
    day: phones?.day ?? 0,
    week: phones?.week ?? 0,
    before: phones?.before ?? 0,
    month: phones?.month ?? 0,
    counted: {
      day: whole.filter((d) => d === last).length,
      week: whole.filter((d) => d >= week).length,
      before: whole.filter((d) => d >= before && d < week).length,
      month: whole.length,
    },
    reports: sent,
    unseen: Math.max(0, sent - (known?.n ?? 0)),
  };
}

/** The page's first line: the week's phones, and under it what the number is and leaves out. */
function connectedLine(c: ConnectedPhones): [string, string] {
  const n = (value: number) => value.toLocaleString("en");
  const label = `Phones that connected, ${c.from} to ${c.to}`;
  const means =
    "Different phones and tablets that were connected to a paired PC at least once in those 7 days (UTC), each counted once. " +
    "The app doesn't say whether it was a PC or another phone. A reinstalled app counts as a new phone.";
  const unseen =
    `Not in it: phones without a count ID (before 0.1.7), ${n(c.unseen)} of the ${n(c.reports)} that sent a count about ${c.to}, ` +
    "and phones that send no count, whose number isn't known.";
  const notes = `<br><em>${esc(means)}</em><br><em>${esc(unseen)}</em>`;
  if (c.counted.month === 0 && c.month === 0) return [label, `Nothing counted yet${notes}`];
  const part = (counted: number, days: number) => (counted < days ? ` (only ${counted} of ${days} days counted in full)` : "");
  const change = c.counted.week === 7 && c.counted.before === 7 ? trend(c.week, c.before) : "";
  const before = c.counted.before === 0 ? "The week before wasn't counted" : `${n(c.before)} the week before${part(c.counted.before, 7)}`;
  return [
    label,
    `<b>${n(c.week)}</b>${part(c.counted.week, 7)}${change && ` <em>${change}</em>`}<br>${before}<br>` +
      `${n(c.day)} on ${c.to}${part(c.counted.day, 1)}, ${n(c.month)} in the 28 days to it${part(c.counted.month, 28)}${notes}`,
  ];
}

interface Row {
  [key: string]: string | number;
}

export async function statsPage(env: Env, now: number): Promise<Response> {
  const day = (offset: number) => new Date((now - offset * 86_400) * 1000).toISOString().slice(0, 10);
  const [today, yesterday, week, month] = [day(0), day(1), day(7), day(30)];
  const all = async (sql: string, ...args: unknown[]) =>
    (await env.DB.prepare(sql).bind(...args).all<Row>()).results;

  const devices = (await env.DB
    .prepare("SELECT day, platform, app, SUM(count) AS n FROM usage WHERE day >= ?1 GROUP BY day, platform, app ORDER BY day")
    .bind(month)
    .all<Devices>()).results;
  const daily = new Map<string, Map<string, number>>();
  for (const d of devices) {
    const platforms = daily.get(d.day) ?? new Map<string, number>();
    platforms.set(d.platform, (platforms.get(d.platform) ?? 0) + d.n);
    daily.set(d.day, platforms);
  }
  const average = async (from: string) =>
    (await all("SELECT SUM(count) AS n, COUNT(DISTINCT day) AS days FROM usage WHERE day >= ?1 AND day < ?2", from, today))[0];
  const [avg7, avg30] = [await average(week), await average(month)];
  const latest = String((await all("SELECT MAX(day) AS d FROM usage WHERE day < ?1", today))[0]?.d ?? yesterday);
  const by = (column: string) =>
    all(`SELECT ${column} AS name, SUM(count) AS n FROM usage WHERE day = ?1 GROUP BY ${column} ORDER BY n DESC LIMIT 25`, latest);
  const [platforms, versions, systems, hardware] = [await by("platform"), await by("app"), await by("os"), await by("hardware")];
  // Distinct installs, by the hashes of their count IDs (0.1.7 and later).
  const installsFrom = day(INSTALL_DAYS - 1);
  const installsDaily = await all(
    `SELECT day, platform, channel, COUNT(*) AS n FROM ${INSTALLS} WHERE day >= ?1 GROUP BY day, platform, channel ORDER BY day DESC`,
    installsFrom,
  );
  const installsMonth = await all(
    `SELECT platform, channel, COUNT(DISTINCT hash) AS n FROM ${INSTALLS} WHERE day >= ?1 GROUP BY platform, channel ORDER BY n DESC`,
    installsFrom,
  );
  const installsMonthTotal = Number(
    (await all(`SELECT COUNT(DISTINCT hash) AS n FROM ${INSTALLS} WHERE day >= ?1`, installsFrom))[0]?.n ?? 0,
  );
  const installsOn = (d: string, platform?: string, channel?: string) =>
    installsDaily
      .filter((r) => r.day === d && (platform === undefined || (r.platform === platform && r.channel === channel)))
      .reduce((sum, r) => sum + Number(r.n), 0);
  const installRows: Row[] = installsMonth.map((r) => ({
    platform: r.platform,
    channel: r.channel,
    day: installsOn(latest, String(r.platform), String(r.channel)),
    month: r.n,
  }));
  const installDays: Row[] = Array.from(new Set(installsDaily.map((r) => String(r.day)))).map((d) => ({
    day: d,
    n: installsOn(d),
    split: installsDaily
      .filter((r) => r.day === d)
      .map((r) => `${r.platform} ${r.channel} ${r.n}`)
      .join(", "),
  }));

  // Two weeks of what features did, from the totals kept per version, per
  // platform (before versions were kept apart) and per code (before that).
  const counts = (await env.DB
    .prepare(
      `SELECT day, platform, key, SUM(n) AS n FROM (
         SELECT v.day, v.platform, j.key AS key, j.value AS n FROM version_counts v, json_each(v.counts) j WHERE v.day >= ?1
         UNION ALL
         SELECT f.day, f.platform, j.key AS key, j.value AS n FROM feature_counts f, json_each(f.counts) j WHERE f.day >= ?1
         UNION ALL
         SELECT day, platform, feature || '/' || code AS key, count AS n FROM feature_day WHERE day >= ?1
       ) GROUP BY day, platform, key`,
    )
    .bind(shiftDay(latest, -13))
    .all<Count>()).results;
  const versionDays = (await env.DB
    .prepare(
      `SELECT v.day, v.platform, v.app,
              SUM(CASE WHEN j.key = 'crash/ok' THEN j.value ELSE 0 END) AS crashes,
              SUM(CASE WHEN j.key = 'unclean_exit/ok' THEN j.value ELSE 0 END) AS unexplained,
              SUM(CASE WHEN j.key = 'drop/cut' THEN j.value ELSE 0 END) AS cuts,
              SUM(CASE WHEN j.key NOT LIKE 'people/%'
                        AND substr(j.key, instr(j.key, '/') + 1) NOT IN (${NOT_FAILED.map((c) => `'${c}'`).join(", ")})
                       THEN j.value ELSE 0 END) AS failures
       FROM version_counts v, json_each(v.counts) j WHERE v.day >= ?1 AND v.day <= ?2
       GROUP BY v.day, v.platform, v.app`,
    )
    .bind(shiftDay(latest, -6), latest)
    .all<VersionDay>()).results;
  const named = devices.filter((d) => d.app !== OTHER);
  const rates = versionRates(named, versionDays, month, shiftDay(latest, -6), latest);
  const one = (n: number) => n.toFixed(1);
  const versionRows: Row[] = rates.map((r) => ({
    platform: r.platform,
    app: r.app,
    devices: Math.round(r.devices / r.days).toLocaleString("en"),
    crashes: one(per1000(r.crashes, r.devices)),
    unexplained: r.platform === "android" || r.platform === "ios" ? "" : one(per1000(r.unexplained, r.devices)),
    failures: one(per1000(r.failures, r.devices)),
    // Versions before 0.1.8 don't say.
    cuts: r.cuts === 0 ? "" : one(per1000(r.cuts, r.devices)),
  }));

  const makerDays = (await env.DB
    .prepare(
      `SELECT m.day, m.maker, m.devices,
              SUM(CASE WHEN j.key = 'background_kill/ok' THEN j.value ELSE 0 END) AS kills,
              SUM(CASE WHEN j.key = 'drop/cut' THEN j.value ELSE 0 END) AS cuts,
              SUM(CASE WHEN j.key = 'connect/relay' THEN j.value ELSE 0 END) AS relayed,
              SUM(CASE WHEN j.key = 'crash/ok' THEN j.value ELSE 0 END) AS crashes
       FROM maker_counts m LEFT JOIN json_each(m.counts) j WHERE m.day >= ?1 AND m.day <= ?2
       GROUP BY m.day, m.maker, m.devices`,
    )
    .bind(shiftDay(latest, -6), latest)
    .all<MakerDay>()).results;
  const makerRows: Row[] = makerRates(makerDays).map((r) => ({
    maker: r.maker,
    devices: Math.round(r.devices / r.days).toLocaleString("en"),
    kills: one(per1000(r.kills, r.devices)),
    cuts: one(per1000(r.cuts, r.devices)),
    relayed: one(per1000(r.relayed, r.devices)),
    crashes: one(per1000(r.crashes, r.devices)),
  }));

  const sum = (key: string, from: string, platform?: string, to = today) =>
    counts
      .filter((c) => c.key === key && c.day >= from && c.day <= to && (platform === undefined || c.platform === platform))
      .reduce((s, c) => s + c.n, 0);
  const reasonRows: Row[] = Object.entries(UNREACHED).map(([code, name]) => ({ name, n: sum(`pairing/${code}`, week) }));
  reasonRows.push({ name: "In all", n: reasonRows.reduce((s, r) => s + Number(r.n), 0) });
  const endings: [string, string][] = [
    ["ok", "Unexplained"],
    ["shutdown", "PC shut down, restarted or signed out"],
    ["power", "PC went off"],
    ["update", "Closed by an update"],
  ];
  const endRows: Row[] = endings.map(([code, name]) => ({
    name,
    windows: sum(`unclean_exit/${code}`, week, "windows"),
    linux: sum(`unclean_exit/${code}`, week, "linux"),
    macos: sum(`unclean_exit/${code}`, week, "macos"),
  }));
  const failing: Row[] = failed(counts, week);

  const days = [...daily.keys()];
  const platformsSeen = Array.from(new Set(devices.map((r) => r.platform))).sort();
  const total = (d: string) => [...(daily.get(d)?.values() ?? [])].reduce((s, n) => s + n, 0);
  const peak = Math.max(1, ...days.map(total));
  const perDay = (r: Row | undefined) =>
    r && Number(r.days) > 0 ? Math.round(Number(r.n) / Number(r.days)).toLocaleString("en") : "–";

  const bars = days
    .map((d) => {
      const n = total(d);
      const split = platformsSeen.map((p) => `${p} ${daily.get(d)?.get(p) ?? 0}`).join(", ");
      return `<div class="bar" title="${esc(`${d}: ${n} (${split})`)}"><span style="height:${Math.max(2, (n / peak) * 100)}%"></span><em>${esc(d.slice(5))}</em></div>`;
    })
    .join("");

  // The lines at the top.
  const before = shiftDay(latest, -7);
  const phones = daily.get(latest)?.get("android") ?? 0;
  const people = (key: string, d: string) => sum(`people/${key}`, d, "android", d);
  const kept = (d: string) => counts.some((c) => c.day === d && c.platform === "android" && split(c.key)[0] === "people");
  const change = (now: number, was: number | undefined) => {
    const text = trend(now, was);
    return text && ` <em>${text}</em>`;
  };
  const phonesLine = (key: string, words: string) =>
    `<b>${people(key, latest).toLocaleString("en")}</b> ${words}${change(people(key, latest), kept(before) ? people(key, before) : undefined)}`;
  const releases = crashesByRelease(rates);
  const worse = gotWorse(counts, devices, latest);
  const glance: [string, string][] = [
    connectedLine(await connectedPhones(env, now)),
    [`Devices on ${latest}`, `<b>${total(latest).toLocaleString("en")}</b>${change(total(latest), total(before) || undefined)}`],
    [
      "Phones pairing",
      phones >= MIN_DEVICES && kept(latest)
        ? `${phonesLine("paired", "paired")}<br>${phonesLine("unreached", "couldn't reach a PC")}<br><em>${people("both", latest).toLocaleString("en")} of them paired the same day</em>`
        : "Not enough yet",
    ],
    [
      "Crashes per 1,000 devices a day",
      releases.length === 0
        ? "Not enough yet"
        : releases.map((r, i) => (i === 0 ? `<b>${one(r.rate)}</b> on ${esc(r.app)}` : `${one(r.rate)} on ${esc(r.app)}`)).join(", "),
    ],
    [
      "What got worse this week",
      worse === null
        ? "Nothing"
        : `<b>${esc(worse.feature)}</b> fails ${one(worse.now)} times a day per 1,000 devices, it was ${one(worse.before)}`,
    ],
  ];

  const table = (title: string, rows: Row[], columns: [string, string][]) => `
    <section><h2>${esc(title)}</h2>${
      rows.length === 0
        ? `<p class="none">Nothing yet.</p>`
        : `<table><thead><tr>${columns.map(([, label]) => `<th>${esc(label)}</th>`).join("")}</tr></thead><tbody>${rows
            .map((r) => `<tr>${columns.map(([key]) => `<td>${esc(String(r[key] ?? ""))}</td>`).join("")}</tr>`)
            .join("")}</tbody></table>`
    }</section>`;

  const html = `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="robots" content="noindex"><title>NectarLink stats</title><style>
:root{--bg:#fbf8f2;--fg:#1d1b16;--muted:#6b665b;--line:#e4dfd3;--accent:#c27c0e}
@media (prefers-color-scheme:dark){:root{--bg:#161512;--fg:#ece7dc;--muted:#a49e91;--line:#2e2b25;--accent:#f0a93a}}
body{margin:0;background:var(--bg);color:var(--fg);font:15px/1.5 system-ui,sans-serif}
main{max-width:960px;margin:0 auto;padding:24px 16px 48px}
h1{font-size:24px;margin:0 0 4px}h2{font-size:16px;margin:28px 0 8px}
.sub,.none,em{color:var(--muted)}.none{margin:0}
.glance{border:1px solid var(--line);border-radius:12px;margin-top:20px;border-collapse:separate}.glance tr:last-child td,.glance tr:last-child th{border-bottom:0}
.glance th{width:40%;vertical-align:top}.glance b{font-size:20px}em{font-style:normal}.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(160px,1fr));gap:12px;margin-top:20px}
.tile{border:1px solid var(--line);border-radius:12px;padding:12px 14px}.tile b{display:block;font-size:26px}
.chart{display:flex;align-items:flex-end;gap:3px;height:160px;border-bottom:1px solid var(--line);overflow-x:auto}
.bar{flex:1 0 14px;display:flex;flex-direction:column;justify-content:flex-end;height:100%;position:relative}
.bar span{background:var(--accent);border-radius:3px 3px 0 0;display:block}
.bar em{font-size:10px;font-style:normal;text-align:center;position:absolute;bottom:-18px;width:100%}
.chart+p{margin-top:24px}table{border-collapse:collapse;width:100%}
td,th{text-align:left;padding:6px 8px;border-bottom:1px solid var(--line)}th{color:var(--muted);font-weight:500}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(280px,1fr));gap:0 24px}
</style></head><body><main>
<h1>NectarLink stats</h1>
<p class="sub">Installs that sent their daily count. Devices count once a day, and a week's numbers are a daily average. Installs are told apart by the random ID made for this count (0.1.7 and later), kept as a keyed hash for 30 days; a reinstall makes a new one.</p>
<table class="glance"><tbody>${glance.map(([label, text]) => `<tr><th>${esc(label)}</th><td>${text}</td></tr>`).join("")}</tbody></table>
<h2>Devices a day, last 30 days</h2>
<div class="chart">${bars || `<p class="none">Nothing yet.</p>`}</div>
<p class="sub">Hover a bar for the split by platform.</p>
${table("How each version did, last 7 days", versionRows, [["platform", "Platform"], ["app", "Version"], ["devices", "Devices a day"], ["crashes", "Crashes"], ["unexplained", "Ended, no reason known"], ["failures", "Failures"], ["cuts", "Connections cut"]])}
<p class="sub">Per 1,000 devices a day. Only days with ${MIN_DEVICES} or more devices of a version, without its first: a report has the day before's counts, made before the update. Just after a release, some of the version before is still in it.</p>
${table("How each phone maker did, last 7 days", makerRows, [["maker", "Maker"], ["devices", "Devices a day"], ["kills", "Closed in the background"], ["cuts", "Connections cut"], ["relayed", "Connected over the internet"], ["crashes", "Crashes"]])}
<p class="sub">Per 1,000 devices a day. Only days with ${MIN_DEVICES} or more devices of a maker. Connections cut are counted by 0.1.8 and later.</p>
<div class="grid">
${table("Why phones couldn't reach a PC to pair, last 7 days", reasonRows, [["name", "Reason"], ["n", "Times"]])}
${table("Ended without quitting, last 7 days", endRows, [["name", "Why"], ["windows", "Windows"], ["linux", "Linux"], ["macos", "macOS"]])}
</div>
${table("What failed most, last 7 days", failing, [["platform", "Platform"], ["feature", "Feature"], ["code", "Outcome"], ["n", "Times"]])}
<h2>Devices and installs</h2>
<div class="tiles">
  <div class="tile"><em>${esc(latest)}</em><b>${total(latest).toLocaleString("en")}</b>devices</div>
  <div class="tile"><em>Last 7 days</em><b>${perDay(avg7)}</b>a day on average</div>
  <div class="tile"><em>Last 30 days</em><b>${perDay(avg30)}</b>a day on average</div>
  <div class="tile"><em>Today so far</em><b>${total(today).toLocaleString("en")}</b>devices</div>
  <div class="tile"><em>Installs on ${esc(latest)}</em><b>${installsOn(latest).toLocaleString("en")}</b>distinct</div>
  <div class="tile"><em>Installs, last ${INSTALL_DAYS} days</em><b>${installsMonthTotal.toLocaleString("en")}</b>distinct</div>
</div>
<div class="grid">
${table(`Platforms on ${latest}`, platforms, [["name", "Platform"], ["n", "Devices"]])}
${table(`Versions on ${latest}`, versions, [["name", "Version"], ["n", "Devices"]])}
${table(`Systems on ${latest}`, systems, [["name", "OS"], ["n", "Devices"]])}
${table(`Phones and graphics on ${latest}`, hardware, [["name", "Model or GPU"], ["n", "Devices"]])}
</div>
<div class="grid">
${table(`Distinct installs by platform and channel`, installRows, [["platform", "Platform"], ["channel", "Channel"], ["day", `On ${latest}`], ["month", `Last ${INSTALL_DAYS} days`]])}
${table("Distinct installs a day", installDays, [["day", "Day"], ["n", "Installs"], ["split", "Platform and channel"]])}
</div>
</main></body></html>`;
  return new Response(html, {
    headers: {
      "content-type": "text/html; charset=utf-8",
      "cache-control": "no-store",
      "x-robots-tag": "noindex",
      "referrer-policy": "no-referrer",
      "content-security-policy": "default-src 'none'; style-src 'unsafe-inline'",
    },
  });
}

function esc(s: string): string {
  return s.replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c] ?? c);
}

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store" },
  });
}
