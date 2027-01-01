// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import { env } from "cloudflare:test";
import { beforeEach, describe, expect, it } from "vitest";

import { GitHubError, type GitHub, appJwt, pkcs8 } from "../src/github";
import { type Env, countStars, handle, sweep } from "../src/index";
import { hex, leadingZeros, sha256, solve, verify } from "../src/pow";
import { crashDetails, crashVersion, issueBody, merge, parse, repeatCrashBody, replyBody, title, titleText } from "../src/report";

const NOW = 1_795_000_000;
const BITS = Number(env.POW_BITS);

class FakeGitHub implements GitHub {
  issues: { number: number; title: string; body: string; labels: string[]; state: "open" | "closed" }[] = [];
  comments = new Map<number, { issue: number; body: string }>();
  down = false;
  delayMs = 0;

  async createIssue(title: string, body: string, labels: string[]): Promise<number> {
    if (this.delayMs > 0) await new Promise((r) => setTimeout(r, this.delayMs));
    if (this.down) throw new GitHubError(503);
    const number = 100 + this.issues.length;
    this.issues.push({ number, title, body, labels, state: "open" });
    return number;
  }
  async issueState(issue: number): Promise<"open" | "closed" | "gone"> {
    if (this.down) throw new GitHubError(503);
    return this.issues.find((i) => i.number === issue)?.state ?? "gone";
  }
  async createComment(issue: number, body: string): Promise<number> {
    if (this.delayMs > 0) await new Promise((r) => setTimeout(r, this.delayMs));
    if (this.down) throw new GitHubError(503);
    const id = 9000 + this.comments.size;
    this.comments.set(id, { issue, body });
    return id;
  }
  starred = 10_544;
  async stars(): Promise<number> {
    if (this.down) throw new GitHubError(503);
    return this.starred;
  }
  async updateComment(comment: number, body: string): Promise<void> {
    if (this.down) throw new GitHubError(503);
    const c = this.comments.get(comment);
    if (!c) throw new GitHubError(404);
    c.body = body;
  }
}

let rids = 0;
function report(over: Record<string, unknown> = {}): Record<string, unknown> {
  rids += 1;
  return {
    schema: 1,
    rid: `rid${String(rids).padStart(16, "0")}`,
    kind: "person",
    area: "connection",
    summary: "The phone drops off every few minutes",
    versions: ["0.1.6"],
    platforms: ["windows", "android"],
    body: `NectarLink problem report (format 1, id ${rids})\nArea: Connection\n`,
    ...over,
  };
}

async function post(
  github: GitHub,
  value: unknown,
  opts: { ip?: string; proof?: string | null; now?: number; to?: Env } = {},
): Promise<Response> {
  const text = JSON.stringify(value);
  const now = opts.now ?? NOW;
  const proof =
    opts.proof === undefined ? await solve(hex(await sha256(text)), BITS, now) : opts.proof;
  const headers: Record<string, string> = {
    "content-type": "application/json",
    "cf-connecting-ip": opts.ip ?? "198.51.100.7",
  };
  if (proof !== null) headers["x-proof"] = proof;
  return handle(new Request("https://r.example/v1/report", { method: "POST", headers, body: text }), opts.to ?? env, github, now);
}

async function get(github: GitHub, rid: string): Promise<Response> {
  return handle(new Request(`https://r.example/v1/report/${rid}`), env, github, NOW);
}

beforeEach(async () => {
  for (const t of ["reports", "sigs", "queue", "filing", "salts", "senders", "day_networks", "day_details", "days", "replies"]) {
    await env.DB.prepare(`DELETE FROM ${t}`).run();
  }
});

describe("proof of work", () => {
  it("counts leading zero bits", () => {
    expect(leadingZeros(Uint8Array.from([0, 0, 0x0f]))).toBe(20);
    expect(leadingZeros(Uint8Array.from([0x80]))).toBe(0);
    expect(leadingZeros(Uint8Array.from([0, 1]))).toBe(15);
  });

  it("is bound to the body and the time", async () => {
    const proof = await solve("aa", BITS, NOW);
    expect(await verify(proof, "aa", BITS, NOW)).toBe(true);
    expect(await verify(proof, "aa", BITS, NOW + 601)).toBe(false);
    expect(await verify("12.x", "aa", BITS, NOW)).toBe(false);
    expect(await verify(null, "aa", BITS, NOW)).toBe(false);
  });

  it("matches the app's test vector", async () => {
    // core/nectarlink-core/src/diag/send.rs, proof_matches_the_worker
    expect(hex(await sha256("abc|1795000000|0"))).toBe(
      "096f166aa433a9b7c070d18c9b70d8727ffbcf0d9f0b81f4ae94221aeefe2a89",
    );
  });

  it("is checked before anything is stored or sent", async () => {
    const github = new FakeGitHub();
    const value = report();
    const hash = hex(await sha256(JSON.stringify(value)));
    let wrong = 0;
    while (await verify(`${NOW}.${wrong}`, hash, BITS, NOW)) wrong++;
    for (const proof of [null, `${NOW}.${wrong}`, `${NOW - 601}.0`, "x"]) {
      expect((await post(github, value, { proof })).status).toBe(403);
    }
    expect(github.issues).toHaveLength(0);
    const stored = await env.DB.prepare("SELECT COUNT(*) AS n FROM senders").first<{ n: number }>();
    expect(stored?.n).toBe(0);
  });
});

describe("reports", () => {
  it("files a new issue with a fixed title, labels and a fenced body", async () => {
    const github = new FakeGitHub();
    const res = await post(github, report({ reply_hash: hex(await sha256(KEY)) }));
    expect(res.status).toBe(200);
    expect(await res.json()).toEqual({ issue: 100, url: "https://github.com/offhive/nectarlink/issues/100" });
    const [issue] = github.issues;
    expect(issue.title).toBe("[Connection] The phone drops off every few minutes");
    expect(issue.labels).toEqual(["from-app", "needs-triage", "area:connection"]);
    expect(issue.body).toContain("```text\nNectarLink problem report");
  });

  it("rejects what doesn't match the schema", async () => {
    const github = new FakeGitHub();
    for (const bad of [
      { area: "everything" },
      { area: "constructor" },
      { area: "toString" },
      { area: "__proto__" },
      { schema: 9 },
      { rid: "UPPER-case-rid-0000" },
      { versions: ["1.0"] },
      { platforms: ["amiga"] },
      { kind: "crash" },
      { sig: "zzzzzzzzzzzz" },
      { body: "" },
      { body: "x".repeat(61 * 1024) },
      // Its code fence would make the issue longer than GitHub takes.
      { body: "`".repeat(59 * 1024) },
      { body: "<!--".repeat(15 * 1024) },
    ]) {
      const res = await post(github, report(bad));
      expect(res.status, Object.keys(bad).join()).toBe(400);
    }
    expect(github.issues).toHaveLength(0);
  });

  it("rejects bodies that are too big or not JSON", async () => {
    const github = new FakeGitHub();
    const big = await handle(
      new Request("https://r.example/v1/report", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: "x".repeat(65 * 1024),
      }),
      env,
      github,
      NOW,
    );
    expect(big.status).toBe(413);
    const text = await handle(
      new Request("https://r.example/v1/report", { method: "POST", body: "{}" }),
      env,
      github,
      NOW,
    );
    expect(text.status).toBe(415);
  });

  it("stops reading a body that doesn't say its length", async () => {
    const github = new FakeGitHub();
    for (const [path, max] of [
      ["/v1/report", 64],
      ["/v1/report/rid0000000000000/reply", 16],
      ["/v1/ping", 8],
    ] as const) {
      let sent = 0;
      const body = new ReadableStream<Uint8Array>({
        pull(controller) {
          sent += 1;
          if (sent > 1000) controller.close();
          else controller.enqueue(new Uint8Array(1024));
        },
      });
      const request = new Request(`https://r.example${path}`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body,
      });
      expect((await handle(request, env, github, NOW)).status, path).toBe(413);
      expect(sent, path).toBeLessThan(max + 10);
    }
  });

  it("files a resend once", async () => {
    const github = new FakeGitHub();
    const value = report();
    expect((await post(github, value)).status).toBe(200);
    const again = await post(github, value);
    expect(await again.json()).toMatchObject({ issue: 100 });
    expect(github.issues).toHaveLength(1);
  });

  it("files a report once when it comes over both addresses at the same time", async () => {
    const github = new FakeGitHub();
    const value = report();
    // The second comes while the first is still waiting for GitHub.
    github.delayMs = 300;
    const both = await Promise.all([1, 2].map(() => post(github, value)));
    expect(both.map((r) => r.status)).toEqual([200, 200]);
    expect(await both[0].json()).toEqual(await both[1].json());
    expect(github.issues).toHaveLength(1);
    // It counts once for the sender too.
    const sent = await env.DB.prepare("SELECT count FROM senders").first<{ count: number }>();
    expect(sent?.count).toBe(1);
  });

  it("takes a report again at once when it was neither filed nor queued", async () => {
    const github = new FakeGitHub();
    const value = report();
    const off = { ...env, SENDER_DAILY: "0" };
    expect((await post(github, value, { to: off })).status).toBe(429);
    expect((await post(github, value)).status).toBe(200);
    expect(github.issues).toHaveLength(1);
  });

  it("does not release another request's reclaimed filing claim", async () => {
    let releaseFirst!: () => void;
    let releaseSecond!: () => void;
    let firstInFlight!: () => void;
    let secondInFlight!: () => void;
    const firstReady = new Promise<void>((r) => {
      firstInFlight = r;
    });
    const secondReady = new Promise<void>((r) => {
      secondInFlight = r;
    });
    let calls = 0;
    const github = new FakeGitHub();
    const baseCreate = github.createIssue.bind(github);
    github.createIssue = async (t, b, l) => {
      calls += 1;
      if (calls === 1) {
        firstInFlight();
        await new Promise<void>((r) => {
          releaseFirst = r;
        });
        throw new GitHubError(503);
      }
      secondInFlight();
      await new Promise<void>((r) => {
        releaseSecond = r;
      });
      return baseCreate(t, b, l);
    };
    const failingEnv: Env = {
      ...env,
      DB: {
        prepare: (query: string) => {
          if (query.startsWith("INSERT INTO queue")) {
            throw new Error("queue write failed");
          }
          return env.DB.prepare(query);
        },
        batch: (statements: D1PreparedStatement[]) => env.DB.batch(statements),
      } as D1Database,
    };
    const value = report();
    // Request 1 claims `rid` at NOW and hangs on GitHub.
    const first = post(github, value, { now: NOW, to: failingEnv }).catch(() => null);
    await firstReady;
    // Past REPORT_FILING (60 s), Request 2 reclaims `rid` and begins filing.
    const second = post(github, value, { now: NOW + 65 });
    await secondReady;
    // Request 1 fails; its `finally` block must not delete Request 2's claim.
    releaseFirst();
    await first;
    const row = await env.DB.prepare("SELECT at FROM filing WHERE rid = ?1").bind(value.rid).first<{ at: number }>();
    expect(row?.at).toBe(NOW + 65);
    // Request 3 arriving while Request 2 is in flight waits for Request 2 and
    // gets the same single issue instead of filing a duplicate.
    const third = post(github, value, { now: NOW + 65 });
    await new Promise((r) => setTimeout(r, 30));
    releaseSecond();
    const [res2, res3] = await Promise.all([second, third]);
    expect(res2.status).toBe(200);
    expect(res3.status).toBe(200);
    expect(await res2.json()).toEqual(await res3.json());
    expect(github.issues).toHaveLength(1);
  });

  it.each([
    { how: "filed", down: false, status: 200, issues: 1, queued: 0 },
    { how: "queued", down: true, status: 202, issues: 0, queued: 1 },
  ])("takes a report once when the first request has it $how just before the second claims it", async (first) => {
    const github = new FakeGitHub();
    let inFlight!: () => void;
    let finish!: () => void;
    const started = new Promise<void>((r) => {
      inFlight = r;
    });
    const held = new Promise<void>((r) => {
      finish = r;
    });
    const create = github.createIssue.bind(github);
    github.createIssue = async (t, b, l) => {
      inFlight();
      await held;
      return create(t, b, l);
    };
    const value = report();
    // Request 1 claims the report at NOW and waits for GitHub for over a minute.
    const one = post(github, value);
    await started;
    // Request 2 has looked and found nothing; request 1 finishes just before it claims.
    const late: Env = {
      ...env,
      DB: {
        prepare: (query: string) => {
          if (!query.startsWith("INSERT INTO filing")) return env.DB.prepare(query);
          return {
            bind: (...values: unknown[]) => ({
              run: async () => {
                github.down = first.down;
                finish();
                expect((await one).status).toBe(first.status);
                github.down = false;
                return env.DB.prepare(query)
                  .bind(...values)
                  .run();
              },
            }),
          };
        },
        batch: (statements: D1PreparedStatement[]) => env.DB.batch(statements),
      } as unknown as D1Database,
    };
    const two = await post(github, value, { now: NOW + 65, to: late });
    expect(two.status).toBe(first.status);
    expect(await two.json()).toEqual(await (await one).json());
    expect(github.issues).toHaveLength(first.issues);
    const queued = await env.DB.prepare("SELECT COUNT(*) AS n FROM queue").first<{ n: number }>();
    expect(queued?.n).toBe(first.queued);
    const sent = await env.DB.prepare("SELECT count FROM senders").first<{ count: number }>();
    expect(sent?.count).toBe(1);
  });

  it("counts simultaneous reports against the same daily allowance", async () => {
    const github = new FakeGitHub();
    const results = await Promise.all(Array.from({ length: 7 }, () => post(github, report())));
    expect(results.filter((res) => res.status === 429)).toHaveLength(2);
    expect(github.issues).toHaveLength(5);
  });

  it("limits each sender per day without keeping the address", async () => {
    const github = new FakeGitHub();
    for (let i = 0; i < 5; i++) expect((await post(github, report())).status).toBe(200);
    expect((await post(github, report())).status).toBe(429);
    expect((await post(github, report(), { ip: "203.0.113.9" })).status).toBe(200);
    const rows = await env.DB.prepare("SELECT hash FROM senders").all<{ hash: string }>();
    for (const row of rows.results) expect(row.hash).toMatch(/^[0-9a-f]{64}$/);
    const dump = JSON.stringify((await env.DB.prepare("SELECT * FROM senders").all()).results);
    expect(dump).not.toContain("198.51.100.7");
  });

  it("counts the addresses of one IPv6 network as one sender", async () => {
    const github = new FakeGitHub();
    for (let i = 0; i < 5; i++) {
      expect((await post(github, report(), { ip: `2001:db8:0:7:${i}::1` })).status).toBe(200);
    }
    expect((await post(github, report(), { ip: "2001:db8::7:ffff:1:2:3" })).status).toBe(429);
    expect((await post(github, report(), { ip: "2001:db8:0:8::1" })).status).toBe(200);
  });

  it("limits a wider IPv6 network too, and has the app try again later", async () => {
    const github = new FakeGitHub();
    for (let i = 0; i < 15; i++) {
      expect((await post(github, report(), { ip: `2001:db8:1:${i}::1` })).status).toBe(200);
    }
    const kept = report();
    expect((await post(github, kept, { ip: "2001:db8:1:ff::1" })).status).toBe(503);
    // It used up nothing of the sender's own, and may come again at once.
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM senders").first<{ n: number }>())?.n).toBe(15);
    expect(await env.DB.prepare("SELECT 1 FROM filing WHERE rid = ?1").bind(kept.rid).first()).toBeNull();
    expect((await post(github, report(), { ip: "2001:db8:2:1::1" })).status).toBe(200);
    expect((await post(github, kept, { ip: "2001:db8:1:ff::1", now: NOW + 86_400 })).status).toBe(200);
  });

  it("gives an IPv4 network more, as thousands can share it", async () => {
    const github = new FakeGitHub();
    for (let i = 0; i < 40; i++) {
      expect((await post(github, report(), { ip: `198.51.100.${i}` })).status).toBe(200);
    }
    expect((await post(github, report(), { ip: "198.51.100.200" })).status).toBe(503);
    expect((await post(github, report(), { ip: "198.51.101.1" })).status).toBe(200);
  });

  it.each([
    { kind: "IPv6", ip: (i: number) => `2001:db8:1:${i}::1`, places: 10, other: "2001:db8:2::1" },
    { kind: "IPv4", ip: (i: number) => `198.51.100.${i}`, places: 25, other: "203.0.113.9" },
  ])("lets one $kind network have $places places in the queue a day", async ({ ip, places, other }) => {
    const github = new FakeGitHub();
    github.down = true;
    for (let i = 0; i < places; i++) expect((await post(github, report(), { ip: ip(i) })).status).toBe(202);
    expect((await post(github, report(), { ip: ip(places) })).status).toBe(503);
    expect((await post(github, report(), { ip: other })).status).toBe(202);
    const queued = await env.DB.prepare("SELECT COUNT(*) AS n FROM queue").first<{ n: number }>();
    expect(queued?.n).toBe(places + 1);
  });

  it("keeps only hashes of networks, never in the queue, and forgets them the next day", async () => {
    const github = new FakeGitHub();
    github.down = true;
    await post(github, report(), { ip: "2001:db8:1:7::1" });
    const rows = (await env.DB.prepare("SELECT * FROM day_networks").all<{ hash: string }>()).results;
    expect(rows).toEqual([{ day: new Date(NOW * 1000).toISOString().slice(0, 10), hash: expect.stringMatching(/^[0-9a-f]{64}$/), reports: 1, waiting: 1 }]);
    const queue = JSON.stringify((await env.DB.prepare("SELECT * FROM queue").all()).results);
    expect(queue).not.toContain(rows[0].hash);
    expect(queue).not.toContain("2001:db8");
    await sweep(env, github, NOW + 86_400);
    for (const t of ["day_networks", "day_details", "senders", "salts"]) {
      expect(await env.DB.prepare(`SELECT 1 FROM ${t}`).first(), t).toBeNull();
    }
  });

  it("files and queues nothing while it's paused, and has the app keep its report", async () => {
    const github = new FakeGitHub();
    const paused = { ...env, PAUSED: "1" };
    const before = report();
    await post(github, before);
    github.down = true;
    const waiting = report();
    await post(github, waiting);
    github.down = false;

    const value = report();
    expect((await post(github, value, { to: paused })).status).toBe(503);
    await sweep(paused, github, NOW + 900);
    expect(github.issues).toHaveLength(1);
    expect((await env.DB.prepare("SELECT rid FROM queue").all()).results).toEqual([{ rid: waiting.rid }]);
    // It costs the sender nothing, and what was filed before is still found.
    expect((await env.DB.prepare("SELECT count FROM senders").first<{ count: number }>())?.count).toBe(2);
    expect(await (await post(github, before, { to: paused })).json()).toMatchObject({ issue: 100 });

    await sweep(env, github, NOW + 1800);
    expect((await post(github, value, { to: { ...env, PAUSED: "0" } })).status).toBe(200);
    expect(github.issues).toHaveLength(3);
  });

  it("keeps part of the day's issues for senders with no report yet today", async () => {
    const github = new FakeGitHub();
    const ten = { ...env, DAILY_ISSUES: "10" };
    // Two senders use the eight anyone may have.
    for (let i = 0; i < 8; i++) {
      const res = await post(github, report(), { ip: i < 4 ? "a" : "b", to: ten });
      expect(res.status).toBe(200);
    }
    expect((await post(github, report(), { ip: "a", to: ten })).status).toBe(202);
    // What waits doesn't take the rest either.
    await sweep(ten, github, NOW + 60);
    expect(github.issues).toHaveLength(8);
    expect((await post(github, report(), { ip: "c", to: ten })).status).toBe(200);
    expect((await post(github, report(), { ip: "d", to: ten })).status).toBe(200);
    expect((await post(github, report(), { ip: "e", to: ten })).status).toBe(202);
  });

  it("waits in the queue past the day's limit", async () => {
    const github = new FakeGitHub();
    const limited = { ...env, DAILY_ISSUES: "1" };
    const send = async (v: unknown, ip: string) => {
      const text = JSON.stringify(v);
      const proof = await solve(hex(await sha256(text)), BITS, NOW);
      return handle(
        new Request("https://r.example/v1/report", {
          method: "POST",
          headers: { "content-type": "application/json", "x-proof": proof, "cf-connecting-ip": ip },
          body: text,
        }),
        limited,
        github,
        NOW,
      );
    };
    expect((await send(report(), "a")).status).toBe(200);
    const second = report();
    const res = await send(second, "b");
    expect(res.status).toBe(202);
    expect((await get(github, second.rid as string)).status).toBe(202);
    await sweep(limited, github, NOW + 86_400);
    expect(github.issues).toHaveLength(2);
    expect(await (await get(github, second.rid as string)).json()).toMatchObject({ issue: 101 });
  });

  it("enforces the daily issue limit across concurrent reports and releases quota on failure", async () => {
    const github = new FakeGitHub();
    const limited = { ...env, DAILY_ISSUES: "1" };
    const makeReq = async (v: unknown, ip: string) => {
      const text = JSON.stringify(v);
      const proof = await solve(hex(await sha256(text)), BITS, NOW);
      return new Request("https://r.example/v1/report", {
        method: "POST",
        headers: { "content-type": "application/json", "x-proof": proof, "cf-connecting-ip": ip },
        body: text,
      });
    };

    // A failed GitHub call must not consume today's single issue slot.
    github.down = true;
    expect((await handle(await makeReq(report(), "a"), limited, github, NOW)).status).toBe(202);
    const afterFail = await env.DB.prepare("SELECT issues FROM days").first<{ issues: number }>();
    expect(afterFail?.issues).toBe(0);

    // Three concurrent reports with DAILY_ISSUES=1 must file only one and queue the rest.
    github.down = false;
    github.delayMs = 10;
    const reqs = await Promise.all([makeReq(report(), "b"), makeReq(report(), "c"), makeReq(report(), "d")]);
    const responses = await Promise.all(reqs.map((req) => handle(req, limited, github, NOW)));
    expect(responses.map((r) => r.status).sort((a, b) => a - b)).toEqual([200, 202, 202]);
    expect(github.issues).toHaveLength(1);
  });
});

describe("crashes", () => {
  it("counts a known crash on its open issue with one tally comment", async () => {
    const github = new FakeGitHub();
    const crash = (v: string, p: string) =>
      report({ kind: "crash", sig: "b3af6c6e31db", summary: "", versions: [v], platforms: [p] });
    expect(await (await post(github, crash("0.1.6", "windows"))).json()).toMatchObject({ issue: 100 });
    expect(github.issues[0].title).toBe("[Connection] Crash b3af6c6e31db");
    expect(github.issues[0].labels).toContain("crash");
    expect(await (await post(github, crash("0.1.6", "android"))).json()).toMatchObject({ issue: 100 });
    expect(await (await post(github, crash("0.1.7", "android"))).json()).toMatchObject({ issue: 100 });
    expect(github.issues).toHaveLength(1);
    expect(github.comments.size).toBe(1);
    const tally = [...github.comments.values()][0].body;
    expect(tally).toContain("**3** times");
    expect(tally).toContain("0.1.6, 0.1.7");
    expect(tally).toContain("windows, android");
  });

  it("counts an iPhone as a platform of its own", async () => {
    const github = new FakeGitHub();
    const crash = (p: string[]) => report({ kind: "crash", sig: "b3af6c6e31db", summary: "", platforms: p });
    expect((await post(github, crash(["ios", "windows"]))).status).toBeLessThan(300);
    await post(github, crash(["android"]));
    expect([...github.comments.values()][0].body).toContain("ios, windows, android");
    expect((await post(github, report({ platforms: ["iphone"] }))).status).toBe(400);
  });

  it("opens a new issue once the old one is closed", async () => {
    const github = new FakeGitHub();
    const crash = () => report({ kind: "crash", sig: "b3af6c6e31db", summary: "" });
    await post(github, crash());
    github.issues[0].state = "closed";
    expect(await (await post(github, crash())).json()).toMatchObject({ issue: 101 });
  });

  it("gives a person's report its own issue even with a known crash", async () => {
    const github = new FakeGitHub();
    await post(github, report({ kind: "crash", sig: "b3af6c6e31db", summary: "" }));
    const res = await post(github, report({ sig: "b3af6c6e31db" }));
    expect(await res.json()).toMatchObject({ issue: 101 });
  });

  it("posts a repeat crash's stack details when an open issue lacks them, deduped by stack (#1259)", async () => {
    const github = new FakeGitHub();
    const sig = "44cab6bcc121";
    const oldBody = [
      "NectarLink problem report (format 1, id old1)",
      "## Crashes on the pc",
      "",
      `- ${sig} native at ntdll.dll+0: exception c0000005 (version 0.1.6, 2026-12-05 18:50 UTC)`,
    ].join("\n");
    const stackABody = (id: string, ver: string) =>
      [
        `NectarLink problem report (format 1, id ${id})`,
        "## Crashes on the pc",
        "",
        `- ${sig} native at ntdll.dll+0x4a2b0: exception c0000005 (read null+0x18) (version ${ver}, 2026-12-08 18:50 UTC)`,
        "  - thread: main",
        "  - frames: ntdll.dll+0x4a2b0, nectarlink-desktop.exe+0x12345",
      ].join("\n");
    const stackBBody = [
      "NectarLink problem report (format 1, id n7b)",
      "## Crashes on the pc",
      "",
      `- ${sig} native at ntdll.dll+0x99990: exception c0000005 (write elsewhere) (version 0.1.7-nightly.7, 2026-12-09 10:00 UTC)`,
      "  - thread: nectarlink-core",
      "  - frames: ntdll.dll+0x99990, nectarlink-desktop.exe+0x54321",
    ].join("\n");

    // 1. Old build opens the issue without frames.
    await post(github, report({ kind: "crash", sig, summary: "", versions: ["0.1.6"], body: oldBody }));
    expect(github.issues).toHaveLength(1);
    expect(github.comments.size).toBe(0);

    // 2. Nightly repeat brings frames: tally comment + fenced detail comment.
    await post(
      github,
      report({ kind: "crash", sig, summary: "", versions: ["0.1.7-nightly.6"], body: stackABody("n6a", "0.1.7-nightly.6") }),
    );
    expect(github.issues).toHaveLength(1);
    expect(github.comments.size).toBe(2);
    const comments1 = [...github.comments.values()];
    expect(comments1[0].body).toContain("**2** times");
    expect(comments1[1].body).toContain("Another report of this crash arrived with new details:");
    expect(comments1[1].body).toContain("frames: ntdll.dll+0x4a2b0, nectarlink-desktop.exe+0x12345");

    // 3. Another repeat with the same stack only bumps the tally (no duplicate detail comment).
    await post(
      github,
      report({ kind: "crash", sig, summary: "", versions: ["0.1.7-nightly.7"], body: stackABody("n7a", "0.1.7-nightly.7") }),
    );
    expect(github.comments.size).toBe(2);
    expect([...github.comments.values()][0].body).toContain("**3** times");

    // 4. A different stack under the same signature, from someone else, posts one more detail comment.
    await post(
      github,
      report({ kind: "crash", sig, summary: "", versions: ["0.1.7-nightly.7"], body: stackBBody }),
      { ip: "203.0.113.4" },
    );
    expect(github.comments.size).toBe(3);
    expect([...github.comments.values()][2].body).toContain("frames: ntdll.dll+0x99990, nectarlink-desktop.exe+0x54321");

    // 5. Never stores report text in D1 (only 12-hex hashes).
    const row = await env.DB.prepare("SELECT detail_hashes FROM sigs WHERE sig = ?1")
      .bind(sig)
      .first<{ detail_hashes: string }>();
    const hashes = JSON.parse(row?.detail_hashes ?? "[]") as string[];
    expect(hashes).toHaveLength(2);
    for (const h of hashes) expect(h).toMatch(/^[0-9a-f]{12}$/);
    expect(row?.detail_hashes).not.toContain("ntdll");

    // 6. An issue opened with frames already does not duplicate those frames on a repeat.
    const sig2 = "90ae54591124";
    const body2 = (id: string) =>
      [
        `NectarLink problem report (format 1, id ${id})`,
        `- ${sig2} native at Qt6Core.dll+0x1ce68: exception c0000409 (version 0.1.7-nightly.7, 2026-12-12 01:00 UTC)`,
        "  - thread: main",
        "  - frames: Qt6Core.dll+0x1ce68, nectarlink-desktop.exe+0x5555",
      ].join("\n");
    await post(github, report({ kind: "crash", sig: sig2, summary: "", versions: ["0.1.7-nightly.7"], body: body2("a1") }), {
      ip: "203.0.113.10",
    });
    await post(github, report({ kind: "crash", sig: sig2, summary: "", versions: ["0.1.7-nightly.7"], body: body2("a2") }), {
      ip: "203.0.113.10",
    });
    const sig2Comments = [...github.comments.values()].filter((c) => c.issue === 101);
    expect(sig2Comments).toHaveLength(1);
    expect(sig2Comments[0].body).toContain("**2** times");
  });

  describe("details on an open crash issue", () => {
    const sig = "44cab6bcc121";
    const crash = (version: string, frame: number) =>
      report({
        kind: "crash",
        sig,
        summary: "",
        body: `- ${sig} native at ntdll.dll+0x1: exception c0000005 (version ${version}, 2026-12-08 18:50 UTC)\n  - frames: ntdll.dll+0x${frame}`,
      });
    const details = (github: FakeGitHub) =>
      [...github.comments.values()].filter((c) => c.body.startsWith("Another report")).length;

    it("are taken once a day from a network, and for each version by itself", async () => {
      const github = new FakeGitHub();
      const from = async (net: number, version: string, frame: number) => {
        expect((await post(github, crash(version, frame), { ip: `10.0.${net}.1` })).status).toBe(200);
        return details(github);
      };
      // The issue itself has the first of 0.1.7.
      expect(await from(1, "0.1.7", 1)).toBe(0);
      expect(await from(1, "0.1.7", 2)).toBe(1);
      expect(await from(1, "0.1.7", 3)).toBe(1);
      expect(await from(2, "0.1.7", 33)).toBe(2);
      expect(await from(3, "0.1.7", 4)).toBe(2);
      // 0.1.7 has had its three; a new release still gets its own.
      expect(await from(4, "0.1.8", 5)).toBe(3);
      // All of them count.
      expect([...github.comments.values()][0].body).toContain("**6** times");
    });

    it("are five a day at most, and go on the next day", async () => {
      const github = new FakeGitHub();
      for (let i = 0; i < 8; i++) await post(github, crash(`0.1.${i}`, i), { ip: `10.0.${i}.1` });
      expect(details(github)).toBe(5);
      await post(github, crash("0.1.9", 9), { ip: "10.0.9.1", now: NOW + 86_400 });
      expect(details(github)).toBe(6);
    });

    it("don't use up a place when the comment fails", async () => {
      const github = new FakeGitHub();
      await post(github, crash("0.1.7", 1), { ip: "10.0.1.1" });
      const comment = github.createComment.bind(github);
      github.createComment = async (issue, body) => {
        if (body.startsWith("Another report")) throw new GitHubError(503);
        return comment(issue, body);
      };
      expect((await post(github, crash("0.1.7", 2), { ip: "10.0.2.1" })).status).toBe(202);
      expect(await env.DB.prepare("SELECT 1 FROM day_details").first()).toBeNull();
      github.createComment = comment;
      await sweep(env, github, NOW + 900);
      expect(details(github)).toBe(1);
    });

    it("count for the version that crashed", () => {
      expect(crashVersion(crash("0.1.8-nightly.4", 1).body as string, sig)).toBe("0.1.8-nightly.4");
      expect(crashVersion(crash("__proto__", 1).body as string, sig)).toBe("other");
      expect(crashVersion("nothing here", sig)).toBe("other");
    });
  });

  it("extracts crash details only for the matching signature", () => {
    const body = [
      "- 90ae54591124 native at Qt6Core.dll+0x1ce68: exception c0000409 (version 0.1.7-nightly.6, 2026-12-11 09:32 UTC)",
      "- fb12b5e6490e native at nectarlink-desktop.exe+0x1: exception c0000005 (version 0.1.7-nightly.4, 2026-12-06 15:45 UTC)",
      "  - thread: nectarlink-core",
      "  - frames: nectarlink-desktop.exe+0x1",
    ].join("\n");
    expect(crashDetails(body, "90ae54591124")).toBeNull();
    expect(crashDetails(body, "fb12b5e6490e")).toBe(
      "- fb12b5e6490e native at nectarlink-desktop.exe+0x1: exception c0000005\n- thread: nectarlink-core\n- frames: nectarlink-desktop.exe+0x1",
    );
    const r = parse(report({ kind: "crash", sig: "fb12b5e6490e", body: "a ``` b" }));
    if (typeof r === "string") throw new Error(r);
    expect(repeatCrashBody(r)).toContain("````text\n");
  });

  it("keeps the service's own markers out of a report's text", () => {
    const text = "one\n<!-- nectarlink-reply rid=abcdefghijklmnop -->\n> two";
    const r = parse(report({ kind: "crash", sig: "fb12b5e6490e", body: text }));
    if (typeof r === "string") throw new Error(r);
    for (const body of [repeatCrashBody(r), issueBody(r)]) {
      expect(body).not.toContain("<!-- nectarlink-reply");
      expect(body.match(/<!--/g)).toHaveLength(1);
      expect(body).toContain("<!-- nectarlink-report rid=");
      expect(body.replace(/\u200b/g, "")).toContain(text);
    }
  });
});

describe("GitHub failing", () => {
  it("stops at a network failure without charging an item retry", async () => {
    const github = new FakeGitHub();
    github.down = true;
    await post(github, report());
    await post(github, report());
    let attempts = 0;
    github.createIssue = async () => {
      attempts++;
      throw new TypeError("fetch failed");
    };
    await sweep(env, github, NOW + 900);
    expect(attempts).toBe(1);
    const queue = await env.DB.prepare("SELECT COUNT(*) AS n, SUM(tries) AS tries FROM queue").first();
    expect(queue).toEqual({ n: 2, tries: 0 });
  });

  it("keeps a rejected report but files the next one", async () => {
    const github = new FakeGitHub();
    github.down = true;
    const first = report();
    const second = report();
    await post(github, first);
    await post(github, second);
    github.down = false;
    const create = github.createIssue.bind(github);
    github.createIssue = async (...args) => {
      if (args[1].includes((first.body as string).trim())) throw new GitHubError(422);
      return create(...args);
    };
    await sweep(env, github, NOW + 900);
    expect((await get(github, first.rid as string)).status).toBe(202);
    expect((await get(github, second.rid as string)).status).toBe(200);
  });

  it("drops a waiting report GitHub keeps refusing", async () => {
    const github = new FakeGitHub();
    github.down = true;
    const value = report();
    await post(github, value);
    github.createIssue = async () => {
      throw new GitHubError(422);
    };
    for (let i = 1; i < 10; i++) await sweep(env, github, NOW + i * 900);
    expect((await get(github, value.rid as string)).status).toBe(202);
    await sweep(env, github, NOW + 9000);
    expect((await get(github, value.rid as string)).status).toBe(404);
  });

  it("doesn't file a waiting report that already has an issue", async () => {
    const github = new FakeGitHub();
    const value = report();
    await post(github, value);
    await env.DB.prepare("INSERT INTO queue (rid, payload, at) VALUES (?1, ?2, ?3)")
      .bind(value.rid, JSON.stringify(value), NOW)
      .run();
    await sweep(env, github, NOW + 900);
    expect(github.issues).toHaveLength(1);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM queue").first<{ n: number }>())?.n).toBe(0);
  });

  it("files a report once when its issue can't be noted", async () => {
    const github = new FakeGitHub();
    const failing = Object.create(env.DB, {
      prepare: { value: (sql: string) => env.DB.prepare(sql) },
      batch: { value: async () => Promise.reject(new Error("storage")) },
    }) as D1Database;
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    const res = await post(github, value, { to: { ...env, DB: failing } });
    expect(await res.json()).toMatchObject({ issue: 100, reply: false });
    await sweep(env, github, NOW + 900);
    expect(github.issues).toHaveLength(1);
  });

  it("queues the report and files it on the next sweep", async () => {
    const github = new FakeGitHub();
    github.down = true;
    const value = report();
    const res = await post(github, value);
    expect(res.status).toBe(202);
    expect(await res.json()).toEqual({ queued: true });
    expect((await post(github, value)).status).toBe(202);
    await sweep(env, github, NOW + 900);
    expect(github.issues).toHaveLength(0);
    github.down = false;
    await sweep(env, github, NOW + 1800);
    expect(github.issues).toHaveLength(1);
    expect((await get(github, value.rid as string)).status).toBe(200);
    const left = await env.DB.prepare("SELECT COUNT(*) AS n FROM queue").first<{ n: number }>();
    expect(left?.n).toBe(0);
  });

  it("drops what waited more than a week", async () => {
    const github = new FakeGitHub();
    github.down = true;
    const value = report();
    await post(github, value);
    await sweep(env, github, NOW + 8 * 86_400);
    expect((await get(github, value.rid as string)).status).toBe(404);
  });
});

describe("rendering", () => {
  it("fences the report longer than any backticks in it", () => {
    const r = parse(report({ body: "a ```` b\n```\n@someone #12 <b>x</b>" }));
    if (typeof r === "string") throw new Error(r);
    const body = issueBody(r);
    expect(body).toContain("`````text\n");
    expect(body.trimEnd().split("\n").at(-3)).toBe("`````");
  });

  it("keeps titles to plain short text", () => {
    expect(titleText("hi‮ @team #1 `x`\n<b>", 60)).toBe("hi team 1 x b");
    expect(titleText("word ".repeat(30), 20)).toBe("word word word word...");
    const r = parse(report({ summary: "" }));
    if (typeof r === "string") throw new Error(r);
    expect(title(r)).toBe("[Connection] Problem report");
  });

  it("merges lists newest last without repeats", () => {
    expect(merge(["a", "b"], ["b", "c"])).toEqual(["a", "b", "c"]);
  });
});

describe("the GitHub app key", () => {
  it("signs a token with a PKCS#1 key as GitHub hands it out", async () => {
    const pair = (await crypto.subtle.generateKey(
      { name: "RSASSA-PKCS1-v1_5", modulusLength: 2048, publicExponent: new Uint8Array([1, 0, 1]), hash: "SHA-256" },
      true,
      ["sign", "verify"],
    )) as CryptoKeyPair;
    const der = new Uint8Array((await crypto.subtle.exportKey("pkcs8", pair.privateKey)) as ArrayBuffer);
    // PKCS#8 wraps PKCS#1 in an OCTET STRING after a fixed 26-byte prefix for 2048-bit keys.
    const pkcs1 = der.slice(26);
    const pem = (label: string, bytes: Uint8Array) =>
      `-----BEGIN ${label}-----\n${btoa(String.fromCharCode(...bytes)).replace(/(.{64})/g, "$1\n")}\n-----END ${label}-----\n`;
    expect(pkcs8(pem("RSA PRIVATE KEY", pkcs1))).toEqual(der);
    expect(pkcs8(pem("PRIVATE KEY", der))).toEqual(der);

    const jwt = await appJwt("5845100", pem("RSA PRIVATE KEY", pkcs1), NOW);
    const [head, claims, sig] = jwt.split(".");
    const decode = (s: string) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
    expect(JSON.parse(new TextDecoder().decode(decode(claims)))).toEqual({ iat: NOW - 60, exp: NOW + 540, iss: "5845100" });
    const ok = await crypto.subtle.verify(
      "RSASSA-PKCS1-v1_5",
      pair.publicKey,
      decode(sig),
      new TextEncoder().encode(`${head}.${claims}`),
    );
    expect(ok).toBe(true);
  });
});

const KEY = "a".repeat(64);

async function sendReply(
  github: GitHub,
  rid: string,
  value: unknown,
  opts: { proof?: string | null; now?: number; to?: Env } = {},
): Promise<Response> {
  const text = JSON.stringify(value);
  const now = opts.now ?? NOW;
  const proof =
    opts.proof === undefined ? await solve(hex(await sha256(text)), BITS, now) : opts.proof;
  const headers: Record<string, string> = { "content-type": "application/json" };
  if (proof !== null) headers["x-proof"] = proof;
  return handle(
    new Request(`https://r.example/v1/report/${rid}/reply`, { method: "POST", headers, body: text }),
    opts.to ?? env,
    github,
    now,
  );
}

describe("replies from the app", () => {
  it("posts the reporter's answer on the issue with the key that came with the report", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    expect((await post(github, value)).status).toBe(200);
    const res = await sendReply(github, value.rid as string, { key: KEY, text: "Yes, every time I lock the phone." });
    expect(res.status).toBe(200);
    const [comment] = Array.from(github.comments.values());
    expect(comment.issue).toBe(100);
    expect(comment.body).toContain("> Yes, every time I lock the phone.");
    expect(comment.body).toContain(`<!-- nectarlink-reply rid=${value.rid} -->`);
  });

  it("refuses a wrong key, an unknown report, or one sent without a key, all alike", async () => {
    const github = new FakeGitHub();
    const withKey = report({ reply_hash: hex(await sha256(KEY)) });
    const withoutKey = report();
    await post(github, withKey);
    await post(github, withoutKey);
    for (const [rid, key] of [
      [withKey.rid, "b".repeat(64)],
      ["unknownrid000000000", KEY],
      [withoutKey.rid, KEY],
    ]) {
      expect((await sendReply(github, rid as string, { key, text: "hi" })).status).toBe(404);
    }
    expect(github.comments.size).toBe(0);
  });

  it("checks the proof, the key's shape and the text before anything else", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    const rid = value.rid as string;
    expect((await sendReply(github, rid, { key: KEY, text: "hi" }, { proof: null })).status).toBe(403);
    expect((await sendReply(github, rid, { key: "short", text: "hi" })).status).toBe(400);
    expect((await sendReply(github, rid, { key: KEY, text: "   " })).status).toBe(400);
    expect((await sendReply(github, rid, { key: KEY, text: "x".repeat(2001) })).status).toBe(400);
    expect(github.comments.size).toBe(0);
  });

  it("posts none while the service is paused", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    const answer = { key: KEY, text: "Yes." };
    expect((await sendReply(github, value.rid as string, answer, { to: { ...env, PAUSED: "1" } })).status).toBe(503);
    expect(github.comments.size).toBe(0);
    expect((await sendReply(github, value.rid as string, answer)).status).toBe(200);
  });

  it("takes ten replies a day on one report", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    for (let i = 0; i < 10; i++) {
      expect((await sendReply(github, value.rid as string, { key: KEY, text: `reply ${i}` })).status).toBe(200);
    }
    expect((await sendReply(github, value.rid as string, { key: KEY, text: "one more" })).status).toBe(429);
  });

  it("enforces the daily reply limit across concurrent requests and releases quota on failure", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    const rid = value.rid as string;

    // A failed GitHub call returns 503 and releases its reserved slot.
    github.down = true;
    expect((await sendReply(github, rid, { key: KEY, text: "will fail" })).status).toBe(503);
    const afterFail = await env.DB.prepare("SELECT count FROM replies WHERE rid = ?1")
      .bind(rid)
      .first<{ count: number }>();
    expect(afterFail?.count).toBe(0);

    // Nine replies succeed sequentially, leaving one slot for three concurrent replies.
    github.down = false;
    for (let i = 0; i < 9; i++) {
      expect((await sendReply(github, rid, { key: KEY, text: `reply ${i}` })).status).toBe(200);
    }
    github.delayMs = 10;
    const reqs = await Promise.all(
      [0, 1, 2].map(async (i) => {
        const text = JSON.stringify({ key: KEY, text: `concurrent ${i}` });
        const proof = await solve(hex(await sha256(text)), BITS, NOW);
        return new Request(`https://r.example/v1/report/${rid}/reply`, {
          method: "POST",
          headers: { "content-type": "application/json", "x-proof": proof },
          body: text,
        });
      }),
    );
    const responses = await Promise.all(reqs.map((req) => handle(req, env, github, NOW)));
    expect(responses.map((r) => r.status).sort((a, b) => a - b)).toEqual([200, 429, 429]);
    expect(github.comments.size).toBe(10);
  });

  it("counts a repeat without adding another reply key", async () => {
    const github = new FakeGitHub();
    const first = report({ kind: "crash", sig: "abcdef012345" });
    await post(github, first);
    const again = report({ kind: "crash", sig: "abcdef012345", reply_hash: hex(await sha256(KEY)) });
    const counted = await post(github, again);
    expect(counted.status).toBe(200);
    // The app is told, so it doesn't offer a reply; asked again, too.
    expect(await counted.json()).toMatchObject({ issue: 100, reply: false });
    expect(await (await post(github, again)).json()).toMatchObject({ issue: 100, reply: false });
    expect(await (await get(github, again.rid as string)).json()).toMatchObject({ issue: 100, reply: false });
    expect((await sendReply(github, again.rid as string, { key: KEY, text: "It happens at start." })).status).toBe(
      404,
    );
    expect(Array.from(github.comments.values()).some((c) => c.body.includes("nectarlink-reply"))).toBe(false);
  });

  it("says no reply only for the report that can't have one", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    for (const res of [await post(github, value), await post(github, value), await get(github, value.rid as string)]) {
      expect(await res.json()).not.toHaveProperty("reply");
    }
    // The same text under another ID lands on that issue without a key of its own.
    const other = { ...value, rid: "otherrid0000000000" };
    expect(await (await post(github, other)).json()).toMatchObject({ issue: 100, reply: false });
  });

  it("posts the same reply once when it's sent again", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    const rid = value.rid as string;
    // The second comes while the first is still waiting for GitHub.
    github.delayMs = 100;
    const both = await Promise.all([1, 2].map(() => sendReply(github, rid, { key: KEY, text: "Every time." })));
    expect(both.map((r) => r.status)).toEqual([200, 200]);
    expect(await both[0].json()).toEqual(await both[1].json());
    github.delayMs = 0;
    expect((await sendReply(github, rid, { key: KEY, text: " Every time. " }, { now: NOW + 500 })).status).toBe(200);
    expect(github.comments.size).toBe(1);
    const used = await env.DB.prepare("SELECT count FROM replies WHERE rid = ?1").bind(rid).first<{ count: number }>();
    expect(used?.count).toBe(1);
    // Another text, or the same one later, is a new reply.
    expect((await sendReply(github, rid, { key: KEY, text: "Since the update." })).status).toBe(200);
    expect((await sendReply(github, rid, { key: KEY, text: "Since the update." }, { now: NOW + 601 })).status).toBe(200);
    expect(github.comments.size).toBe(3);
  });

  it("posts a reply that failed when it's sent again", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    github.down = true;
    expect((await sendReply(github, value.rid as string, { key: KEY, text: "Yes." })).status).toBe(503);
    github.down = false;
    expect((await sendReply(github, value.rid as string, { key: KEY, text: "Yes." })).status).toBe(200);
    expect(github.comments.size).toBe(1);
  });

  it("does not release another request's reclaimed reply claim", async () => {
    const github = new FakeGitHub();
    const value = report({ reply_hash: hex(await sha256(KEY)) });
    await post(github, value);
    const rid = value.rid as string;
    const create = github.createComment.bind(github);
    // Each comment waits until it's let go: the first to fail, the others to be posted.
    const waiting: (() => void)[] = [];
    github.createComment = async (issue, body) => {
      const nth = waiting.length;
      await new Promise<void>((r) => {
        waiting.push(r);
      });
      if (nth === 0) throw new GitHubError(503);
      return create(issue, body);
    };
    const reply = (now: number) => sendReply(github, rid, { key: KEY, text: "Every time." }, { now });
    const calls = async (n: number) => {
      while (waiting.length < n) await new Promise((r) => setTimeout(r, 5));
    };
    const one = reply(NOW);
    await calls(1);
    // Past REPLY_POSTING (60 s), request 2 takes the claim over and is posting.
    const two = reply(NOW + 65);
    await calls(2);
    waiting[0]();
    expect((await one).status).toBe(503);
    const row = await env.DB.prepare("SELECT last_reply_at AS at FROM reports WHERE rid = ?1")
      .bind(rid)
      .first<{ at: number | null }>();
    expect(row?.at).toBe(NOW + 65);
    // Request 3 waits for request 2 instead of posting the same again.
    const three = reply(NOW + 66);
    await new Promise((r) => setTimeout(r, 30));
    expect(waiting).toHaveLength(2);
    waiting[1]();
    const [second, third] = await Promise.all([two, three]);
    expect(second.status).toBe(200);
    expect(await second.json()).toEqual(await third.json());
    expect(github.comments.size).toBe(1);
  });

  it("rejects a malformed reply_hash on the report", async () => {
    const github = new FakeGitHub();
    expect((await post(github, report({ reply_hash: "nothex" }))).status).toBe(400);
  });

  it("quotes the reply so it can't mention anyone or link issues", () => {
    const body = replyBody("r1", "@thtbee see #12\n\n<b>bold</b>");
    expect(body).not.toMatch(/@thtbee/);
    expect(body).not.toMatch(/#12/);
    expect(body).toContain("&lt;b>");
    expect(body.split("\n").slice(2, 5)).toEqual(["> @​thtbee see #​12", ">", "> &lt;b>bold&lt;/b>"]);
  });

  it("defuses markdown links, images, URLs and www references while keeping round-trip text intact", () => {
    const original = "See [docs](https://example.com/a), ![img](http://example.com/b.png), www.example.com and WWW.Example.org";
    const body = replyBody("r1", original);
    expect(body).not.toContain("](");
    expect(body).not.toContain("![");
    expect(body).not.toContain("://");
    expect(body).not.toMatch(/www\./i);
    const quotedLines = body
      .split("\n")
      .filter((line) => line.startsWith(">"))
      .map((line) => line.replace(/^> ?/, "").replace(/\u200b/g, ""))
      .join("\n");
    expect(quotedLines).toBe(original);
  });

  it("leaves no link definitions or character references, and reads back the same", () => {
    const original = "[a]: https://example.com/x\nsee [a], &commat;thtbee & co";
    const body = replyBody("r1", original);
    expect(body).not.toContain("]:");
    expect(body).not.toMatch(/&(?!\u200b|lt;)/);
    const read = body
      .split("\n")
      .filter((line) => line.startsWith(">"))
      .map((line) => line.replace(/^> ?/, "").replace(/\u200b/g, ""))
      .join("\n");
    expect(read).toBe(original);
  });
});

describe("the star count", () => {
  const HOUR = NOW - (NOW % 3600);
  const ask = (github: FakeGitHub, method = "GET") =>
    handle(new Request("https://reports.example/v1/stars", { method }), env, github, NOW);

  it("is asked for once an hour, kept down to a hundred, and stays when GitHub fails", async () => {
    const github = new FakeGitHub();
    expect((await ask(github)).status).toBe(404);
    expect((await ask(github, "POST")).status).toBe(405);

    await countStars(env, github, HOUR + 2);
    const res = await ask(github);
    expect(await res.json()).toEqual({ stars: 10_500 });
    expect(res.headers.get("cache-control")).toBe("public, max-age=3600");

    github.starred = 10_600;
    for (const quarter of [1, 2, 3]) await countStars(env, github, HOUR + quarter * 900);
    expect(await (await ask(github)).json()).toEqual({ stars: 10_500 });
    github.down = true;
    await countStars(env, github, HOUR + 3600);
    expect(await (await ask(github)).json()).toEqual({ stars: 10_500 });
    github.down = false;
    await countStars(env, github, HOUR + 7200);
    expect(await (await ask(github)).json()).toEqual({ stars: 10_600 });
  });
});
