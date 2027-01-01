# mio, patched

This is [mio](https://crates.io/crates/mio) 1.2.6 by Carl Lerche, Thomas de Zeeuw and the
Tokio contributors (MIT, see `LICENSE`), as published on crates.io, with one change in
`src/sys/windows/selector.rs`, marked "NectarLink patch" in the code.

## A zero-handle AFD completion does not report the request

On Windows 11 26H2 (build 26300.10251), a poll on an mDNS UDP socket can complete with
success and `number_of_handles = 0`, while `handles[0].events` still holds the event mask
that `update` wrote there. Upstream treats those bits as reported events and immediately
polls the socket again. NectarLink hit this on its IPv4 and IPv6 mDNS sockets: one core
spun in `NtDeviceIoControlFile`, at about 250,000 other I/O operations and 8 MiB per second.
On that PC the trigger was AdGuard for Windows' network-filtering driver
(`adgnetworksockdrv`, in Driver filtering mode): stopping AdGuard stopped the spin, and
starting it again reproduced it with Kaspersky's services stopped.

The patch ignores `POLL_LOCAL_CLOSE` on a zero-handle completion. It also ignores the event
bits if they are exactly what was asked for, `submitted_evts` (`user_evts | POLL_LOCAL_CLOSE`,
stored separately from `pending_evts` when `update` writes `handles[0].events`). `cancel`
clears `pending_evts` but leaves `submitted_evts` alone, so a completion that arrives after
cancellation is still recognized as an echo. Other values keep their non-close events. With
it, a debug build on the affected PC received and answered an injected mDNS query, then used
0.031 s of CPU over the next 10 s, with other I/O at idle levels (24 operations/s, 1.4 KiB/s).

Upstream report: [tokio-rs/mio#2082](https://github.com/tokio-rs/mio/issues/2082).
Downstream report and measurements:
[offhive/nectarlink#1778](https://github.com/offhive/nectarlink/issues/1778).

## Updating

Once upstream handles a zero-handle completion without reporting the request or closing
the socket, remove this folder and the `mio` line in the workspace's `[patch.crates-io]`.
