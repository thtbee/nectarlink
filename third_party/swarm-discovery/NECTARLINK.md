# swarm-discovery, patched

This is [swarm-discovery](https://crates.io/crates/swarm-discovery) 0.6.6 by Roland Kuhn
(Apache-2.0, see `LICENSE-APACHE`), the mDNS under `iroh-mdns-address-lookup`, with one
change, marked "NectarLink patch" in the code. Its tests and examples, and what only they
need, are left out.

## Reading goes on after an error

Upstream reads into 1,472 bytes, and the first error from a socket ends the receiver, and
with it everything: the other receivers and the sender. On a busy network that happens on
Windows, which has errors for single packets:

- a packet larger than the room for it (WSAEMSGSIZE; Linux and macOS hand over its start);
- a packet sent from the socket that couldn't be delivered (WSAECONNRESET, WSAENETRESET).

`reading.rs` has room for the 9,000 bytes mDNS allows (RFC 6762 §17), goes on after those
at once, and after any other error in a moment. About five seconds of nothing but errors
still end it as before, so the core can start mDNS again.

A packet that couldn't be sent never ended anything: `socket.rs` logs it and goes on.

## Updating

`src/reading.rs` is new, and `src/receiver.rs` reads through it. The tests are in the core
(`node/tests/mdns_reading_tests.rs`), as nothing builds the tests of a patched crate. Once
upstream goes on after an error, remove this folder and its line in the workspace's
`[patch.crates-io]`.
