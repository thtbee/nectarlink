// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
// The NectarLink report service: takes a report from the app and files it as
// an issue, so people without a GitHub account can send one.
//
//   POST /v1/report        -> 200 { issue, url } or 202 { queued: true };
//        with `reply: false` when this report can't be replied to from the app
//   GET  /v1/report/<rid>  -> 200 { issue, url }, 202 while queued, 404
//   POST /v1/report/<rid>/reply -> 200 { comment }: the reporter answers on
//        the issue from the app, with the key whose hash came with the report
//   POST /v1/ping          -> 204: the daily count (usage.ts)
//   GET  /stats?key=...    -> the private page of daily totals
//   GET  /v1/stars         -> 200 { stars }: the repository's stars, down to a
//        hundred, for the website
//
// Nothing about the sender is kept: no address, no account. Report text is
// held only while a report waits in the queue.

import { readBody } from "./body";
import { AppClient, GitHubError, type GitHub } from "./github";
import { hex, sha256, verify } from "./pow";
import {
  MAX_REPLY,
  MAX_REQUEST,
  type Report,
  crashDetails,
  crashVersion,
  issueBody,
  labels,
  merge,
  parse,
  repeatCrashBody,
  replyBody,
  tally,
  title,
} from "./report";
import { daySalt, isOn, isStatsKey, networkHash, receivePing, senderNetwork, statsPage, sweepUsage, widerNetwork } from "./usage";

export interface Env {
  DB: D1Database;
  REPO: string;
  GITHUB_APP_ID: string;
  GITHUB_INSTALLATION: string;
  /** Secret: the app's private key, PEM. */
  GITHUB_APP_KEY: string;
  POW_BITS: string;
  /** New issues a day before the rest wait in the queue. */
  DAILY_ISSUES: string;
  /** Reports a day from one sender. */
  SENDER_DAILY: string;
  /** Set to `1` to file and queue nothing for a while: the apps keep their reports and send them later. */
  PAUSED?: string;
  /** Secret: the key in the stats page's link. */
  STATS_KEY?: string;
  /** Secret: keys the hashes of installs' count IDs. Without it no install is told apart. */
  COUNT_KEY?: string;
  /** Set to `1` to keep whether each phone connected, for the number of phones that did in a week. */
  COUNT_CONNECTED?: string;
}

const DAY = 86_400;
const QUEUE_MAX = 500;
const QUEUE_DAYS = 7;
const KEEP_DAYS = 90;
/** Replies a day on one report. */
const REPLIES_DAILY = 10;
/** The same reply again within this many seconds is the one already posted. */
const SAME_REPLY = 600;
/** A reply still being posted after this many seconds never will be. */
const REPLY_POSTING = 60;
/** A report still being filed after this many seconds never will be. */
const REPORT_FILING = 60;
/** How often, and how many times, to look whether the same report or reply got through. */
const SAME_WAIT_MS = 250;
const SAME_WAITS = 20;
/** Times GitHub may refuse a waiting report before it's dropped. */
const MAX_TRIES = 10;
/**
 * What the network around a sender may have a day: reports, and places in the queue. More
 * for IPv4, where a mobile network has thousands of customers behind a few addresses. Past
 * it the app is told to try later, so nobody's report is lost.
 */
const WIDER_IPV6 = { reports: 15, waiting: 10 };
const WIDER_IPV4 = { reports: 40, waiting: 25 };
/** Repeat detail comments on one open crash issue: from each version that crashed, and in a day. */
const DETAILS_PER_VERSION = 3;
const DETAILS_DAILY = 5;
/** How many details, and how many versions' counts of them, an issue remembers: the newest. */
const DETAILS_KEPT = 100;

export default {
  async fetch(request: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
    const answer = handle(request, env, client(env), Math.floor(Date.now() / 1000));
    // An app that stops waiting doesn't cut off what's being filed.
    ctx.waitUntil(answer.catch(() => {}));
    return answer;
  },
  async scheduled(_event: ScheduledController, env: Env): Promise<void> {
    const now = Math.floor(Date.now() / 1000);
    try {
      await sweep(env, client(env), now);
    } finally {
      await countStars(env, client(env), now);
    }
  },
} satisfies ExportedHandler<Env>;

function client(env: Env): GitHub {
  return new AppClient(env.GITHUB_APP_ID, env.GITHUB_INSTALLATION, env.GITHUB_APP_KEY, env.REPO);
}

export async function handle(request: Request, env: Env, github: GitHub, now: number): Promise<Response> {
  const url = new URL(request.url);
  if (url.pathname === "/v1/report") {
    if (request.method !== "POST") return reply(405, { error: "method" });
    return receive(request, env, github, now);
  }
  if (url.pathname === "/v1/ping") {
    if (request.method !== "POST") return reply(405, { error: "method" });
    if (!request.headers.get("content-type")?.startsWith("application/json")) return reply(415, { error: "json" });
    return receivePing(request, env, now);
  }
  if (url.pathname === "/stats") {
    if (request.method !== "GET") return reply(405, { error: "method" });
    if (!(await isStatsKey(env, url.searchParams.get("key")))) return reply(404, { error: "not found" });
    return statsPage(env, now);
  }
  if (url.pathname === "/v1/stars") {
    if (request.method !== "GET") return reply(405, { error: "method" });
    const row = await env.DB.prepare("SELECT count FROM stars WHERE id = 1").first<{ count: number }>();
    if (!row) return reply(404, { error: "unknown" });
    return reply(200, { stars: row.count }, "public, max-age=3600");
  }
  const answer = url.pathname.match(/^\/v1\/report\/([0-9a-z]{16,32})\/reply$/);
  if (answer) {
    if (request.method !== "POST") return reply(405, { error: "method" });
    return receiveReply(answer[1], request, env, github, now);
  }
  const status = url.pathname.match(/^\/v1\/report\/([0-9a-z]{16,32})$/);
  if (status) {
    if (request.method !== "GET") return reply(405, { error: "method" });
    return lookup(status[1], env);
  }
  return reply(404, { error: "not found" });
}

async function receive(request: Request, env: Env, github: GitHub, now: number): Promise<Response> {
  if (!request.headers.get("content-type")?.startsWith("application/json")) {
    return reply(415, { error: "json" });
  }
  const raw = await readBody(request, MAX_REQUEST);
  if (raw === null) return reply(413, { error: "size" });

  // The proof first: nothing below touches storage or GitHub without it.
  const requestHash = hex(await sha256(raw));
  if (!(await verify(request.headers.get("x-proof"), requestHash, Number(env.POW_BITS), now))) {
    return reply(403, { error: "proof" });
  }

  let json: unknown;
  try {
    json = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(raw));
  } catch {
    return reply(400, { error: "json" });
  }
  const report = parse(json);
  if (typeof report === "string") return reply(400, { error: report });

  const bodyHash = hex(await sha256(report.body));
  const before = await settled(env, report.rid, bodyHash);
  if (before) return before;
  // The app keeps a report it gets this answer for, and sends it again later.
  if (isPaused(env)) return reply(503, { error: "paused" });
  // The app tries the service's other address when an answer takes too long: the same
  // report again waits for what becomes of the first, and is filed only if that failed.
  for (let waits = 0; !(await claimReport(env, report.rid, now)); waits++) {
    const meanwhile = await settled(env, report.rid, bodyHash);
    if (meanwhile) return meanwhile;
    if (waits >= SAME_WAITS) return reply(503, { error: "busy" });
    await new Promise((resolve) => setTimeout(resolve, SAME_WAIT_MS));
  }
  let answer: Response | undefined;
  try {
    // Looked at again now that it's claimed: a first request that took longer than
    // `REPORT_FILING` can have finished since the last look.
    answer = (await settled(env, report.rid, bodyHash)) ?? (await take(report, bodyHash, request, env, github, now));
    return answer;
  } finally {
    // Neither filed nor queued: it may be sent again at once, without
    // clearing a newer claim that reclaimed `rid` after `REPORT_FILING`.
    if (!answer || answer.status >= 400) await releaseReport(env, report.rid, now);
  }
}

function isPaused(env: Env): boolean {
  return isOn(env.PAUSED);
}

/** The answer for a report that was filed or queued before, or `undefined` when it wasn't. */
async function settled(env: Env, rid: string, bodyHash: string): Promise<Response | undefined> {
  const known = await env.DB.prepare(
    "SELECT rid, issue, reply_hash FROM reports WHERE rid = ?1 OR body_hash = ?2 ORDER BY rid = ?1 DESC LIMIT 1",
  )
    .bind(rid, bodyHash)
    .first<{ rid: string; issue: number; reply_hash: string | null }>();
  // The same text under another ID isn't kept, so that one takes no replies.
  if (known) return filed(env, { issue: known.issue, reply: known.rid === rid && known.reply_hash !== null });
  if (await env.DB.prepare("SELECT 1 FROM queue WHERE rid = ?1").bind(rid).first()) {
    return reply(202, { queued: true });
  }
  return undefined;
}

/** Marks a report as the one being filed. False when the same one came just now. */
async function claimReport(env: Env, rid: string, now: number): Promise<boolean> {
  const claimed = await env.DB.prepare(
    "INSERT INTO filing (rid, at) VALUES (?1, ?2) ON CONFLICT (rid) DO UPDATE SET at = ?2 WHERE at <= ?2 - ?3",
  )
    .bind(rid, now, REPORT_FILING)
    .run();
  return claimed.meta.changes === 1;
}

async function releaseReport(env: Env, rid: string, at: number): Promise<void> {
  await env.DB.prepare("DELETE FROM filing WHERE rid = ?1 AND at = ?2").bind(rid, at).run().catch(() => {});
}

/** Files or queues a report that's new, within the limits. */
async function take(
  report: Report,
  bodyHash: string,
  request: Request,
  env: Env,
  github: GitHub,
  now: number,
): Promise<Response> {
  const day = dayOf(now);
  const limit = Number(env.SENDER_DAILY);
  if (!(limit > 0)) return reply(429, { error: "limit" });
  const address = request.headers.get("cf-connecting-ip") ?? "";
  const salt = await daySalt(env, day);
  const sender = await networkHash(salt, senderNetwork(address));
  const around = widerNetwork(address);
  const wider = around.endsWith("/48") ? WIDER_IPV6 : WIDER_IPV4;
  const network = await networkHash(salt, around);
  // Looked at before the sender is counted: a report that has to wait for tomorrow
  // doesn't use up the sender's own.
  const had = await env.DB.prepare("SELECT reports FROM day_networks WHERE day = ?1 AND hash = ?2")
    .bind(day, network)
    .first<{ reports: number }>();
  if ((had?.reports ?? 0) >= wider.reports) return reply(503, { error: "busy" });
  const sent = await env.DB.prepare(
    `INSERT INTO senders (day, hash, count) VALUES (?1, ?2, 1)
     ON CONFLICT (day, hash) DO UPDATE SET count = count + 1 WHERE count < ?3 RETURNING count`,
  ).bind(day, sender, limit).first<{ count: number }>();
  if (!sent) return reply(429, { error: "limit" });
  const first = sent.count === 1;
  const counted = await env.DB.prepare(
    `INSERT INTO day_networks (day, hash, reports) VALUES (?1, ?2, 1)
     ON CONFLICT (day, hash) DO UPDATE SET reports = reports + 1 WHERE reports < ?3`,
  )
    .bind(day, network, wider.reports)
    .run();
  if (counted.meta.changes !== 1) return reply(503, { error: "busy" });

  const daily = Number(env.DAILY_ISSUES);
  const done = await file(report, bodyHash, env, github, now, first ? daily : shared(daily), network);
  if (typeof done === "object") return filed(env, done);
  const queued = await env.DB.prepare("SELECT COUNT(*) AS n FROM queue").first<{ n: number }>();
  if ((queued?.n ?? 0) >= (first ? QUEUE_MAX : shared(QUEUE_MAX))) return reply(503, { error: "busy" });
  const place = await env.DB.prepare(
    "UPDATE day_networks SET waiting = waiting + 1 WHERE day = ?1 AND hash = ?2 AND waiting < ?3",
  )
    .bind(day, network, wider.waiting)
    .run();
  if (place.meta.changes !== 1) return reply(503, { error: "busy" });
  await env.DB.prepare("INSERT INTO queue (rid, payload, at) VALUES (?1, ?2, ?3)")
    .bind(report.rid, JSON.stringify(report), now)
    .run();
  return reply(202, { queued: true });
}

/** What of a day's issues, or of the queue, is left for all but a sender's first report of the day. */
function shared(all: number): number {
  return all - Math.floor(all / 5);
}

/** Where a report went, and whether the app can reply to it. */
interface Filed {
  issue: number;
  reply: boolean;
}

/**
 * Files `report`: a crash whose signature has an open issue is counted on
 * it; anything else becomes a new issue, unless today has had `dailyLimit`.
 * `defer` for a rejected item, `stop` for a shared outage and `undefined`
 * when the day's quota is exhausted. `from` is the salted hash of the network
 * it came from, or its own ID once it waited: the queue doesn't say from where.
 */
async function file(
  report: Report,
  bodyHash: string,
  env: Env,
  github: GitHub,
  now: number,
  dailyLimit: number,
  from: string,
): Promise<Filed | "defer" | "stop" | undefined> {
  try {
    const sig = report.sig
      ? await env.DB.prepare("SELECT * FROM sigs WHERE sig = ?1").bind(report.sig).first<SigRow>()
      : null;
    if (sig) {
      const state = await github.issueState(sig.issue);
      if (state !== "open") {
        await env.DB.prepare("DELETE FROM sigs WHERE sig = ?1").bind(sig.sig).run();
      } else if (report.kind === "crash") {
        await count(sig, report, env, github, now, from);
        await remember(env, report.rid, bodyHash, sig.issue, now);
        return { issue: sig.issue, reply: false };
      }
    }

    const day = dayOf(now);
    if (!(dailyLimit > 0)) return undefined;
    const reserved = await env.DB.prepare(
      "INSERT INTO days (day, issues) VALUES (?1, 1) ON CONFLICT (day) DO UPDATE SET issues = issues + 1 WHERE issues < ?2",
    )
      .bind(day, dailyLimit)
      .run();
    if (reserved.meta.changes !== 1) return undefined;

    let issue: number;
    try {
      issue = await github.createIssue(title(report), issueBody(report), labels(report));
    } catch (e) {
      await env.DB.prepare("UPDATE days SET issues = MAX(issues - 1, 0) WHERE day = ?1").bind(day).run().catch(() => {});
      throw e;
    }
    const initialDetail = await detailHash(report);
    const kept = await save(env, [
      env.DB.prepare(
        "INSERT OR REPLACE INTO reports (rid, body_hash, issue, at, reply_hash) VALUES (?1, ?2, ?3, ?4, ?5)",
      ).bind(report.rid, bodyHash, issue, now, report.reply_hash ?? null),
      ...(report.sig
        ? [
            env.DB.prepare(
              "INSERT OR IGNORE INTO sigs (sig, issue, count, versions, platforms, at, detail_hashes, detail_versions) VALUES (?1, ?2, 1, ?3, ?4, ?5, ?6, ?7)",
            ).bind(
              report.sig,
              issue,
              JSON.stringify(report.versions),
              JSON.stringify(report.platforms),
              now,
              JSON.stringify(initialDetail ? [initialDetail] : []),
              JSON.stringify(initialDetail ? { [crashVersion(report.body, report.sig)]: 1 } : {}),
            ),
          ]
        : []),
    ]);
    return { issue, reply: kept && report.reply_hash !== undefined };
  } catch (e) {
    console.error("filing failed", e instanceof Error ? e.message : "unknown");
    if (e instanceof GitHubError && e.status >= 400 && e.status < 500 && ![401, 403, 429].includes(e.status)) {
      return "defer";
    }
    return "stop";
  }
}

/**
 * Notes an issue that was just made. It's there by now, so a failure is
 * tried again and then let go: filing the report once more would open a
 * second one. False when it couldn't be noted.
 */
async function save(env: Env, statements: D1PreparedStatement[]): Promise<boolean> {
  for (let attempt = 0; attempt < 3; attempt++) {
    try {
      await env.DB.batch(statements);
      return true;
    } catch (e) {
      console.error("saving failed", e instanceof Error ? e.message : "unknown");
    }
  }
  return false;
}

interface SigRow {
  sig: string;
  issue: number;
  count: number;
  comment: number | null;
  versions: string;
  platforms: string;
  detail_hashes: string;
  detail_versions: string;
}

async function detailHash(report: Report): Promise<string | null> {
  if (!report.sig) return null;
  const details = crashDetails(report.body, report.sig);
  if (details === null) return null;
  return hex(await sha256(details)).slice(0, 12);
}

/**
 * Adds a report to a crash's tally comment, and posts the report as a comment
 * when it carries stack or diagnostic details not yet seen on this issue
 * (deduped by hash) (#1259). Each version has its own `DETAILS_PER_VERSION`, so a
 * new release's details are taken however many older ones left, and each network
 * adds one a day.
 */
async function count(sig: SigRow, report: Report, env: Env, github: GitHub, now: number, from: string): Promise<void> {
  const n = sig.count + 1;
  const versions = merge(JSON.parse(sig.versions) as string[], report.versions);
  const platforms = merge(JSON.parse(sig.platforms) as string[], report.platforms);
  const hashes = JSON.parse(sig.detail_hashes || "[]") as string[];
  const perVersion = JSON.parse(sig.detail_versions || "{}") as Record<string, number>;
  const hash = await detailHash(report);
  const version = crashVersion(report.body, sig.sig);
  const had = perVersion[version] ?? 0;
  const text = tally(n, versions, platforms);
  let comment = sig.comment;
  if (comment === null) comment = await github.createComment(sig.issue, text);
  else await github.updateComment(comment, text);
  if (hash !== null && !hashes.includes(hash) && had < DETAILS_PER_VERSION) {
    const day = dayOf(now);
    const key = hex(await sha256(`${from}|${sig.issue}`));
    if (await claimDetail(env, day, sig.issue, key)) {
      try {
        await github.createComment(sig.issue, repeatCrashBody(report));
      } catch (e) {
        await env.DB.prepare("DELETE FROM day_details WHERE day = ?1 AND issue = ?2 AND hash = ?3")
          .bind(day, sig.issue, key)
          .run()
          .catch(() => {});
        throw e;
      }
      hashes.push(hash);
      perVersion[version] = had + 1;
    }
  }
  await env.DB.prepare(
    "UPDATE sigs SET count = ?2, comment = ?3, versions = ?4, platforms = ?5, at = ?6, detail_hashes = ?7, detail_versions = ?8 WHERE sig = ?1",
  )
    .bind(
      sig.sig,
      n,
      comment,
      JSON.stringify(versions),
      JSON.stringify(platforms),
      now,
      JSON.stringify(hashes.slice(-DETAILS_KEPT)),
      JSON.stringify(Object.fromEntries(Object.entries(perVersion).slice(-DETAILS_KEPT))),
    )
    .run();
}

/** Takes one of the issue's detail comments for today. False when they're gone, or `key` had one. */
async function claimDetail(env: Env, day: string, issue: number, key: string): Promise<boolean> {
  const claimed = await env.DB.prepare(
    `INSERT OR IGNORE INTO day_details (day, issue, hash)
     SELECT ?1, ?2, ?3 WHERE (SELECT COUNT(*) FROM day_details WHERE day = ?1 AND issue = ?2) < ?4`,
  )
    .bind(day, issue, key, DETAILS_DAILY)
    .run();
  return claimed.meta.changes === 1;
}

async function remember(
  env: Env,
  rid: string,
  bodyHash: string,
  issue: number,
  now: number,
): Promise<void> {
  await env.DB.prepare(
    "INSERT OR REPLACE INTO reports (rid, body_hash, issue, at, reply_hash) VALUES (?1, ?2, ?3, ?4, ?5)",
  )
    .bind(rid, bodyHash, issue, now, null)
    .run();
}

/**
 * A reply from the app on the report's issue. The proof of work covers the
 * body as for a report; the key must hash to what came with the report.
 * Nothing about the sender is kept, only how many replies the report had
 * today.
 */
async function receiveReply(rid: string, request: Request, env: Env, github: GitHub, now: number): Promise<Response> {
  if (!request.headers.get("content-type")?.startsWith("application/json")) return reply(415, { error: "json" });
  const raw = await readBody(request, 16 * 1024);
  if (raw === null) return reply(413, { error: "size" });
  if (!(await verify(request.headers.get("x-proof"), hex(await sha256(raw)), Number(env.POW_BITS), now))) {
    return reply(403, { error: "proof" });
  }
  let json: { key?: unknown; text?: unknown };
  try {
    json = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(raw)) as typeof json;
  } catch {
    return reply(400, { error: "json" });
  }
  if (typeof json.key !== "string" || !/^[0-9a-f]{64}$/.test(json.key)) return reply(400, { error: "key" });
  if (typeof json.text !== "string") return reply(400, { error: "text" });
  const text = json.text.trim();
  if (text.length === 0 || Array.from(text).length > MAX_REPLY) return reply(400, { error: "text" });

  // The app asks the person to try again later.
  if (isPaused(env)) return reply(503, { error: "paused" });

  const row = await env.DB.prepare("SELECT issue, reply_hash FROM reports WHERE rid = ?1")
    .bind(rid)
    .first<{ issue: number; reply_hash: string | null }>();
  // The same answer for an unknown report and a wrong key: no telling which reports exist.
  if (!row?.reply_hash || row.reply_hash !== hex(await sha256(json.key))) return reply(404, { error: "unknown" });

  // The app tries the service's other address when an answer takes too long:
  // the same reply again is answered with the comment it already became.
  const textHash = hex(await sha256(text));
  for (let waits = 0; !(await claimReply(env, rid, textHash, now)); waits++) {
    const last = await env.DB.prepare("SELECT last_comment FROM reports WHERE rid = ?1 AND last_reply = ?2")
      .bind(rid, textHash)
      .first<{ last_comment: number | null }>();
    if (last?.last_comment) return reply(200, { comment: last.last_comment });
    if (waits >= SAME_WAITS) return reply(503, { error: "busy" });
    await new Promise((resolve) => setTimeout(resolve, SAME_WAIT_MS));
  }

  const day = dayOf(now);
  const reserved = await env.DB.prepare(
    "INSERT INTO replies (rid, day, count) VALUES (?1, ?2, 1) ON CONFLICT (rid, day) DO UPDATE SET count = count + 1 WHERE count < ?3",
  )
    .bind(rid, day, REPLIES_DAILY)
    .run();
  if (reserved.meta.changes !== 1) {
    await releaseReply(env, rid, textHash, now);
    return reply(429, { error: "limit" });
  }
  let comment: number;
  try {
    comment = await github.createComment(row.issue, replyBody(rid, text));
  } catch (e) {
    await releaseReply(env, rid, textHash, now);
    await env.DB.prepare("UPDATE replies SET count = MAX(count - 1, 0) WHERE rid = ?1 AND day = ?2")
      .bind(rid, day)
      .run()
      .catch(() => {});
    console.error("reply failed", e instanceof Error ? e.message : "unknown");
    return reply(503, { error: "busy" });
  }
  // It's posted, so the answer is yes even if this note fails.
  await env.DB.prepare("UPDATE reports SET last_comment = ?3 WHERE rid = ?1 AND last_reply = ?2")
    .bind(rid, textHash, comment)
    .run()
    .catch(() => {});
  return reply(200, { comment });
}

/** Marks a reply as the one being posted. False when the same one was posted, or is being posted, just now. */
async function claimReply(env: Env, rid: string, hash: string, now: number): Promise<boolean> {
  const claimed = await env.DB.prepare(
    `UPDATE reports SET last_reply = ?2, last_reply_at = ?3, last_comment = NULL
     WHERE rid = ?1 AND NOT (
       last_reply IS ?2 AND last_reply_at > ?3 - CASE WHEN last_comment IS NULL THEN ?4 ELSE ?5 END
     )`,
  )
    .bind(rid, hash, now, REPLY_POSTING, SAME_REPLY)
    .run();
  return claimed.meta.changes === 1;
}

/**
 * The reply wasn't posted: the same one may be sent again. Gives up only the claim taken at
 * `at`, not one that a newer request took over after `REPLY_POSTING`.
 */
async function releaseReply(env: Env, rid: string, hash: string, at: number): Promise<void> {
  await env.DB.prepare(
    "UPDATE reports SET last_reply = NULL, last_reply_at = NULL WHERE rid = ?1 AND last_reply = ?2 AND last_reply_at = ?3 AND last_comment IS NULL",
  )
    .bind(rid, hash, at)
    .run()
    .catch(() => {});
}

async function lookup(rid: string, env: Env): Promise<Response> {
  const known = await env.DB.prepare("SELECT issue, reply_hash FROM reports WHERE rid = ?1")
    .bind(rid)
    .first<{ issue: number; reply_hash: string | null }>();
  if (known) return filed(env, { issue: known.issue, reply: known.reply_hash !== null });
  if (await env.DB.prepare("SELECT 1 FROM queue WHERE rid = ?1").bind(rid).first()) {
    return reply(202, { queued: true });
  }
  return reply(404, { error: "unknown" });
}

/**
 * Every 15 minutes: files what's waiting, trying deferred rows last and
 * dropping one GitHub keeps refusing.
 * Stops for a shared outage or quota, then forgets what's past keeping.
 * While the service is paused it only forgets.
 */
export async function sweep(env: Env, github: GitHub, now: number): Promise<void> {
  if (!isPaused(env)) await fileWaiting(env, github, now);
  const today = dayOf(now);
  await env.DB.batch([
    env.DB.prepare("DELETE FROM queue WHERE at < ?1").bind(now - QUEUE_DAYS * DAY),
    env.DB.prepare("DELETE FROM reports WHERE at < ?1").bind(now - KEEP_DAYS * DAY),
    env.DB.prepare("DELETE FROM sigs WHERE at < ?1").bind(now - KEEP_DAYS * DAY),
    env.DB.prepare("DELETE FROM filing WHERE at < ?1").bind(now - DAY),
    env.DB.prepare("DELETE FROM salts WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM senders WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM day_networks WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM day_details WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM replies WHERE day <> ?1").bind(today),
    env.DB.prepare("DELETE FROM days WHERE day < ?1").bind(dayOf(now - 30 * DAY)),
    ...sweepUsage(env, now),
  ]);
}

async function fileWaiting(env: Env, github: GitHub, now: number): Promise<void> {
  const waiting = await env.DB.prepare("SELECT rid, payload, tries FROM queue ORDER BY tries, at, rid LIMIT 20").all<{
    rid: string;
    payload: string;
    tries: number;
  }>();
  const drop = (rid: string) => env.DB.prepare("DELETE FROM queue WHERE rid = ?1").bind(rid).run();
  for (const row of waiting.results) {
    // Filed by an earlier sweep that couldn't clear it from the queue.
    if (await env.DB.prepare("SELECT 1 FROM reports WHERE rid = ?1").bind(row.rid).first()) {
      await drop(row.rid);
      continue;
    }
    let payload: unknown;
    try {
      payload = JSON.parse(row.payload);
    } catch {
      payload = null;
    }
    const report = parse(payload);
    if (typeof report === "string") {
      await drop(row.rid);
      continue;
    }
    const most = shared(Number(env.DAILY_ISSUES));
    const done = await file(report, hex(await sha256(report.body)), env, github, now, most, report.rid);
    if (done === undefined || done === "stop") break;
    if (done === "defer") {
      if (row.tries + 1 >= MAX_TRIES) await drop(row.rid);
      else await env.DB.prepare("UPDATE queue SET tries = tries + 1 WHERE rid = ?1").bind(row.rid).run();
      continue;
    }
    await drop(row.rid);
  }
}

/**
 * Once an hour (one sweep in four): asks GitHub for the stars, and writes them
 * only when they pass another hundred. When GitHub can't say, the last ones stay.
 */
export async function countStars(env: Env, github: GitHub, now: number): Promise<void> {
  if (Math.floor(now / 900) % 4 !== 0) return;
  let stars: number;
  try {
    stars = await github.stars();
  } catch (e) {
    console.warn("stars", e instanceof GitHubError ? e.status : "failed");
    return;
  }
  if (!Number.isSafeInteger(stars) || stars < 0) return;
  await env.DB.prepare(
    "INSERT INTO stars (id, count) VALUES (1, ?1) ON CONFLICT (id) DO UPDATE SET count = ?1 WHERE count <> ?1",
  )
    .bind(stars - (stars % 100))
    .run();
}

function dayOf(secs: number): string {
  return new Date(secs * 1000).toISOString().slice(0, 10);
}

/** `reply: false` only when there's none, so an older app reads the answer it knows. */
function filed(env: Env, { issue, reply: canReply }: Filed): Response {
  const url = `https://github.com/${env.REPO}/issues/${issue}`;
  return reply(200, canReply ? { issue, url } : { issue, url, reply: false });
}

function reply(status: number, body: unknown, cache = "no-store"): Response {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": cache },
  });
}
