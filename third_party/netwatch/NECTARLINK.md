# netwatch, patched

This is [netwatch](https://crates.io/crates/netwatch) 0.19.3 by the n0 team (MIT OR
Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`), the crate iroh's UDP sockets come
from, with two small changes, each marked "NectarLink patch". Its tests and what only
they need are left out.

## The changes

from, with two changes, marked "NectarLink patch" in `src/udp.rs`. Its tests and what
only they need are left out.

## Packets that were dropped

**It compiles for iOS.** libc leaves the routing socket's constants (`net/route.h`) out on
iOS since 0.2.190, because Apple's iOS SDK has no such header. The kernel's interface is the
same as on macOS, so `src/interfaces/bsd/macos.rs` defines them itself, as upstream does since
0.20.

**A busy connection's packets are sent.** `UdpSender::poll_send` waits for the socket to be
writable outside tokio's cooperative budget (`tokio::task::unconstrained`).

tokio lets a task do 128 things in one turn; after that everything it asks for answers
"not yet", also a socket with plenty of room. A connection that receives a lot spends
them all on incoming packets, then turns to sending. noq would keep the packet and try
again, but iroh (1.3.0, `socket/transports.rs`, "transport pending, dropped transmit")
drops it and says it was sent. So the side that receives a large file threw away most of
its own packets: 1,458 of them during one 300 MB file in the simulated network. Lost
acknowledgements are mostly harmless, but touches, sound and mirroring video had to be
sent again, and the congestion controller took each loss for a full network.

## A new socket on request

iOS takes the sockets of a suspended app away without telling it, and a suspended app
runs no code, so nobody notices when it's back. netwatch makes a new socket only after a
read or a send failed in a certain way, and iroh's `network_change()` only when the
addresses changed. If making it fails, iroh never reads from that socket again.

`handles_of(addrs)` gives `SocketHandle`s of the sockets this process has bound at those
addresses, which iroh's endpoint owns. `SocketHandle::replace` makes a new socket in
place of the old one, always, on the same port if it can; `received` counts what was
read, which tells whether the socket works. A socket that couldn't be made waits for the
next try rather than returning an error (for the endpoint's own retries: on iOS only).
Nothing changes for an app that doesn't ask for handles.

## Updating

When `iroh` moves to another `netwatch`, copy that version here and make the changes
again (0.20 has the first), or remove this directory and its line in the workspace's
`[patch.crates-io]` once iroh no longer drops these packets. `cargo tree -i netwatch` shows
whether the copy is in use; cargo warns when a patch isn't.
