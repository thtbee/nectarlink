# netwatch, patched

This is [netwatch](https://crates.io/crates/netwatch) 0.19.3 by the n0 team (MIT OR
Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`), the crate iroh's UDP sockets come
from, with three changes, marked "NectarLink patch" in `src/udp.rs`. Its tests and what
only they need are left out.

## Sending while busy

`UdpSender::poll_send` waits for the socket to be writable outside tokio's cooperative
budget (`tokio::task::unconstrained`).

tokio lets a task do 128 things in one turn; after that everything it asks for answers
"not yet", also a socket with plenty of room. A connection that receives a lot spends
them all on incoming packets, then turns to sending. noq would keep the packet and try
again, but iroh (1.3.0, `socket/transports.rs`, "transport pending, dropped transmit")
drops it and says it was sent. So the side that receives a large file threw away most of
its own packets: 1,458 of them during one 300 MB file in the simulated network. Lost
acknowledgements are mostly harmless, but touches, sound and mirroring video had to be
sent again, and the congestion controller took each loss for a full network.

## A socket that can't be bound again at once

After a network change iroh binds its sockets again: `UdpSocket::rebind` closes the old one
and binds the same address. Windows can still hold the old one at that moment ("Only one
usage of each socket address", 10048), and so can a process being started on Linux or macOS.
Upstream then leaves the socket closed for good, as only a socket marked as broken is bound
again and this one isn't. A PC could be reached by no phone until the app was restarted
(#1715), and an endpoint without a relay shuts down after eight failed reads.

Here a failed rebind marks the socket as broken and is tried again after 50 ms, then after
twice as long each time, up to 5 seconds, until it works or the socket is closed. A task
that reads waits for that, with a timer, as nothing else would wake it. Sends fail
meanwhile, as before. `UdpSocket::second_handle` is for the tests, which are in the core
(`node/tests/socket_rebind_tests.rs`), as nothing builds the tests of a patched crate.

Upstream: n0-computer/net-tools issue 200, with fixes proposed in 201, 235 and 270.

## Asking no router for its hardware address

On Windows `netdev` 0.45 calls `SendARP` for the router of every adapter each time it lists
them, though netwatch uses none of that. The router of a VPN or proxy in TUN mode (Clash,
Mihomo) never answers, which takes up to 3 seconds, and netwatch lists the adapters on a
thread of the runtime after every change of an address or route. With the same wait elsewhere
that stopped the PC's sound for seconds, every minute or two (#1803).

Here `netdev` is built without its `gateway` feature on Windows, `State::new` lists the
adapters on a blocking thread, and `HomeRouter` asks the routing table (`GetBestRoute2`).
Unlike before it also names a router that has no hardware address, so the port mapper may ask
a VPN's router for a port, and gets no answer.

## Updating

When `iroh` moves to another `netwatch`, copy that version here and make the changes
again, without those upstream has by then. Remove this directory and its line in the
workspace's `[patch.crates-io]` once it has all three. `cargo tree -i netwatch` shows whether
the copy is in use; cargo warns when a patch isn't.
