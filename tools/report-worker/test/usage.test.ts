// SPDX-License-Identifier: GPL-3.0-or-later
// Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import { env } from "cloudflare:test";
import { beforeEach, describe, expect, it } from "vitest";

import { type GitHub } from "../src/github";
import { type Env, handle, sweep } from "../src/index";
import { hex, sha256, solve } from "../src/pow";
import healthSource from "../../../core/nectarlink-core/src/diag/health.rs?raw";
import { type Count, type Devices, compareVersions, crashesByRelease, failed, gotWorse, makerRates, shiftDay, trend, versionRates } from "../src/glance";
import { CODES, FEATURES, connectedPhones, featureCounts, installHash, makerOf, pairingPeople, parsePing, senderNetwork, sweepUsage, wasConnected, widerNetwork } from "../src/usage";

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

it("knows iOS, and no platform it isn't told", () => {
  expect(parsePing(ping({ platform: "ios", os: "iOS 26.2", hardware: "iPhone 17" }))).toMatchObject({ platform: "ios" });
  expect(parsePing(ping({ platform: "ipados" }))).toBe("platform");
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
  return (await env.DB.prepare("SELECT * FROM day_installs ORDER BY day, platform, hash").all()).results;
}

async function stats(key: string | null, now = NOW): Promise<Response> {
  const url = key === null ? "https://r.example/stats" : `https://r.example/stats?key=${key}`;
  return handle(new Request(url), env, github, now);
}

beforeEach(async () => {
  for (const t of ["usage", "feature_day", "feature_counts", "version_counts", "maker_counts", "day_senders", "day_installs", "pingers", "salts", "installs"]) await env.DB.prepare(`DELETE FROM ${t}`).run();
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
    const counts = await env.DB.prepare("SELECT counts FROM version_counts WHERE platform = 'android'").first<{ counts: string }>();
    expect(JSON.parse(counts!.counts)).toEqual({ "connect/lan": 6, "connect/unreachable": 2, "mirror/ok": 4 });
    const dump = JSON.stringify((await env.DB.prepare("SELECT * FROM day_senders").all()).results);
    expect(dump).not.toContain("198.51.100.7");
  });

  it("writes a report's feature counts as one row, and only a few rows in all", async () => {
    expect(featureCounts({ connect: { lan: 3, unreachable: 0 }, mirror: { ok: 2 } })).toEqual({ "connect/lan": 3, "mirror/ok": 2 });
    const many = { connect: { lan: 3, relay: 1, unreachable: 1 }, drop: { ok: 4 }, clipboard: { ok: 9 }, files: { ok: 2, failed: 1 } };
    expect((await send(ping({ id: A, features: many }))).status).toBe(204);
    const rows = async (t: string) => Number((await env.DB.prepare(`SELECT COUNT(*) AS n FROM ${t}`).first<{ n: number }>())!.n);
    // One row each in day_senders, usage, day_installs and version_counts; nothing in the tables from before.
    expect([await rows("day_senders"), await rows("usage"), await rows("day_installs"), await rows("version_counts"), await rows("feature_counts"), await rows("feature_day")]).toEqual([1, 1, 1, 1, 0, 0]);
    const index = await env.DB.prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND name = 'installs_by_day'").first();
    expect(index).toBeNull();
    // An index of its own would be a second row for every report (0010).
    const own = await env.DB.prepare("SELECT name FROM sqlite_master WHERE type = 'index' AND tbl_name IN ('day_senders', 'day_installs')").all();
    expect(own.results).toEqual([]);
  });

  it("counts installs from before the change once with the new ones, and forgets them after 30 days", async () => {
    const day = (offset: number) => new Date((NOW - offset * DAY) * 1000).toISOString().slice(0, 10);
    const old = async (d: string, id: string) =>
      env.DB.prepare("INSERT INTO installs (day, platform, channel, hash) VALUES (?1, 'android', 'stable', ?2)").bind(d, await installHash("test-count-key", id)).run();
    await old(day(30), A);
    await old(day(2), A);
    await old(day(1), A);
    await send(ping({ id: A }), "a", NOW - DAY);
    await send(ping({ id: B }), "b", NOW - DAY);
    const html = await (await stats("test-stats-key")).text();
    expect(html).toContain(`<em>Installs on ${day(1)}</em><b>2</b>distinct`);
    expect(html).toContain("<em>Installs, last 30 days</em><b>2</b>distinct");
    await sweep(env, github, NOW);
    const kept = await env.DB.prepare("SELECT day FROM installs ORDER BY day").all<{ day: string }>();
    expect(kept.results.map((r) => r.day)).toEqual([day(2), day(1)]);
  });

  it("adds counts kept before the change to the new ones on /stats", async () => {
    const today = new Date(NOW * 1000).toISOString().slice(0, 10);
    await env.DB.prepare("INSERT INTO feature_day (day, platform, feature, code, count) VALUES (?1, 'android', 'connect', 'unreachable', 5)")
      .bind(today)
      .run();
    await env.DB.prepare("INSERT INTO feature_counts (day, platform, counts) VALUES (?1, 'android', '{\"connect/unreachable\":10}')")
      .bind(today)
      .run();
    await send(ping());
    await send(ping({ app: "0.1.7" }), "203.0.113.10");
    const html = await (await stats("test-stats-key")).text();
    expect(html).toContain("<td>connect</td><td>unreachable</td><td>17</td>");
  });

  it("counts only the names the apps send", async () => {
    const features = { connect: { lan: 1, made_up: 5 }, made_up: { ok: 2 }, constructor: { ok: 1 } };
    expect(parsePing(ping({ features }))).toMatchObject({ features: { connect: { lan: 1 } } });
    expect((await send(ping({ features }))).status).toBe(204);
    const row = await env.DB.prepare("SELECT counts FROM version_counts").first<{ counts: string }>();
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
    await env.DB.prepare("INSERT INTO version_counts (day, platform, app, counts) VALUES (?1, 'android', '0.1.6', 'damaged')").bind(today).run();
    expect((await send(ping({ id: A }))).status).toBe(204);
    expect((await env.DB.prepare("SELECT count FROM usage").first<{ count: number }>())?.count).toBe(1);
    expect(await installs()).toHaveLength(1);
  });

  it("keeps each version's counts apart", async () => {
    await send(ping({ features: { crash: { ok: 1 } } }), "a");
    await send(ping({ app: "0.1.7", features: { crash: { ok: 2 } } }), "b");
    await send(ping({ app: "0.1.7", features: { crash: { ok: 1 } } }), "c");
    const rows = (await env.DB.prepare("SELECT app, counts FROM version_counts ORDER BY app").all<{ app: string; counts: string }>()).results;
    expect(rows.map((r) => [r.app, JSON.parse(r.counts)])).toEqual([
      ["0.1.6", { "crash/ok": 1 }],
      ["0.1.7", { "crash/ok": 3 }],
    ]);
  });

  it("counts people pairing once each, however often they tried", async () => {
    expect(pairingPeople({ pairing: { unreachable: 12 } })).toEqual({ "people/unreached": 1 });
    expect(pairingPeople({ pairing: { no_answer: 2, shut_out: 1, ok: 3 } })).toEqual({ "people/unreached": 1, "people/paired": 1, "people/both": 1 });
    expect(pairingPeople({ pairing: { ok: 0, declined: 4 } })).toEqual({});
    expect(pairingPeople({ files: { unreachable: 3 } })).toEqual({});
    await send(ping({ features: { pairing: { unreachable: 12 } } }), "a");
    await send(ping({ features: { pairing: { no_network: 1, ok: 1 } } }), "b");
    await send(ping({ features: { pairing: { ok: 1 } } }), "c");
    const row = await env.DB.prepare("SELECT counts FROM version_counts").first<{ counts: string }>();
    expect(JSON.parse(row!.counts)).toMatchObject({ "people/unreached": 2, "people/paired": 2, "people/both": 1 });
    // An app can't send them itself.
    expect(parsePing(ping({ features: { people: { ok: 5 } } }))).toMatchObject({ features: {} });
  });

  it("leaves out pairing codes that ran out, whichever app sends them", () => {
    expect(featureCounts({ pairing: { expired: 40, ok: 1 } })).toEqual({ "pairing/ok": 1 });
  });

  it("forgets versions' counts with the other totals", async () => {
    await send(ping());
    await sweep(env, github, NOW + 401 * DAY);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM version_counts").first<{ n: number }>())?.n).toBe(0);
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

  it("knows the wider network around an address", () => {
    expect(widerNetwork("198.51.100.7")).toBe("198.51.100.0/24");
    expect(widerNetwork("::ffff:198.51.100.7")).toBe("198.51.100.0/24");
    for (const ip of ["2001:db8:0:7::1", "2001:0DB8:0000:0008:1:2:3:4", "2001:db8::"]) {
      expect(widerNetwork(ip), ip).toBe("2001:db8:0::/48");
    }
    expect(widerNetwork("")).toBe("");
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
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM day_senders").first<{ n: number }>())?.n).toBe(0);
  });

  it("adds up phones by maker, never by model, and PCs not at all", async () => {
    const features = { background_kill: { ok: 2 }, drop: { cut: 1 } };
    await send(ping({ hardware: "Xiaomi 24129PN74C", features }));
    await send(ping({ hardware: "XIAOMI Redmi Note 9", features }), "203.0.113.8");
    await send(ping({ hardware: "Xiaomi 14", features: {} }), "203.0.113.9");
    await send(ping({ hardware: "Homemade One", features }), "203.0.113.10");
    await send(ping({ platform: "windows", os: "Windows 11", hardware: "", features }), "203.0.113.11");
    const rows = (await env.DB.prepare("SELECT maker, devices, counts FROM maker_counts ORDER BY maker").all<{ maker: string; devices: number; counts: string }>()).results;
    expect(rows.map((r) => [r.maker, r.devices, JSON.parse(r.counts)])).toEqual([
      ["other", 1, { "background_kill/ok": 2, "drop/cut": 1 }],
      ["xiaomi", 3, { "background_kill/ok": 4, "drop/cut": 2 }],
    ]);
    expect([makerOf("TECNO MOBILE LIMITED TECNO CG6j"), makerOf(""), makerOf("constructor x")]).toEqual(["tecno", "other", "other"]);
  });

  it("forgets makers' counts with the other totals", async () => {
    await send(ping());
    await env.DB.batch(sweepUsage(env, NOW + 401 * DAY));
    expect(await env.DB.prepare("SELECT 1 FROM maker_counts").first()).toBeNull();
  });

  it("shows a maker only for days with 50 or more of its devices", async () => {
    const day = (offset: number) => new Date((NOW - offset * DAY) * 1000).toISOString().slice(0, 10);
    const row = (d: string, maker: string, devices: number, counts: Record<string, number>) =>
      env.DB.prepare("INSERT INTO maker_counts (day, maker, devices, counts) VALUES (?1, ?2, ?3, ?4)").bind(d, maker, devices, JSON.stringify(counts));
    await env.DB.batch([
      env.DB.prepare("INSERT INTO usage (day, platform, app, channel, os, hardware, count) VALUES (?1, 'android', '0.1.7', 'stable', 'Android 16', 'x', 200)").bind(day(1)),
      row(day(1), "xiaomi", 100, { "background_kill/ok": 25 }),
      row(day(1), "fairphone", 49, { "background_kill/ok": 49 }),
      row(day(1), "google", 60, {}),
    ]);
    const html = await (await stats("test-stats-key")).text();
    expect(html).toContain("<td>xiaomi</td><td>100</td><td>250.0</td>");
    expect(html).toContain("<td>google</td><td>60</td><td>0.0</td>");
    expect(html).not.toContain("fairphone");
  });

  it("averages a maker over its days", () => {
    const none = { cuts: 0, relayed: 0, crashes: 0 };
    const days = [
      { day: "2026-12-01", maker: "vivo", devices: 100, kills: 10, ...none },
      { day: "2026-12-02", maker: "vivo", devices: 300, kills: 30, ...none },
      { day: "2026-12-02", maker: "oppo", devices: 250, kills: 0, ...none },
    ];
    expect(makerRates(days).map((r) => [r.maker, r.devices, r.days, r.kills])).toEqual([["oppo", 250, 1, 0], ["vivo", 400, 2, 40]]);
  });

  it("counts at most 50 a day from one address", async () => {
    for (let i = 0; i < 55; i++) await send(ping());
    const row = await env.DB.prepare("SELECT SUM(count) AS n FROM usage").first<{ n: number }>();
    expect(row?.n).toBe(50);
  });

  it("counts 20 of them under their version and maker, and the rest only in the totals", async () => {
    for (let i = 0; i < 55; i++) await send(ping({ features: { mirror: { ok: 1 } } }));
    const usage = await env.DB.prepare("SELECT app, count FROM usage ORDER BY app").all();
    expect(usage.results).toEqual([
      { app: "0.1.6", count: 20 },
      { app: "other", count: 30 },
    ]);
    const versions = (await env.DB.prepare("SELECT app, counts FROM version_counts ORDER BY app").all<{ app: string; counts: string }>()).results;
    expect(versions.map((r) => [r.app, JSON.parse(r.counts)])).toEqual([
      ["0.1.6", { "mirror/ok": 20 }],
      ["other", { "mirror/ok": 30 }],
    ]);
    const makers = await env.DB.prepare("SELECT maker, devices FROM maker_counts").all();
    expect(makers.results).toEqual([{ maker: "google", devices: 20 }]);
  });

  it("counts a very high number as the most a device adds", () => {
    const features = { clipboard: { ok: 250_000 }, crash: { ok: 900 }, unclean_exit: { shutdown: 3 }, files: { ok: 1_000 } };
    expect(parsePing(ping({ features }))).toMatchObject({
      features: { clipboard: { ok: 1_000 }, crash: { ok: 20 }, unclean_exit: { shutdown: 3 }, files: { ok: 1_000 } },
    });
  });

  it("forgets senders the next day", async () => {
    await send(ping());
    await sweep(env, github, NOW + 86_400);
    expect((await env.DB.prepare("SELECT COUNT(*) AS n FROM day_senders").first<{ n: number }>())?.n).toBe(0);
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

  it("keep nothing but the day, platform, channel, hash and whether a phone connected", async () => {
    const columns = (await env.DB.prepare("PRAGMA table_info(day_installs)").all<{ name: string }>()).results.map((c) => c.name);
    expect(columns.sort()).toEqual(["channel", "connected", "day", "hash", "platform"]);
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

describe("phones that connected", () => {
  const counting = Object.create(env, { COUNT_CONNECTED: { value: "1" } }) as Env;
  const date = (ago: number) => new Date((NOW - ago * DAY) * 1000).toISOString().slice(0, 10);
  const id = (n: number) => n.toString(16).padStart(32, "0");
  const connected = { connect: { lan: 1 } };
  let address = 0;
  /** A phone's report that came `ago` days ago, from an address of its own. */
  const phone = (n: number, ago: number, features: Record<string, unknown> = connected, over: Record<string, unknown> = {}, to = counting) =>
    send(ping({ app: "0.1.7", id: id(n), features, ...over }), `phone-${address++}`, NOW - ago * DAY, to);
  const kept = async () => (await installs()).map((r) => r.connected);

  it("are the ones that say they connected, or had a connection that ended", () => {
    for (const path of ["lan", "usb", "relay", "bluetooth", "usbnet"]) expect(wasConnected({ connect: { [path]: 1 } }), path).toBe(true);
    // Connected since the day before, and it ended.
    expect(wasConnected({ drop: { ok: 1 } })).toBe(true);
    expect(wasConnected({ drop: { cut: 1 } })).toBe(true);
    const nones: Record<string, Record<string, number>>[] = [{}, { connect: { lan: 0 } }, { connect: { unreachable: 4 } }, { pairing: { no_answer: 2 } }, { crash: { ok: 1 } }, { files: { ok: 1 } }];
    for (const none of nones) {
      expect(wasConnected(none), JSON.stringify(none)).toBe(false);
    }
    // Every way the core connects is one of them.
    const paths = healthSource.match(/fn path_code[^]*?\n\}/)![0];
    const names = [...paths.matchAll(/Code::(\w+)/g)].map((m) => healthSource.match(new RegExp(`\\b${m[1]} => "([a-z_]+)"`))![1]);
    expect(names).toHaveLength(5);
    for (const name of names) expect(wasConnected({ connect: { [name]: 1 } }), name).toBe(true);
  });

  it("count once, however many days they connected", async () => {
    for (const ago of [1, 2, 3, 7]) await phone(1, ago);
    await phone(2, 4);
    // Another update channel is still the same phone.
    await phone(2, 3, connected, { channel: "nightly", app: "0.1.8-nightly.1" });
    expect(await connectedPhones(env, NOW)).toMatchObject({ day: 1, week: 2, before: 0, month: 2 });
  });

  it("don't include a phone that only sent its count, or a PC", async () => {
    await phone(1, 1, {});
    await phone(2, 1, { connect: { unreachable: 3 }, pairing: { no_answer: 1 } });
    await phone(3, 1, connected, { platform: "windows", os: "Windows 11", hardware: "" });
    expect(await connectedPhones(env, NOW)).toMatchObject({ day: 0, week: 0, month: 0, unseen: 0 });
    // Nothing is kept about the PC.
    expect(await kept()).toEqual([0, 0, null]);
  });

  it("count again after a reinstall, which can't be told from a new phone", async () => {
    await phone(1, 3);
    await phone(2, 1);
    expect((await connectedPhones(env, NOW)).week).toBe(2);
  });

  it("leave out versions without an ID, and say how many", async () => {
    await phone(1, 1);
    for (let i = 0; i < 3; i++) await phone(0, 1, connected, { app: "0.1.6", id: undefined });
    await phone(0, 1, connected, { app: "0.1.6", id: undefined, platform: "windows", os: "Windows 11", hardware: "" });
    expect(await connectedPhones(env, NOW)).toMatchObject({ week: 1, reports: 4, unseen: 3 });
  });

  it("are by whole UTC days, and by when the report came, not the phone's clock", async () => {
    const midnight = Date.parse(`${date(0)}T00:00:00Z`) / 1000;
    const at = (n: number, when: number) => send(ping({ app: "0.1.7", id: id(n), features: connected }), `at-${n}`, when, counting);
    await at(1, midnight - 7 * DAY);
    await at(2, midnight - 7 * DAY - 1);
    await at(3, midnight - 1);
    // Today's aren't all in yet.
    await at(4, midnight);
    for (const now of [midnight, midnight + DAY - 1]) {
      expect(await connectedPhones(env, now)).toMatchObject({ from: date(8), to: date(2), day: 1, week: 2, before: 1, month: 3 });
    }
    // The next day, the week has moved on by one.
    expect(await connectedPhones(env, midnight + DAY)).toMatchObject({ from: date(7), to: date(1), day: 1, week: 2, before: 2 });
  });

  it("are a yes once either of a day's two reports says so", async () => {
    await phone(1, 1, {});
    await phone(1, 1);
    await phone(1, 1, {});
    expect(await kept()).toEqual([1]);
    expect((await connectedPhones(env, NOW)).day).toBe(1);
  });

  it("aren't kept until the counting is switched on", async () => {
    await phone(1, 3, connected, {}, env);
    for (const off of ["", "0", " Off "]) await phone(2, 2, connected, {}, Object.create(env, { COUNT_CONNECTED: { value: off } }) as Env);
    expect(await kept()).toEqual([null, null]);
    expect(await connectedPhones(env, NOW)).toMatchObject({ week: 0, counted: { day: 0, week: 0, month: 0 } });
    // The day it's switched on has both, and isn't a whole day.
    await phone(1, 1, connected, {}, env);
    await phone(2, 1);
    expect(await connectedPhones(env, NOW)).toMatchObject({ week: 1, counted: { day: 0, week: 0 } });
  });

  it("don't depend on the version before, which says nothing about it", async () => {
    await env.DB.prepare("INSERT OR IGNORE INTO day_installs (day, platform, channel, hash) VALUES (?1, 'android', 'stable', 'x')").bind(date(1)).run();
    await phone(1, 1);
    expect(await connectedPhones(env, NOW)).toMatchObject({ day: 1, counted: { day: 0 } });
  });

  it("are forgotten with the install's hash after 30 days", async () => {
    await phone(1, 30);
    await phone(2, 28);
    await sweep(counting, github, NOW);
    expect((await installs()).map((r) => [r.day, r.connected])).toEqual([[date(28), 1]]);
    expect(await connectedPhones(env, NOW)).toMatchObject({ week: 0, month: 1 });
    await sweep(counting, github, NOW + 2 * DAY);
    expect(await installs()).toEqual([]);
  });

  it("cost no row written that a report didn't already", async () => {
    const written = async (to: Env, n: number, features: Record<string, unknown>) => {
      let rows = 0;
      const batch = async (statements: D1PreparedStatement[]) => {
        const results = await env.DB.batch(statements);
        rows += results.reduce((sum, r) => sum + r.meta.rows_written, 0);
        return results;
      };
      const db = { prepare: (sql: string) => env.DB.prepare(sql), batch };
      await phone(n, 1, features, {}, Object.create(to, { DB: { value: db } }) as Env);
      return rows;
    };
    // Makes the day's row in `usage`, so the ones below only add to it.
    await phone(9, 1);
    const without = await written(env, 1, connected);
    expect(without).toBeGreaterThan(0);
    expect(await written(counting, 2, connected)).toBe(without);
    expect(await written(counting, 3, {})).toBe(without);
    // The same report again: only the day's total.
    expect(await written(counting, 2, connected)).toBe(without - 1);
  });

  it("are the stats page's first number, with what it means and leaves out", async () => {
    const first = async () => (await (await stats("test-stats-key")).text()).match(/<table class="glance"><tbody><tr>.*?<\/tr>/)![0];
    expect(await first()).toContain("Nothing counted yet");
    await phone(1, 1);
    expect(await first()).toContain("<b>1</b> (only 1 of 7 days counted in full)<br>The week before wasn't counted");
    for (let ago = 2; ago <= 14; ago++) await phone(1, ago);
    for (const n of [2, 3]) await phone(n, 5);
    await phone(0, 1, connected, { app: "0.1.6", id: undefined });
    const line = await first();
    expect(line).toContain(`Phones that connected, ${date(8)} to ${date(2)}`);
    expect(line).toContain("<b>3</b> <em>▲ 200% in a week</em><br>1 the week before<br>");
    expect(line).toContain(`1 on ${date(2)}, 3 in the 28 days to it (only 14 of 28 days counted in full)`);
    expect(line).toContain(`1 of the 2 that sent a count about ${date(2)}`);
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

describe("how versions compare", () => {
  const since = "2026-11-20";
  const days = (app: string, n: Record<string, number>, platform = "windows"): Devices[] =>
    Object.entries(n).map(([day, count]) => ({ day, platform, app, n: count }));
  const crashed = (app: string, day: string, crashes: number, platform = "windows") => ({ day, platform, app, crashes, unexplained: 0, failures: crashes, cuts: crashes * 10 });
  const [from, to] = ["2026-12-10", "2026-12-16"];

  it("leaves out a version's first day and days with fewer than 50 devices", () => {
    const devices = [
      // Common since before the page looks back: no first day to leave out.
      ...days("0.1.7", { "2026-11-20": 900, "2026-12-10": 1000 }),
      // Two testers had it days before the release.
      ...days("0.1.8", { "2026-12-08": 2, "2026-12-12": 300, "2026-12-13": 500, "2026-12-14": 49 }),
      ...days("0.1.9-nightly.1", { "2026-12-12": 49, "2026-12-13": 49 }),
    ];
    const wrong = [
      crashed("0.1.7", "2026-12-10", 4),
      crashed("0.1.8", "2026-12-08", 2),
      crashed("0.1.8", "2026-12-12", 90),
      crashed("0.1.8", "2026-12-13", 1),
      crashed("0.1.8", "2026-12-14", 1),
      crashed("0.1.9-nightly.1", "2026-12-13", 7),
    ];
    expect(versionRates(devices, wrong, since, from, to)).toEqual([
      { platform: "windows", app: "0.1.8", devices: 500, days: 1, crashes: 1, unexplained: 0, failures: 1, cuts: 10 },
      { platform: "windows", app: "0.1.7", devices: 1000, days: 1, crashes: 4, unexplained: 0, failures: 4, cuts: 40 },
    ]);
  });

  it("don't call a day without counts per version a day without crashes", () => {
    const devices = days("0.1.7", { "2026-11-20": 900, "2026-12-10": 1000 });
    expect(versionRates(devices, [], since, from, to)).toEqual([]);
  });

  it("put the newest release beside the one before it", () => {
    expect(["0.1.10", "0.1.8", "0.1.8-nightly.3", "0.1.9"].sort(compareVersions)).toEqual(["0.1.8-nightly.3", "0.1.8", "0.1.9", "0.1.10"]);
    const rate = (app: string, platform: string, devices: number, crashes: number) => ({ app, platform, devices, days: 1, crashes, unexplained: 0, failures: 0, cuts: 0 });
    expect(
      crashesByRelease([
        rate("0.1.6", "windows", 500, 9),
        rate("0.1.7", "windows", 1000, 2),
        rate("0.1.7", "android", 1000, 4),
        rate("0.1.8", "windows", 1000, 1),
        rate("0.1.9-nightly.2", "windows", 100, 9),
      ]),
    ).toEqual([
      { app: "0.1.8", rate: 1 },
      { app: "0.1.7", rate: 3 },
    ]);
  });
});

describe("what failed", () => {
  const latest = "2026-12-16";
  const count = (key: string, n: number, day = latest, platform = "android"): Count => ({ day, platform, key, n });

  it("adds up every way of not reaching a PC, old name and new", () => {
    const counts = [count("pairing/unreachable", 5), count("pairing/no_answer", 3), count("pairing/shut_out", 2), count("files/unreachable", 1)];
    expect(failed(counts, latest)).toEqual([
      { platform: "android", feature: "pairing", code: "unreachable", n: 10 },
      { platform: "android", feature: "files", code: "unreachable", n: 1 },
    ]);
  });

  it("isn't a way of connecting, an expired code, a shutdown or a person", () => {
    const fine = ["connect/bluetooth", "connect/usbnet", "pairing/expired", "unclean_exit/shutdown", "unclean_exit/power", "people/unreached"];
    expect(failed(fine.map((key) => count(key, 9)), latest)).toEqual([]);
  });

  it("names the feature that got worse, for more devices too", () => {
    const devices = [0, 7].map((ago) => ({ day: shiftDay(latest, -ago), platform: "windows", app: "0.1.7", n: ago === 0 ? 2000 : 1000 }));
    const week = (key: string, now: number, before: number) => [count(key, now), count(key, before, shiftDay(latest, -7))];
    // Twice as many failures on twice as many devices is the same.
    expect(gotWorse([...week("files/other", 200, 100)], devices, latest)).toBeNull();
    expect(gotWorse([...week("files/other", 200, 100), ...week("crash/ok", 90, 5)], devices, latest)).toEqual({ feature: "crash", now: 45, before: 5 });
    // A handful more is chance; a way of connecting is never worse.
    expect(gotWorse([...week("webcam/other", 9, 0), ...week("connect/bluetooth", 900, 1)], devices, latest)).toBeNull();
    expect(gotWorse(week("crash/ok", 90, 5), devices.slice(0, 1), latest)).toBeNull();
  });

  it("compares with the week before in words", () => {
    expect(trend(110, 100)).toBe("▲ 10% in a week");
    expect(trend(50, 100)).toBe("▼ 50% in a week");
    expect(trend(100, 100)).toBe("same as a week before");
    expect(trend(5, undefined)).toBe("");
  });
});

describe("the top of the stats page", () => {
  const key = "test-stats-key";
  const date = (ago: number) => new Date((NOW - ago * DAY) * 1000).toISOString().slice(0, 10);

  async function day(ago: number, platform: string, app: string, devices: number, counts: Record<string, number>): Promise<void> {
    await env.DB.batch([
      env.DB.prepare("INSERT INTO usage (day, platform, app, channel, os, hardware, count) VALUES (?1, ?2, ?3, 'stable', 'x', '', ?4)").bind(date(ago), platform, app, devices),
      env.DB.prepare("INSERT INTO version_counts (day, platform, app, counts) VALUES (?1, ?2, ?3, ?4)").bind(date(ago), platform, app, JSON.stringify(counts)),
    ]);
  }

  it("says who paired, how releases crash and why PCs ended", async () => {
    await day(3, "android", "0.1.8", 400, { "people/paired": 1 });
    await day(8, "android", "0.1.8", 400, { "people/paired": 50, "people/unreached": 40 });
    await day(1, "android", "0.1.8", 500, { "people/paired": 60, "people/unreached": 20, "people/both": 12, "crash/ok": 1, "pairing/no_answer": 30, "pairing/unreachable": 4, "drop/ok": 700, "drop/cut": 90 });
    await day(1, "windows", "0.1.8", 90, { "unclean_exit/ok": 3, "unclean_exit/shutdown": 70 });
    const html = await (await stats(key)).text();
    expect(html).toContain("<b>60</b> paired <em>▲ 20% in a week</em>");
    expect(html).toContain("<b>20</b> couldn't reach a PC <em>▼ 50% in a week</em>");
    expect(html).toContain("12 of them paired the same day");
    expect(html).toContain("on 0.1.8");
    expect(html).toContain("<td>In all</td><td>34</td>");
    // Cut connections have a column of their own and aren't failures.
    expect(html).toContain("<td>37.8</td><td>100.0</td></tr>");
    expect(html).toContain("<td>PC shut down, restarted or signed out</td><td>70</td><td>0</td><td>0</td>");
  });

  it("says nothing about how a version with fewer than 50 devices did", async () => {
    for (const ago of [1, 2, 3]) await day(ago, "android", "0.1.8", 49, { "people/unreached": 1, "crash/ok": 7 });
    const html = await (await stats(key)).text();
    expect(html).not.toContain("couldn't reach a PC <em>");
    expect(html).not.toContain("of them paired the same day");
    expect(html).not.toContain("on 0.1.8");
    expect(html).toContain("<h2>How each version did, last 7 days</h2><p class=\"none\">Nothing yet.</p>");
  });
});
