# swarm-discovery, patched

This is [swarm-discovery](https://crates.io/crates/swarm-discovery) 0.6.6 by Roland Kuhn
(Apache-2.0, see `LICENSE-APACHE`), the mDNS under `iroh-mdns-address-lookup`, with three
changes, marked "NectarLink patch" in the code. Its tests and examples, and what only they
need, are left out.

## Reading what a system's own DNS-SD service announces

An iPhone app may not send to the whole network itself: iOS announces it (Bonjour). A PC
has to read that to list the iPhone for nearby pairing, and upstream doesn't:

- Bonjour sets the cache-flush bit on every record that belongs to one device alone
  (RFC 6762 §10.2). It's part of the class field, so upstream takes those records for ones
  of another class and drops them.
- Asked for the names of a service, Bonjour answers with the name and puts where it is in
  the additional records. Upstream looks for the port and the TXT record among the answers
  only.
- It leaves a host's addresses out when it sent them a moment ago. The packet's sender is
  used then.
- It says goodbye with a lifetime of 0. Members of a swarm before 0.6.6 sent everything
  with that lifetime, so it counts only from a service that sets the bit.

One thing changes for members of the swarm too: a link-local IPv6 address
(`fe80::…`) is skipped, whoever announces it. The record doesn't say on which interface it
is, and without that it leads nowhere. A device that announces nothing else isn't found.

`receiver.rs` reads all of it. Nothing changes in what's sent: a packet with the bit set
couldn't be read by any NectarLink from before this patch.

## A busy network

Members of a swarm take turns: each query is answered by a few of them, and the more there
are, the less often each one asks and answers. A system's service answers every query and
knows nothing of turns. If its entries counted, a few iPhones would use up every round's
answers, and PCs and Android phones would find each other later or not at all.

So `heard.rs` keeps them apart. They aren't in the swarm's size, don't count as answers,
and hold for as long as they say themselves (two minutes at most) instead of for a number
of the swarm's rounds. At most 256 are kept, and at most 8 taken from one packet.
The swarm's own members are kept up to 4,096, which upstream doesn't limit. Of any more is
told each time they're heard, but not when they're gone.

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

`src/heard.rs` and `src/reading.rs` are new. `src/updater.rs` hands the first what it did
itself before, and `src/receiver.rs` reads through the second. The tests are in the core
(`node/tests/bonjour_tests.rs`, with packets recorded from Bonjour's own daemon, and
`node/tests/mdns_reading_tests.rs`), as nothing builds the tests of a patched crate.

Upstream has the first two and a part of the fourth point of the first section open as
rkuhn/swarm-discovery#36, which also sets the bit on what it sends: that must not be taken
over while NectarLink versions without this patch are around. Once upstream reads such
records, keeps them out of the swarm's pace and goes on after an error, remove this folder
and its line in the workspace's `[patch.crates-io]`.
