# iroh, patched

This is [iroh](https://crates.io/crates/iroh) 1.3.0 by the n0 team (MIT OR Apache-2.0, see
`LICENSE-MIT` and `LICENSE-APACHE`; the parts derived from Tailscale are BSD-3-Clause, see
`LICENSE-BSD3`), with one change in `src/net_report.rs`. Every hunk is marked "NectarLink
patch". `Cargo.toml` is the one the crate ships, without its examples, integration tests and
dev-dependencies, and with `publish = false`.

## The change

The net report runs every 20 to 26 seconds. For QUIC address discovery (QAD) it keeps one
connection per address family open, meant to be reused by the next report, but in 1.3.0 it
never is: the connection's observer starts empty and only gets a value when the relay later
reports a different address, and it's cancelled with the losing probes. So every report dials
up to five relays again. The probes it abandons once it has enough answers get late handshake
packets from the slower relays, which the endpoint logs as `Ignoring connection: accepting
failed: ... authentication failed` (thtbee/nectarlink#852).

The patch:

1. Seeds the kept connection's observer with the first address.
2. Runs that observer until the connection is dropped or the endpoint shuts down, not until
   the round has enough answers, so it still sees the address change.
3. Reuses a kept connection only while it goes to the relay the last report preferred, and
   lets that relay's connection take the slot from another relay's. A report that reuses a
   connection only measures that relay, and iroh picks the preferred relay among the relays in
   the current report, so reusing a connection to another relay would move the home relay to
   it. A kept connection is also dropped when its address family goes away.
4. Checks that a kept connection still answers before reusing it: if nothing came in since the
   last report, it sends a PING and waits about three round trips (250 ms to 1 s). A
   connection that died quietly is redialled at that report instead of being trusted until the
   35 s idle timeout.

Full reports (every 5 minutes, and on major link or relay map changes) still dial every relay.

The tests at the end of `src/net_report.rs` need iroh's dev-dependencies, so they aren't built
here. To run them, copy this `src/` over the published crate (it ships its `Cargo.lock`, tests
and examples) and run there:

    cargo test --lib --features test-utils net_report::

## Dropping it

Upstream tracks this as n0-computer/iroh#4715; n0-computer/iroh#4400 (a long-running net
report) would replace it. When an iroh release reuses its QAD connections, remove this folder
and the `iroh` line under `[patch.crates-io]` in the workspace `Cargo.toml`. Until then, every
iroh upgrade means copying the new release here and applying the hunks again; `net_report.rs`
was unchanged from 1.3.0 to 1.5.0 apart from IPv6 relay URLs, so they carry over.
