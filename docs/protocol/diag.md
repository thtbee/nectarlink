# Problem reports and the link test (v1)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A device making a problem report (**Report a problem** on either app) asks
each connected paired device for its part, so one report covers both ends.
Messages travel on the session's control stream ([protocol v0](v0.md) §4).

## 1. Capability

| Capability | Offered by | Meaning |
|---|---|---|
| `diag.report` | Both | Answers `diag.ask` |
| `diag.link` | Both, since 0.1.7 | Answers link test streams (§4) |

A device without `diag.report` isn't asked; the report then holds only what
it shared when pairing. A device without `diag.link` gets the link test's
pings only, which every version answers.

## 2. Asking

```
t = "diag.ask"   id = n   { log, just_now, nonce }
t = "diag.part"  re = n   { facts, checks, health, crashes, log }
t = "diag.log"            { ask, declined?, lines }      // later, only with log
```

**`diag.ask`** asks for the device's part. `just_now` asks for the log of
the last few minutes (plus warnings and errors from the last day) rather
than the newest lines. `nonce` is a random number echoed in `diag.log`.

**`diag.part`** comes back at once, with no one asked:

| Field | Holds |
|---|---|
| `facts` | `app_version`, `channel`, `install`, `os`, `arch`, `hardware` (a phone's maker and model, a PC's graphics cards and their driver versions), `extra` (`[name, value]` from fixed lists: battery saver, standby bucket, assist listing) |
| `checks` | `[check, outcome]`: notification access, battery restrictions, permissions, how often Android ended the app in the background |
| `health` | Up to 14 days of feature outcome counts |
| `crashes` | Up to 5 crash records: signature, kind, where in NectarLink's code, the fixed part of the message, version, time. From a phone since 0.1.7, optionally also `frames` (where, with line numbers), `cause` (the root cause's top frames in any code, with line numbers), `build` (the version code) and `memory` (after running out of memory: the Java heap's limit, size and free space, the native heap and the binder proxy and thread counts). From a PC since 0.1.7, `memory` also after the system refused a new thread: the process's threads, handles and private memory, and the system's free and total commit and memory load; since 0.1.8 also after the I/O driver failed, with the process's non-paged pool and the whole PC's non-paged pool and handles; older devices leave them out and ignore them |
| `log` | `not_asked`, `asking` (its user is being asked) or `busy` (asked less than a minute ago, so not asked again) |

None of it holds names, messages, files, numbers or addresses.

**`diag.log`** follows `asking`, only after the user of the device that was
asked taps **Share** (or **Don't share**: `declined`, no lines). A device
asks its user at most once a minute per asking device, and the request
lapses after a minute. A `diag.log` whose `ask` doesn't match a request in
flight to that device is dropped. The lines are the same private activity
log the device keeps for itself ([privacy](../guide/privacy-and-security.md)).

## 3. Limits

A receiver keeps at most 32 checks, facts and hardware lines, 14 days of
health, 5 crashes, and 200 characters per value; at most 400 log lines and
24 KiB of log, newest kept, one line each. It treats every value as text
from the other device: folders and addresses in it are hidden as in its
own log.

Errors: `UNSUPPORTED` when the device doesn't answer for reports.

## 4. Link test

A device measuring its connection to a paired device (the PC's **Test the
connection**, `nectarlink link-test`) does it on the path the connection
uses at that moment.

**Round trip.** `ping` / `pong` on the control stream ([v0](v0.md) §4),
one in flight at a time, at least 20 ms apart: up to 50 pings, for at most
3 s. A ping unanswered after 2 s counts as lost. The median and 95th
percentile are reported.

**Throughput.** Only with a peer offering `diag.link`, never over
Bluetooth, and through a relay only when the user asks for it (that may
be mobile data). One stream each way, opened by the measuring device:

```
stream header   { svc: "diag", op: "sink" | "source", v: 1 }
t = "diag.link.ask"    { ms }       // opener → receiver
t = "ok"                            // receiver → opener, or an error
… zeros …                           // sink: opener → receiver; source: receiver → opener
t = "diag.link.done"   { bytes }    // sink only: receiver → opener, after the opener finishes
```

- **`sink`**: the opener sends zeros for `ms` and finishes the stream. The
  receiver reads and drops them and answers `diag.link.done` with how many
  bytes arrived. Upload speed is those bytes over the time from `ok` to
  `diag.link.done`.
- **`source`**: the receiver sends zeros for `ms` and finishes. The opener
  counts them; download speed is the bytes over the time from `ok` to the
  end of the stream.

The data starts only after `ok`, so a refusal costs nothing. The raw bytes
follow the last frame directly, without framing.

**Limits.** `ms` is 1 to 5,000 (the apps ask for 2,000); a different value
is answered with `BAD_MESSAGE`. A stream carries at most 128 MiB: the
sending side stops there, and a receiver stops reading a sender that goes
past it. A receiver gives up 2 s after `ms` has passed. A side that stops
reading does so with code 15. A device answers one link test stream per
device at a time and refuses another with `BUSY` while one runs.
