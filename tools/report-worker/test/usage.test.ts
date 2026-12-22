// SPDX-License-Identifier: GPL-3.0-or-later
import { env } from "cloudflare:test";
import { beforeEach, describe, expect, it } from "vitest";

import { type GitHub } from "../src/github";
import { type Env, handle, sweep } from "../src/index";
import { hex, sha256, solve } from "../src/pow";
import healthSource from "../../../core/nectarlink-core/src/diag/health.rs?raw";
import { CODES, FEATURES, featureCounts, installHash, parsePing, senderNetwork } from "../src/usage";

const NOW = 1_795_000_000;
const BITS = Number(env.POW_BITS);
const github = {} as GitHub;

function ping(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    v: 1,
    app: "0.1.6",
    channel: "stable",
    platform: "android",
    os: "Android 16",
    hardware: "Google Pixel 9",
    features: { connect: { lan: 3, unreachable: 1 }, mirror: { ok: 2 } },
    ...over,
  };
}

it("counts Canary separately from the Nightly it was built on", () => {
  const app = "0.1.7-nightly.12+canary.ab123ef";
  expect(parsePing(ping({ app, channel: "nightly" }))).toMatchObject({ app, channel: "canary" });
  expect(parsePing(ping({ app: app + "x" }))).toBe("app");
});

async function send(value: unknown, ip = "198.51.100.7", now = NOW, to: Env = env): Promise<Response> {
  const text = JSON.stringify(value);
  const proof = await solve(hex(await sha256(text)), BITS, now);
  return handle(
    new Request("https://r.example/v1/ping", {
      method: "POST",
      headers: { "content-type": "application/json", "x-proof": proof, "cf-connecting-ip": ip },
      body: text,
    }),
    to,
    github,
    now,
  );
}

const A = "0123456789abcdef0123456789abcdef";
const B = "fedcba9876543210fedcba9876543210";
const DAY = 86_400;

async function installs(): Promise<Record<string, unknown>[]> {
  return (await env.DB.prepare("SELECT * FROM installs ORDER BY day, platform, hash").all()).results;
}

async function stats(key: string | null, now = NOW): Promise<Response> {
  const url = key === null ? "https://r.example/stats" : `https://r.example/stats?key=${key}`;
  return handle(new Request(url), env, github, now);
}

beforeEach(async () => {
  for (const t of ["usage", "feature_day", "feature_counts", "pingers", "salts", "installs"]) await env.DB.prepare(`DELETE FROM ${t}`).run();
});

describe("the daily count", () => {
  it("adds each report to the day's totals and keeps nothing else", async () => {
    expect((await send(ping())).status).toBe(204);
    expect((await send(ping({ platform: "windows", os: "Windows 11", hardware: "intel" }), "203.0.113.9")).status).toBe(204);
    expect((await send(ping(), "203.0.113.10")).status).toBe(204);
    const usage = await env.DB.prepare("SELECT platform, count FROM usage ORDER BY platform").all();
    expect(usage.results).toEqual([
      { platform: "android", count: 2 },
      { platform: "windows", count: 1 },
    ]);
    const counts = await env.DB.prepare("SELECT counts FROM feature_counts WHERE platform = 'android'").first<{ counts: string }>();
    expect(JSON.parse(counts!.counts)).toEqual({ "connect/lan": 6, "connect/unreachable": 2, "mirror/ok": 4 });
    const dump = JSON.stringify((await env.DB.prepare("SELECT * FROM pingers").all()).results);
    expect(dump).not.toContain("198.51.100.7");
  });

  it("writes a report's feature counts as one row, and only a few rows in all", async () => {
    expect(featureCounts({ connect: { lan: 3, unreachable: 0 }, mirror: { ok: 2 } })).toEqual({ "connect/lan": 3, "mirror/ok": 2 });
    const many = { connect: { lan: 3, relay: 1, unreachable: 1 }, drop: { ok: 4 }, clipboard: { ok: 9 }, files: { ok: 2, failed: 1 } };
    expect((await send(ping({ id: A, features: many }))).status).toBe(204);
    const rows = async (t: string) => Number((await env.DB.prepare(`SELECT COUNT(*) AS n FROM ${t}`).first<{ n: number }>())!.n);
    // One row each in pingers, usage, installs and feature_counts; nothing in the old per-code table.
    expect([await rows("pingers"), await rows("usage"), await rows("installs"), await rows("feature_counts"), await rows("feature_day")]).toEqual([1, 1, 1, 1, 0]);
    const index = await env.DB.prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'installs_by_day'").first();
    expect(index).toBeNull();
  });

  it("adds counts kept before the change to the new ones on /stats", async () => {
    const today = new Date(NOW * 1000).toISOString().slice(0, 10);
    await env.DB.prepare("INSERT INTO feature_day (day, platform, feature, code, count) VALUES (?1, 'android', 'connect', 'unreachable', 5)")
      .bind(today)
      .run();
    await send(ping());
    await send(ping(), "203.0.113.10");
    const html = await (await stats("test-stats-key")).text();
    expect(html).toContain("<td>connect</td><td>unreachable</td><td>7</td>");
  });

  it("counts only the names the apps send", async () => {
    const features = { connect: { lan: 1, made_up: 5 }, made_up: { ok: 2 }, constructor: { ok: 1 } };
    expect(parsePing(ping({ features }))).toMatchObject({ features: { connect: { lan: 1 } } });
    expect((await send(ping({ features }))).status).toBe(204);
    const row = await env.DB.prepare("SELECT counts FROM feature_counts").first<{ counts: string }>();
    expect(JSON.parse(row!.counts)).toEqual({ "connect/lan": 1 });
  });

  it("knows every name in the core's health counts", () => {
    const names = (kind: string) => {
      const list = healthSource.match(new RegExp(`${kind} \\{([^}]*)\\}`))?.[1] ?? "";
      return [...list.matchAll(/=> "([a-z_]+)"/g)].map((m) => m[1]);
    };
    const [features, codes] = [names(" Feature"), names(" Code")];
    expect(features.length).toBeGreaterThan(10);
    expect(codes.length).toBeGreaterThan(10);
    expect(FEATURES).toEqual(expect.arrayContaining(features));
    expect(CODES).toEqual(expect.arrayContaining(codes));
  });

  it("keeps the day's totals when the feature counts can't be saved", async () => {
    const today = new Date(NOW * 1000).toISOString().slice(0, 10);
    await env.DB.prepare("INSERT INTO feature_counts (day, platform, counts) VALUES (?1, 'android', 'damaged')").bind(today).run();
    expect((await send(ping({ id: A }))).status).toBe(204);
    expect((await env.DB.prepare("SELECT count FROM usage").first<{ count: number }>())?.count).toBe(1);
    expect(await installs()).toHaveLength(1);
  });

  it("takes an IPv4 address whole and an IPv6 one by its network", () => {
    expect(senderNetwork("198.51.100.7")).toBe("198.51.100.7");
    expect(senderNetwork("::ffff:198.51.100.7")).toBe("198.51.100.7");
    for (const ip of ["2001:db8:0:7::1", "2001:0DB8:0000:0007:1:2:3:4", "2001:db8::7:1:2:3:4"]) {
      expect(senderNetwork(ip), ip).toBe("2001:db8:0:7::/64");
    }
    expect(senderNetwork("2001:db8:1::")).toBe("2001:db8:1:0::/64");
    expect(senderNetwork("::1")).toBe("0:0:0:0::/64");
    expect(senderNetwork("64:ff9b::198.51.100.7")).toBe("64:ff9b:0:0::/64");
  });

  it("checks the proof and the schema", async () => {
    const text = JSON.stringify(ping());
    const res = await handle(
      new Request("https://r.example/v1/ping", { method: "POST", headers: { "content-type": "application/json" }, body: text }),
      env,
      github,
      NOW,
    );
    expect(res.status).toBe(403);
    for (const bad of [{ v: 2 }, { app: "x" }, { platform: "amiga" }, { os: "<script>" }, { features: { "Bad Name": { ok: 1 } } }, { features: { a: { ok: -1 } } }]) {
      expect(typeof parsePing(ping(bad)), JSON.stringify(bad)).toBe("string");
    }
    expect((await send(ping({ os: "<b>" }))).status).toBe(400);
  });

  it("checks size and proof before touching storage", async () => {
    const declaredBig = await handle(
      new Request("https://r.example/v1/ping", {
        method: "POST",
        headers: { "content-type": "application/json", "content-length": String(9 * 1024) },
      }),
      env,
      github,
      NOW,
    );
    expect(declaredBig.status).toBe(413);
    const big = await handle(
      new Request("https://r.example/v1/ping", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: "x".repeat(9 * 1024),
      }),
      env,
      github,
      NOW,
    );
    expect(big.status).toBe(413);
    const unproven = await handle(
      new Request("https://r.example/v1/ping", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(ping()),
      }),
      env,
      github,
      NOW,
    );
    expect(unproven.status).toBe(403);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM salts").first<{ n: number }>())?.n).toBe(0);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM pingers").first<{ n: number }>())?.n).toBe(0);
  });

  it("counts at most 20 a day from one address", async () => {
    for (let i = 0; i < 25; i++) await send(ping());
    const row = await env.DB.prepare("SELECT count FROM usage").first<{ count: number }>();
    expect(row?.count).toBe(20);
  });

  it("forgets senders the next day", async () => {
    await send(ping());
    await sweep(env, github, NOW + 86_400);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM pingers").first<{ n: number }>())?.n).toBe(0);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM usage").first<{ n: number }>())?.n).toBe(1);
  });
});

describe("distinct installs", () => {
  it("are counted by a keyed hash of the count ID, never the ID itself", async () => {
    expect((await send(ping({ id: A }))).status).toBe(204);
    // The same install again (another network): still one.
    expect((await send(ping({ id: A }), "203.0.113.9")).status).toBe(204);
    expect((await send(ping({ id: B, platform: "windows", os: "Windows 11", hardware: "" }), "203.0.113.10")).status).toBe(204);
    const rows = await installs();
    expect(rows).toHaveLength(2);
    const dump = JSON.stringify(rows);
    for (const secret of [A, B, "198.51.100.7", "203.0.113.9"]) expect(dump).not.toContain(secret);
    expect(rows.map((r) => r.hash).sort()).toEqual(
      [await installHash("test-count-key", A), await installHash("test-count-key", B)].sort(),
    );
    // Not a plain hash either: without the key it can't be matched.
    expect(dump).not.toContain(hex(await sha256(A)));
    // The usage totals count every report as before.
    expect((await env.DB.prepare("SELECT SUM(count) AS n FROM usage").first<{ n: number }>())?.n).toBe(3);
  });

  it("keep nothing but the day, platform, channel and hash", async () => {
    const columns = (await env.DB.prepare("PRAGMA table_info(installs)").all<{ name: string }>()).results.map((c) => c.name);
    expect(columns.sort()).toEqual(["channel", "day", "hash", "platform"]);
  });

  it("aren't told apart for apps without an ID or a service without the key", async () => {
    expect((await send(ping())).status).toBe(204);
    const keyless = Object.create(env, { COUNT_KEY: { value: undefined } }) as Env;
    expect((await send(ping({ id: A }), "203.0.113.9", NOW, keyless)).status).toBe(204);
    expect(await installs()).toEqual([]);
    expect((await env.DB.prepare("SELECT SUM(count) AS n FROM usage").first<{ n: number }>())?.n).toBe(2);
  });

  it("refuse an ID that isn't 128 bits of lowercase hex", async () => {
    for (const id of ["", "xyz", A.toUpperCase(), `${A}0`, 12, null]) {
      expect(typeof parsePing(ping({ id })), JSON.stringify(id)).toBe("string");
    }
    expect((await send(ping({ id: "not-an-id" }))).status).toBe(400);
    expect(parsePing(ping({ id: A }))).toMatchObject({ id: A });
    expect(parsePing(ping())).not.toHaveProperty("id");
  });

  it("are kept for 30 days", async () => {
    await send(ping({ id: A }), "a", NOW - 30 * DAY);
    await send(ping({ id: A }), "b", NOW - 29 * DAY);
    await send(ping({ id: B }), "c", NOW);
    await sweep(env, github, NOW);
    const days = (await installs()).map((r) => r.day);
    expect(days).toEqual([new Date((NOW - 29 * DAY) * 1000).toISOString().slice(0, 10), new Date(NOW * 1000).toISOString().slice(0, 10)]);
  });
});

describe("the stats page", () => {
  it("is only for the key", async () => {
    expect((await stats(null)).status).toBe(404);
    expect((await stats("wrong")).status).toBe(404);
    const res = await stats("test-stats-key");
    expect(res.status).toBe(200);
    expect(res.headers.get("x-robots-tag")).toBe("noindex");
  });

  it("shows the totals", async () => {
    await send(ping({ hardware: "Pixel 9 (A)" }), "a", NOW - 86_400);
    await send(ping({ platform: "windows", os: "Windows 11", hardware: "nvidia" }), "b", NOW - 86_400);
    const html = await (await stats("test-stats-key")).text();
    expect(html).toContain("NectarLink stats");
    expect(html).toContain("<b>2</b>devices");
    expect(html).toContain("Pixel 9 (A)");
    expect(html).toContain("unreachable");
  });

  it("shows distinct installs a day and over 30 days", async () => {
    // A on Android for two days, B on Android yesterday, C on Windows Nightly yesterday.
    await send(ping({ id: A }), "a", NOW - 2 * DAY);
    await send(ping({ id: A }), "a", NOW - DAY);
    await send(ping({ id: B }), "b", NOW - DAY);
    const nightly = { id: "00000000000000000000000000000001", platform: "windows", channel: "nightly", app: "0.1.7-nightly.3", os: "Windows 11", hardware: "" };
    await send(ping(nightly), "c", NOW - DAY);
    const html = await (await stats("test-stats-key")).text();
    const yesterday = new Date((NOW - DAY) * 1000).toISOString().slice(0, 10);
    expect(html).toContain(`<em>Installs on ${yesterday}</em><b>3</b>distinct`);
    expect(html).toContain("<em>Installs, last 30 days</em><b>3</b>distinct");
    // Per platform and channel: yesterday's, then the last 30 days'.
    expect(html).toContain("<tr><td>android</td><td>stable</td><td>2</td><td>2</td></tr>");
    expect(html).toContain("<tr><td>windows</td><td>nightly</td><td>1</td><td>1</td></tr>");
    // A day's distinct installs.
    expect(html).toContain(`<tr><td>${yesterday}</td><td>3</td>`);
    for (const id of [A, B]) expect(html).not.toContain(id);
  });
});
