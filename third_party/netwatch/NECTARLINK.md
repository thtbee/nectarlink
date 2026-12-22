# netwatch, patched

This is [netwatch](https://crates.io/crates/netwatch) 0.19.3 by the n0 team (MIT OR
Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`), the crate iroh's UDP sockets come
from, with one small change, marked "NectarLink patch" in `src/udp.rs`. Its tests and
what only they need are left out.

## The change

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

## Updating

When `iroh` moves to another `netwatch`, copy that version here and make the change
again, or remove this directory and its line in the workspace's `[patch.crates-io]` once
iroh no longer drops these packets. `cargo tree -i netwatch` shows whether the copy is in
use; cargo warns when a patch isn't.
