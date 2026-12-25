# Transfer speed

Why files between two devices move as fast as they do on Wi-Fi, how to measure it, and what was tried.
The settings are `TransportTuning` in `core/nectarlink-core/src/config.rs`; the congestion controller is
`core/nectarlink-core/src/congestion.rs`.

## What decides it

Files go over one QUIC stream, on the connection the two devices keep open for everything. The congestion
controller says how much may be on its way at once. Until 0.1.8 that was NewReno, and it had two problems on Wi-Fi:

- **A lost packet cost seconds.** NewReno halves what's on its way and adds back about one packet a round
  trip. LocalSend opens a new TCP connection for each file, but ours lives for hours: a packet lost while it
  was quiet left it slow at the start of the next file.
- **A small receive buffer loses packets.** The app asks for 7 MB for its UDP socket, and Linux and Android
  silently give no more than `net.core.rmem_max` (256 KB on the Android 16 emulator image). A burst that doesn't fit is
  dropped, and each drop halved the speed. TCP's buffers have a limit of their own.

The controller now is `Steady`. It looks at how long packets wait as well as at losses:

| | Nothing waits | 20 ms of waiting or more | Shortest round trip over 20 ms |
|---|---|---|---|
| Growth each round trip | an eighth | a thirty-second | one packet |
| A loss takes | an eighth | half | half |
| The doubling at the start ends | at a loss | at once | at a loss |

The last column is a relay, mobile data or the internet, and is NewReno's behaviour. A relay or an internet
path with a shorter round trip than that is treated as the home network.

## Results

Measured 2026-12-22 on an i7-14700HX, in an Android 16 emulator with a Wi-Fi network in software (below): 300 MiB,
three runs each, MB/s once moving (mean ± half the spread). "8 MB" and "256 KB" are the receive buffer
allowed. LocalSend is this app's own LocalSend client and server; the LocalSend app itself may differ. From the PC
to the phone. The way back is much the same, but NewReno reached 92.3 ±0.8 on `home` with 8 MB.

| Network | NewReno, 8 MB | NewReno, 256 KB | Steady, 8 MB | Steady, 256 KB | LocalSend |
|---|---|---|---|---|---|
| Both on Wi-Fi (`home`) | 70.6 ±14.2 | 46.2 ±1.4 | 91.7 ±0.5 | 86.1 ±2.0 | 94.3 ±0.3 |
| PC on a cable (`wired-pc`) | 87.0 ±18.9 | 52.6 ±2.7 | 108.8 ±0.3 | 107.7 ±0.7 | 111.6 ±0.7 |
| Weak signal (`far`) | 34.9 ±6.8 | 30.4 ±4.0 | 45.4 ±0.1 | 44.8 ±0.5 | 46.4 ±0.1 |
| 0.1 % lost singly (`loss-0.1`) | 6.9 ±0.1 | 7.0 ±0.1 | 55.1 ±3.5 | 46.3 ±2.9 | 8.6 ±0.4 |
| 0.1 % lost in bursts (`bursts-0.1`) | 28.7 ±8.3 | 25.2 ±3.6 | 88.9 ±1.5 | 80.1 ±3.0 | 34.3 ±9.9 |
| 1 % lost in bursts (`bursts-1`) | 7.5 ±0.4 | 8.0 ±0.6 | 66.6 ±2.2 | 56.4 ±2.4 | 6.7 ±0.9 |
| Out of order (`reorder`) | 5.9 ±0.1 | 5.9 ±0.1 | 55.9 ±0.8 | 55.3 ±1.5 | 83.6 ±14.2 |
| 60 ms pauses (`stalls`) | 63.5 ±13.0 | 40.1 ±1.2 | 84.0 ±0.6 | 77.0 ±1.4 | 85.1 ±2.5 |
| A short queue (`short-queue`) | 38.4 ±1.8 | 37.5 ±0.8 | 56.1 ±1.6 | 55.1 ±0.4 | 35.9 ±0.2 |

On `home` with 8 MB, from the PC to the phone:

| Files | NewReno | Steady | LocalSend |
|---|---|---|---|
| 20 of 50 MiB, total | 13.3 ±2.5 s | 11.6 ±0.1 s | 12.8 ±0.2 s |
| 2,000 of 20 KiB, total | 1.4 ±0.6 s | 0.85 ±0.02 s | 47 s |

**Delay.** The round trip of another app's small packets during a transfer, median / 95th percentile in ms. From
the phone to the PC, where NewReno was at full speed: NewReno 20.5 / 29.6, Steady 23.7 / 38.9, LocalSend
26.4 / 39.4. Clipboard text on the transfer's own connection: NewReno 24 / 37, Steady 29 / 43. Where NewReno was slow, it
added less: with a weak signal, from the PC to the phone, 19 / 31 against 46 / 77 for Steady and 59 / 82 for LocalSend.

**Beside a normal TCP download**, which gets about 95 MB/s alone (36 with the short queue). MB/s for the
transfer / what the download keeps:

| | NewReno | Steady | LocalSend |
|---|---|---|---|
| Same queue | 12 / 81 | 46 / 55 | 25 / 71 |
| A queue each | 36 / 59 | 47 / 56 | 50 / 56 |
| Same queue, a short one | 7 / 32 | 46 / 11 | 17 / 21 |
| A queue each, short ones | 31 / 28 | 41 / 25 | 28 / 27 |

So it shares evenly, except where both go through one queue of a few milliseconds: there it pushes the
download aside. Judging a loss by the longest wait seen so far didn't help that, and cost a third of the speed
on a network that loses packets.

**Mobile data** (50 Mbit/s, 50 to 70 ms): 60 MiB in 12.2 s with NewReno and with Steady, with the same delay. A
relay wasn't measured.

**On one PC over loopback** nothing changed: 453 to 494 MiB/s before, 479 to 493 after.

## What else was looked at

| | Worth |
|---|---|
| BBR3 | 6 to 7 MB/s on `home`, with five times the CPU time |
| Cubic | As NewReno within a few percent on `home`; drops more packets |
| Fewer acknowledgements (one in 10) | Within the noise |
| More patience before calling a packet lost | Nothing on `home` |
| Packets of 1,280 instead of 1,452 bytes | 5 % slower |
| No segmentation offload | 7 % slower, and twice the receiver's CPU time |
| Reading files for their digests before sending | About 0.1 s for 1,000 MiB on the PC. Not measured on a phone; the log says how long it took |

## Measuring

**The bench.** `bench_wifi` (`core/nectarlink-core/tests/transfer_bench/wifi.rs`) runs two real nodes in two
network namespaces with a model of one radio channel between them. It needs root on Linux or Android; its header lists
the settings. On a rooted emulator, after `adb root`:

```sh
cargo ndk -t x86_64 --platform 26 test --release -p nectarlink-core --features perf-tests --test transfer_bench --no-run
adb push <the binary> /data/local/tmp/bench
adb shell "cd /data/local/tmp && chmod 755 bench && setenforce 0 && NECTARLINK_LOOPBACK_ONLY=0 NECTARLINK_WIFI_AIR=home NECTARLINK_WIFI_WITH='default;newreno;localsend' ./bench bench_wifi --ignored --nocapture"
```

`bench_idle`, run the same way, counts the packets an hour on a link nobody uses, with the phone's screen on and off.

`/proc/sys/net/core/rmem_max` sets the receive buffer allowed. Run nothing else meanwhile.

**Two real devices.** The log has a line for each transfer that finished, on both sides: `files moved`, with the
speed (`mb_per_s`), the path (`Lan`, `Relay`…), the round trip, the packet size, and, on the sending side, the
packets lost and how often it slowed down for them (`slowed`). `files read before sending` has the time before that.

**Another controller, without a build.** Each device chooses for what it sends:

- **PC:** set `NECTARLINK_CONGESTION` to `newreno`, `cubic`, `bbr3` or `steady`, and start the app again.
- **Phone:** `adb shell setprop debug.nectarlink.congestion newreno`, then force stop the app and open it. An empty value
  (`''`), or restarting the phone, brings the default back.

The log's `transport` line at the start says which one is in use.

### Comparing with LocalSend on a phone and a PC

Both on the same 5 or 6 GHz Wi-Fi, the phone charging and its screen on, nothing else downloading. Use one video of
1 GB or more.

1. Send it from the phone to the PC with NectarLink three times, then with LocalSend three times. Note the
   seconds from the tap to done. Do the same from the PC to the phone.
2. Switch the sending device to `newreno` as above and send three times with NectarLink again. Switch back.
3. `adb shell cat /proc/sys/net/core/rmem_max` (some phones refuse).
4. Get the lines: `adb logcat -d -s Nectarlink | grep -E "transport|files moved|files read"` for the phone, and on the PC
   **Settings › Help and about › Open logs**.

| What you see | What it means |
|---|---|
| `steady` is faster than `newreno` and close to LocalSend | This was the cause |
| Both the same and slower than LocalSend, `slowed` near 0 | The network isn't the limit: look at the phone's CPU |
| `slowed` is high from the PC to the phone, and `rmem_max` is about 200000 | The phone's receive buffer overflows |
| `files read before sending` takes more than a tenth of the total | Reading first is worth changing |
| `path` isn't `Lan` | It didn't go over the Wi-Fi directly |
| `mtu` is under 1400 | A VPN or the router makes packets smaller |
