# Report service

Takes a problem report from the app's **Report a problem › Send** and files
it as an issue here, so people without a GitHub account can report too. It
runs as a Cloudflare Worker with a D1 database, and files issues as the
**NectarLink Reports** GitHub App.

| Endpoint | Answer |
|---|---|
| `POST /v1/report` | `200 { issue, url }`, or `202 { queued: true }` when it has to wait |
| `GET /v1/report/<rid>` | `200 { issue, url }`, `202` while queued, `404` when unknown |
| | Both `200`s add `reply: false` when the app can't reply to that report |
| `POST /v1/report/<rid>/reply` | `200 { comment }`: the reporter's answer, posted on the issue |
| `POST /v1/ping` | `204`: the daily count |
| `GET /stats?key=<key>` | The private page of daily totals; `404` without the key |

## The daily count

Once a UTC day each app sends its version and channel, platform, OS
version, phone model (or nothing on a PC), and how many times each feature
worked or failed the day before: `{ v, app, channel, platform, os,
hardware, features, id }`, at most 8 KB, with a 16-bit proof of work. The
service adds it to totals per day and throws the report away. Totals are kept
400 days.

At most 50 a day count from one address (for IPv6, one /64 network). The first
20 count under their own version and phone maker, the rest as version "other"
and for no maker, so how a version or a maker did is never from one address
alone. A device adds at most 1,000 to one outcome a day, and at most
20 to what happens at most once each time the app runs (`crash`, `unclean_exit`,
`background_kill`, `foreground`, `watchdog`, `app_update`); a higher number counts as that.

Only the feature and result names in `src/usage.ts` are counted, the ones in
`core/nectarlink-core/src/diag/health.rs`. A new name goes in both, and the
service is deployed before the app that sends it.

`app_update` is the PC app updating itself: `ok`, or one of the reasons in that list
why the update didn't stay. No versions, times or messages come with it.

How features did is added up per day, platform and app version
(`version_counts`, one row written per report). From each report the service
also adds one to the day's devices that couldn't reach another to pair, that
paired, and that did both, so the page can say how many people, not how many
tries. Pairing codes that ran out aren't counted.

A phone's counts are also added up per day and maker (`maker_counts`, one more
row written per phone's report), as some makers close apps in the background or
cut connections far more than others. Makers come from a fixed list and the rest
are "other"; the model isn't in it. `/stats` shows a maker only for days with 50
or more of its devices.

`id` (0.1.7 and later; older apps send none) is 128 random bits, as 32
lowercase hex, that the install made only for this count: it isn't derived
from or linked to the device's key or anything it sends elsewhere, and a
reinstall makes a new one. To count distinct installs the service keeps an
HMAC-SHA256 of it, keyed with the `COUNT_KEY` secret, never the ID itself,
in the `day_installs` table with only the day, platform and channel. That table
holds nothing from the sender's address or from reports, and rows older
than 30 days are deleted. Without `COUNT_KEY` the count works as before
and no install is told apart.

**The stats page** starts with the day's devices, the phones that paired or
couldn't, crashes in the newest release and the one before it, and what fails
more than a week ago. Below are devices per day for the last 30 days, how each
version did, why phones couldn't reach a PC, how PC runs ended without
quitting, what failed most in the last week, the split by platform, version,
OS and model, and distinct installs per day and for the last 30 days, from the
hashes of their count IDs. How a version did shows only for days with 50 or
more devices of it, so a rare build can't point at someone, and not for its
first such day: a report has the counts of the day before, made by the version
before.

## Replies from the app

A report can carry `reply_hash`, the SHA-256 (hex) of a random key only the
sending device keeps. With that key the reporter can answer on the issue
from the app, without a GitHub account: `POST /v1/report/<rid>/reply` with
`{ key, text }` (text up to 2000 characters) and the same proof of work as a
report. The service checks the key against the hash and posts the text as a
comment from **NectarLink Reports**, quoted, with mentions and issue links
defused so it can't ping anyone. A wrong key and an unknown report get the
same `404`. Ten replies a day per report. The report ID alone isn't enough:
it's printed in the issue.

The same reply sent again within ten minutes is posted once: the app tries
the service's other address when an answer takes too long, and gets the
comment the first try made.

A crash counted on an issue someone else's report opened keeps no key, so it
can't be replied to from the app. The answer to that report says
`reply: false`, and so does one for a text that was already filed under
another ID. Apps from before this ignore it.

The apps read the replies themselves from GitHub's public API.

## Crashes already fixed

`.github/known-crashes.json` on `main` lists crashes a release fixed:
`[{ "sig": "b3af6c6e31db", "issue": 482, "fixed_in": "0.1.7" }]`, 16 KB at
most. The apps' crash card checks its crash against it and offers the
update instead of a report. Add an entry when a release fixes a crash
issue; only the version is read, and only when it's plain digits.

## What it keeps

Nothing about the sender. Reports per sender per day are counted by a hash
of the address (for IPv6, its first 64 bits) with that day's random salt, and both are deleted the next
day. So are the numbers for the wider network it's in (the first 48 bits, or 24 for
IPv4): its reports today and how many had to wait, by a hash with the same salt, and
that it added details to a crash's issue, by a hash of that one and the issue. The queue
doesn't say where a report came from. Installs' count IDs are kept only as keyed hashes, apart from
everything else, for 30 days (see the daily count above). Report text is stored only while a report waits in the queue (at most
7 days); after that it lives only in the issue. Which report went to which
issue is kept for 90 days, so a resend isn't filed twice, with the hash
of its reply key and of its last reply. A report's ID is also noted for a day as it comes in,
so one sent to both addresses at the same moment is filed once. Replies a report had today are counted, and the count is
deleted the next day.

## Abuse limits

- **Proof of work.** The app hashes the request body, then finds a counter
  `n` so that SHA-256 of `<body hash hex>|<time>|<n>` starts with 20 zero
  bits (about a second on a phone), and sends `X-Proof: <time>.<n>`. It's
  checked before anything is stored or sent to GitHub, and is valid for
  10 minutes.
- 5 reports a day from one sender: an IPv4 address, or an IPv6 /64 network.
- 15 reports a day from one IPv6 /48 network, 10 of them in the queue, and 40
  and 25 for an IPv4 /24, where a mobile network has thousands of customers
  behind a few addresses. Past that the answer is `503`: the app keeps the
  report and sends it again later.
- 50 new issues a day in all. The rest wait in the queue and are filed the
  next day. A fifth of the day's issues, and of the queue's 500 places, is
  only for a sender's first report of the day.
- A strict schema: areas, versions, platforms and signatures from fixed
  lists or patterns, 64 KB at most, and no longer than GitHub takes once
  it's in its code fence.
- A waiting report GitHub refuses ten times is dropped.

## Issues it files

- The title is the area and up to 60 characters of the description, with
  anything that could mention, link or format removed.
- The report goes inside one code fence longer than any run of backticks in
  it, so nothing in it renders.
- Labels: `from-app`, `needs-triage`, `area:<area>`, and `crash` when there
  is a crash signature.
- A crash sent from the crash card whose signature already has an open
  issue is counted on that issue in one comment, edited in place, instead
  of opening another. If a repeat carries stack or diagnostic lines
  (`frames:`, `cause:`, `thread:`, `memory:`) not yet seen on that issue,
  the worker also posts it as a fenced comment, deduplicated in D1 by hash
  only, never report text. An issue takes three of them for each version that
  crashed, so a new release's are still taken, five a day in all, and one
  a day from the same network (/48, or /24 for IPv4). A report someone
  wrote always gets its own issue.

When GitHub fails, the report waits in the queue, and a sweep every 15
minutes files what's waiting.

## Pausing it

With `PAUSED` set, the service files and queues nothing. A new report gets
`503`, so the app keeps it (one, for up to 30 days) and sends it again later,
and a reply from the app gets the same. Reports filed before are still found,
and the daily count and the star count go on. What's already in the queue stays
there, but still no longer than its 7 days.

```sh
npx wrangler secret put PAUSED      # 1
npx wrangler secret delete PAUSED   # file again
```

It works within seconds, without deploying code. It's kept as a secret only
because a deploy leaves those alone. Empty, `0`, `false`, `off` and `no` mean
not paused.

## The star count

`GET /v1/stars` answers `{ "stars": 10500 }`: the repository's stars, down to
a hundred, for the website's GitHub button. The sweep asks GitHub once an
hour and writes them only when they pass another hundred. The website asks
through its own address (`/stars`), so its pages call no other site.

## Deploying

Once, as the repository owner:

1. **GitHub App** (done: NectarLink Reports, App ID 5845100, installed on
   this repository only as installation 183952957). Its only permission is
   Repository › Issues: Read and write, and its webhook is off. Generate a
   private key on the app's page.
2. **Labels.** `from-app`, `needs-triage`, `crash`, and `area:connection`,
   `area:app-windows`, `area:clipboard`, `area:audio`, `area:calls`,
   `area:files`, `area:notifications`, `area:other`.
3. **Cloudflare**, from this folder:

   ```sh
   npm ci
   npx wrangler login
   npx wrangler d1 create nectarlink-reports      # put its database_id in wrangler.toml
   npx wrangler d1 migrations apply nectarlink-reports --remote
   npx wrangler secret put GITHUB_APP_KEY < path/to/the-key.pem
   npx wrangler secret put STATS_KEY      # a long random string: the stats page's key
   npx wrangler secret put COUNT_KEY      # another long random string: keys the install hashes
   npx wrangler deploy
   ```

   Delete the `.pem` once the secret is in; a new key can be generated on
   the app's page any time, and old ones revoked there.

   A change that adds a migration (`migrations/`) needs it applied before
   the deploy: `npx wrangler d1 migrations apply nectarlink-reports --remote`
   applies the ones not applied yet. Changing `COUNT_KEY` later starts the
   distinct-install figures over for 30 days.

   Migrations only add, so the version before keeps working on the newer
   database: to go back, `npx wrangler rollback`, and leave the database as
   it is.
4. The Worker is served on `https://reports.nectarlink.org` (the custom domain
   route in `wrangler.toml`, which requires the `nectarlink.org` zone in the
   same Cloudflare account with no conflicting DNS record for `reports`).
   `workers_dev = true` stays enabled so older released apps keep working and
   newer apps can fall back to `https://nectarlink-reports.nectarlink.workers.dev`
   if the custom domain can't be reached. Both addresses live in
   `core/nectarlink-core/src/diag/send.rs` (`REPORT_SERVICE` and
   `REPORT_SERVICE_FALLBACK`).

## Testing

```sh
npm ci
npx tsc --noEmit
npx vitest run
```

The tests run in the Workers runtime with a real D1 database and a fake
GitHub.
