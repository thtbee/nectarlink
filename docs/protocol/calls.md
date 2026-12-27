# Calls service (protocol v0)

> Status: **draft.** Builds on [protocol v0](v0.md); breaking changes are
> allowed until v1. License: CC BY 4.0.

A phone tells its PCs about its calls: who's calling, when it's answered,
and when it ends. A PC can answer, decline or silence a ringing call,
hang up, mute, switch to the speaker, hold, press keypad keys and change
the volume of the call in progress, browse recent calls, and ask the phone
to call a number. With `call.audio`, the call in progress can also sound
on the PC: the other party from its speakers, its microphone into the
call (§2.6).

## 1. Capabilities

| ID | Offered by | Meaning |
|---|---|---|
| `call.state` | phone | Reports its calls (needs the phone permission) |
| `call.control` | phone | Answers, declines, silences and hangs up calls, and changes their volume, when a PC asks |
| `call.incall` | phone | Also mutes, switches to the speaker, holds and presses keys on the call in progress, and reports those `controls` |
| `call.log` | phone | Lists recent calls (needs the call log permission) |
| `call.dial` | phone | Places a call (or opens the dialer with the number filled in) when a PC asks |
| `call.sims` | phone | Lists the SIMs it calls with, and places a call on the one a PC picks |
| `call.audio` | phone | Carries the call in progress's sound to a PC and the PC's microphone into the call (§2.6) |
| `call.audio.test` | phone | Plays a PC's test sound on its speaker and sends it back, with no call (§2.6.1) |
| `call.audio.app` | phone, PC | Carries an app's voice chat to a PC (§2.7) |
| `call.show` | PC | Shows calls, recent calls and the dialer, and wants `call.log.changed` |

A phone reports calls and answers call requests only for PCs that offer
`call.show`, and only while both devices allow it (the `calls` device
toggle, on by default, on each side).

## 2. Messages

On the control stream.

```
t = "call.state"            b = {
  id:        text,      // The phone's ID for this call: 1 to 64 bytes, the same in each of its messages ("" with "none")
  state:     "ringing" | "active" | "ended" | "none",
  ? incoming: bool,     // Default true; false for calls the phone's user made
  ? number:  text,      // At most 256 bytes, when the phone knows it
  ? name:    text,      // The contact's name, when the number is a contact
  ? photo:   bytes,     // The contact's photo, a JPEG of at most 64 KiB, with "ringing"
  ? missed:  bool,      // With "ended": it rang and nobody answered (default false)
  ? app:     text,      // The app the call is in ("WhatsApp"), when it isn't a phone call; answered, declined and ended through the app (its sound can move as in §2.7)
  ? quiet:   bool,      // With "ringing" and a missed "ended": the phone's Do Not Disturb keeps this call from ringing (true), or lets it ring through (false); absent from phones before it
  ? silenced: bool,     // With "ringing": the phone's ringer stopped (its volume key, or a PC's "silence") while the call still rings for the caller; absent when false and from phones before it
  ? since:   int,       // With "active": when it was answered, in Unix milliseconds
  ? controls: {         // With "active", from a phone offering call.incall
      ? muted:    bool,     // The phone's microphone is muted
      ? speaker:  bool,     // The sound is on the speaker
      ? held:     bool,     // The call is on hold
      ? can_hold: bool,     // The call can be held
    },
}
t = "call.action"  id = n   b = {
  id:      text,
  action:  "answer" | "decline" | "silence"
         | "mute" | "unmute" | "speaker" | "earpiece" | "hold" | "unhold"
         | "dtmf" | "volume_up" | "volume_down",
  ? digit: text,        // With "dtmf": one of 0 to 9, * and #
}
t = "ok"           re = n

t = "call.log"          id = n   b = { ? before: int, limit: uint }          // 1 to 100
t = "call.log"          re = n   b = { entries: [ call_entry ] }             // newest first

t = "call.log.changed"           b = {}                                      // phone → PC

t = "call.dial"         id = n   b = { number: text, ? sim: text }       // sim: an id from call.sims
t = "ok"                re = n

t = "call.sims"         id = n   b = {}
t = "call.sims"         re = n   b = { sims: [ { id: text, label: text } ], ? default: text }

call_entry = {
  id:        text,
  number:    text,      // Who called, or who was called ("" when withheld)
  ? name:    text,      // The contact's name, when the number is a contact
  direction: "incoming" | "outgoing" | "missed" | "rejected",
  date:      int,       // When the call started, in Unix milliseconds
  duration:  uint,      // Seconds on the call (0 when missed or not answered)
  ? photo:   bytes,     // The contact's photo, a JPEG of at most 16 KiB
}
```

### 2.1 `call.state`

Sent when a call starts ringing (and again when the phone learns more,
such as the number), when it's answered, whenever its `controls` change,
and when it ends. Not answered. A PC that connects during a call gets its
latest `call.state` right away; with several going on (the phone's own, and
those in apps), one for each, the one the phone is on last.

`ended` is for the call with its `id` only: another call shown goes on. When
the call the phone was on ends and another one goes on (a phone call that rang
during an app's call was declined, say), the phone sends that one's
`call.state` again. PCs from before 0.1.8 took any `ended` as the end of
whatever they showed, and show it again then. A phone from before 0.1.8
forgets the app's call when another one rings over it, and names only its
latest call to a PC that connects; so a PC takes a call from an earlier
connection as over when the phone reports the end of another call without
having named it again.

A PC that connects while the phone has no call gets `state: "none"` with an
empty `id` instead. A call the PC still shows from before is over: its
`ended` was lost with the link, which can come back before the PC noticed
it drop. PCs from before `none` find it invalid and ignore it.

A PC also takes a call it shows as over when the phone answers its
`decline` with `NOT_FOUND`: the phone has no such call.

`controls` is there only while the phone can change them: a PC shows
mute, speaker, hold and the keypad only then.

`silenced` comes with a `ringing` call once the phone's ringer stopped
for it while it still rings for the caller: the user pressed the phone's
volume key, or a PC sent `silence`. Every PC then stops its own ring and
keeps showing the call, which can still be answered or declined. The
phone says it again in each later `ringing` report of that call, and to
a PC that connects while it rings. PCs from before it ignore the field
and go on ringing, as before. A phone tells by Android's playback
callback (the ringtone player stopping while the call rings, with no
permission) and, while its calling companion is bound, by Telecom's
`onSilenceRinger`; a phone set to vibrate or silent plays no ringtone,
so only the companion can tell there.

A call that was declined, on the phone or from a PC, ends without
`missed`.

### 2.2 `call.action`

- `answer`: answers the ringing call; the conversation happens on the phone.
- `decline`: declines the ringing call, or hangs up the active one.
- `silence`: stops the phone ringing; the call still rings for the caller.
  How depends on what the phone may do: Telecom's own silencing (the
  phone app, or a system build); with `Elevated`, a press of the volume
  key, which Android takes as silencing a ringing call; else the ring
  stream muted for that call (unmuted when it ends), which some phones
  allow only with Do Not Disturb access. `Assist` adds nothing here: an
  accessibility service can't press volume keys. When it worked, the
  phone reports the call `silenced` to every PC.
- `volume_up`, `volume_down`: the active call's volume (`call.control`).
- `mute`, `unmute`, `speaker`, `earpiece`, `hold`, `unhold`: as named, on
  the active call (`call.incall`). The new state comes back in
  `call.state`.
- `dtmf`: plays the keypad tone `digit` on the active call (`call.incall`).

Errors: `NOT_FOUND` when `id` isn't a call going on, or the action
doesn't fit its state (`answer` and `silence` need it ringing; the others,
except `decline`, need it active); `DENIED` when calls are off for the PC;
`UNSUPPORTED` for an unknown action, a `dtmf` without a valid `digit`, or
when the phone doesn't offer the capability the action needs.

### 2.3 `call.log` and `call.log.changed`

`call.log` pages back through the phone's recent calls, newest first:
`before` is the oldest `date` already shown. A phone answers with fewer
items than `limit` when the answer wouldn't fit in a frame (v0 §3),
dropping the oldest.

The phone sends `call.log.changed` to connected PCs that offer `call.show`
when its call log changes (debounced). PCs then ask again for what they
show.

Errors: `DENIED` when calls are off for the PC, `UNSUPPORTED` when the
phone doesn't offer `call.log`.

### 2.4 `call.dial`

`call.dial` asks the phone to call `number` (1 to 256 bytes, not blank). With
`CALL_PHONE` permission the phone places the call directly
(`Intent.ACTION_CALL`); if that permission isn't granted, it opens the
dialer (`Intent.ACTION_DIAL`) with the number filled in. Once the call
starts, the phone reports it through `call.state`, so the PC's call card
and in-call controls work as for any call.

With `sim` (an `id` from `call.sims`, 1 to 64 bytes), a phone that offers
`call.sims` places the call on that SIM, or on its default if the SIM is
gone; phones from before `sim` ignore it. A PC sends `sim` only to a phone
that offers `call.sims`.

Errors: `DENIED` when calls are off for the PC, `UNSUPPORTED` when the
phone doesn't offer `call.dial`, `INTERNAL` when the phone couldn't start
the call.

### 2.4.1 `call.sims`

`call.sims` asks which SIMs (and calling apps, such as a SIP account) the
phone places calls with: at most 8, each with an `id` that stays the same
while the SIM is in and a `label` as Android shows it ("SIM 1 · Airtel"),
and `default` when the phone calls with one without asking. A phone set to
ask each time has no `default`, and Android would ask on the phone, where
nobody at the PC sees it, so the PC picks one: the user's choice for that
phone, else the first. With one SIM there's nothing to pick.

Errors: `DENIED` when calls are off for the PC, `UNSUPPORTED` when the
phone doesn't offer `call.sims`.

### 2.5 On Android

`call.control` needs the phone permission and the permission to answer
calls. `call.log` needs the call log permission. `call.dial` uses
`CALL_PHONE` to place the call directly, or opens the dialer when
`CALL_PHONE` isn't granted. `call.sims` needs `CALL_PHONE` and
`READ_PHONE_STATE`: it lists `TelecomManager.getCallCapablePhoneAccounts()`
and calls with `EXTRA_PHONE_ACCOUNT_HANDLE`. `call.incall` needs Android 12 or later and
the `MANAGE_ONGOING_CALLS` app-op, which lets Telecom bind NectarLink's
in-call service as a calling companion without it being the phone app.
Apps can't grant that app-op to themselves; NectarLink's Elevated mode
(Wireless debugging) grants it through the shell when it starts.

`call.audio` needs Android 13 or later and Elevated (§2.6).
`call.audio.test` needs neither: any phone with the app version that
added it offers it.

### 2.6 `call.audio.start` and `call.audio.stop`

Moves the call in progress's sound to the PC, and back:

```
t = "call.audio.start"  id = n  body = { id: "<call id>" }   // PC to phone
t = "ok"                re = n
t = "call.audio.stop"   [id = n]  [body = { ? reason: "lost", ? detail: "<text>" }]  // either way
t = "ok"                re = n                               // when it had an id
```

**`call.audio.start`** asks the phone to carry call `id`'s sound. The phone
answers `ok` once it can reach the call's sound, then opens the `downlink`
stream; the PC then opens the `uplink` stream. Errors: `DENIED` when calls
or the `call_audio` device toggle (on by default) are off for the PC, `NOT_FOUND` when `id` isn't the active call (a ringing
call can't move), `UNSUPPORTED` without `call.audio` or when the phone
can't reach the call's sound after all (its audio HAL doesn't allow it).

**`call.audio.stop`** gives the sound back to the phone: from the PC, the
phone stops carrying it; from the phone (its user tapped Back to phone),
the PC stops playing and recording. Ending either stream means the same.
The call ending ends both streams.

A phone that stops carrying the sound by itself while the call goes on (its
system stopped letting it reach the sound) sends `reason: "lost"`, and the
PC tells its user the sound went back to the phone and why, rather than
going quiet. The body is optional: older phones send none, older PCs ignore
it, and a reason a PC doesn't know reads as a plain stop. That call then stays
on the phone, which says so too: a `call.audio.start` for it again gets
`UNSUPPORTED` without the phone trying, since it would only flip back. The
next call tries afresh.

With `reason: "lost"`, newer phones add `detail`: what the phone saw of it,
such as which way to the call's sound failed and how (`nothing left to hear
the call with: REDIRECTED: read error -6 DEAD_OBJECT; ...`). It is one line of
at most 512 bytes, for the PC's log only; a PC logs none that is longer or
holds control characters. Older PCs skip it, and older phones don't send it.

A phone doesn't wait for QUIC's idle timeout to notice a PC that went quiet: it
takes the sound back when the link goes offline, and when the PC's `uplink`
stops delivering packets for 3 seconds (10 seconds, at the start, for a PC still
opening its microphone). A PC records without pause while it has the call, so a
gap means the link is gone. After a gap, the phone also sends `call.audio.stop`,
which reaches the PC if the link comes back.

Each direction is its own bidirectional QUIC stream, written one way with
the packets of the [webcam stream](webcam.md) §3, a `config` packet
(`{ codec: "pcm_s16le", rate: 16000, channels: 1 }`) first, then sound:

| Header | Opened by | Carries |
|---|---|---|
| `{ svc: "calls", op: "downlink", v: 1 }` | phone | The other party, for the PC's speakers |
| `{ svc: "calls", op: "uplink", v: 1 }` | PC | The PC's microphone, for the call |

A PC takes a `downlink` stream only while it asked that phone for the
call's sound; a phone takes an `uplink` stream only while it offers
`call.audio` or `call.audio.app`. Any other format, or a stream nobody asked for, is reset
with code `14`, as is a stream that stops.

While the sound is on the PC, the phone shows an ongoing notification
saying so, with a **Back to phone** button.

**On Android**: only the shell user holds `CALL_AUDIO_INTERCEPTION`, so
NectarLink's Elevated helper reaches the call's sound: an `AudioRecord` on
`VOICE_DOWNLINK` and an `AudioTrack` with `USAGE_CALL_ASSISTANT`, both in
call redirection mode `PSTN` (what `AudioManager`'s
`getCallDownlinkExtractionAudioRecord` and
`getCallUplinkInjectionAudioTrack` build). That needs the phone's audio
HAL to have the telephony Rx and Tx devices
(`isPstnCallAudioInterceptable`), which is up to the phone's maker. The
phone checks it each time Elevated starts and offers `call.audio` only
when it holds.

Some phones pass that check but refuse or drop those streams once a real
call runs. The helper then falls back, at the start and whenever one stops
mid-call: for the other party to the plain `VOICE_DOWNLINK` source, then
`VOICE_CALL`; for the PC's voice to `USAGE_CALL_ASSISTANT` without
redirection. A fallback source that brings only exact silence for 3 seconds
counts as stopped. A stream stopping is never taken for the call ending, and
the helper never ends the sound by its own look at the call: on some phones
Telecom asked as the shell, and the audio mode, say no call once the sound is
redirected. The app, which asks Telecom (`isInCall`) with its own
permission, ends it when the call ends. When nothing works any more while
Telecom still has the call, the phone sends `call.audio.stop` with
`reason: "lost"`.

#### 2.6.1 `call.audio.test.start` and `call.audio.test.stop`

A PC's **Test call audio** (Settings › Camera & Audio › Calls through
this PC) checks the sound path of a call with no call: the PC's microphone
goes to the phone, which plays it on its speaker and sends it straight
back, and the PC plays what returns on its call output. It reuses the packets and format of §2.6
and nothing else of it:

```
t = "call.audio.test.start"  id = n          // PC to phone, no body
t = "ok"                     re = n
t = "call.audio.test.stop"   [id = n]        // either way
t = "ok"                     re = n          // when it had an id
```

The PC asks only a phone that offers `call.audio.test`; to any other the
test runs on the PC alone (it records, then plays back). The phone answers
`DENIED` when calls or the `call_audio` toggle are off for the PC,
`UNSUPPORTED` without the capability, and `BUSY` while a call rings or is
under way on the phone, or a call's sound is on a PC (the test would cut
into it). A call's sound always wins: a `call.audio.start` from the PC
ends its test, and a phone that gets one ends the test too. The phone ends
a test by itself after 90 seconds, in case the PC never stops it.

After `ok` the PC opens the first stream, the phone the second:

| Header | Opened by | Carries |
|---|---|---|
| `{ svc: "calls", op: "test-uplink", v: 1 }` | PC | The PC's microphone, for the phone's speaker |
| `{ svc: "calls", op: "test-downlink", v: 1 }` | phone | The same packets, sent back as they came: `config` first, then each frame with its `time_us` unchanged |

The phone opens `test-downlink` when it has read the `config` packet of
`test-uplink`, so the PC measures the round trip from its own capture time
(`time_us` counts samples from the first one) to the packet's return, and
sound that never came back shows as a jump in `time_us`. A device takes
these streams only while a test is under way (after `ok`, until
`call.audio.test.stop` or a stream ends); any other, or a different format,
is reset with code `14`, as for a call's sound. The test has its own stream
ops and stop signals, so it never reaches a call's sound, and the call's
streams (`uplink`, `downlink`) never carry a test. Nothing is stored on
either device.

### 2.7 An app's voice chat

A voice chat in another app (a game party, WhatsApp, Discord...) is not a
phone call. A phone that can carry one offers `call.audio.app`, only while
Elevated can set up the audio policies; a PC that plays it offers the same.
The device's calls and call audio switches apply as in §2.6.

```text
call.audio.apps        PC → phone, request, no body
  reply: call.audio.apps {
    apps: [ { package: text, name: text } ]   // in a voice chat now, at most 16
  }

call.audio.app.start   PC → phone, request
  {
    ? package: text,   // an app from call.audio.apps
    ? call:    text,   // or the id of an app call from call.state
  }                    // exactly one of the two
  reply: ok, or error
```

The phone takes an app's sound only while that app is in a voice chat, on
both ways of starting; if it can't tell, it refuses. The helper checks this
itself before it registers the mixes.

From there it is §2.6: the same `downlink` and `uplink` streams, config
packets, 16 kHz mono 16-bit PCM and `call.audio.stop`. If the phone can't set
the sound up, it answers with an error and the PC says why. If the app leaves
its voice chat or stops sending while its sound is on the PC, the phone ends
it with `call.audio.stop` and reason `lost`, and the sound is back on the
phone.

On the phone, the Elevated helper finds the apps playing
`USAGE_VOICE_COMMUNICATION`, and registers two loopback audio policy mixes
for the chosen app's uid: one records its voice playback, one feeds its
`VOICE_COMMUNICATION` recording.

Not in this service:

- **Recording calls.** NectarLink doesn't record calls; `call.audio`
  only carries the sound while the call goes on.

## 3. Privacy

Numbers, names and photos are never logged (v0 §11). A call's sound
(§2.6) is never stored on either device: it's played and recorded only
while it moves, and the phone shows that it does.
