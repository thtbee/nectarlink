# iroh, patched

This is [iroh](https://crates.io/crates/iroh) 1.3.0 by the n0 team (MIT OR Apache-2.0,
see `LICENSE-MIT` and `LICENSE-APACHE`, with parts from Tailscale under `LICENSE-BSD3`),
with three changes, marked "NectarLink patch" in the source. Everything else in `src/` is as
published, so a diff against the crate shows the whole patch. Only the examples and
integration tests are left out.

## A connection that can rest

`Connection::set_rest` gives a connection's paths another timing for a while: how long one
is silent before this side sends a PING, and how long before it gives the path up.

iroh sends a PING on every path after 5 s of silence and gives a path up after 15 s. noq, the
QUIC underneath, can change both for each open path at any time (`Path::set_keep_alive_interval`,
`Path::set_max_idle_timeout`), but iroh neither passes that on nor lets the transport config go
past its own values (`endpoint/quic.rs`, "clamping" and "ignoring user supplied value"). Up to
1.7.0 that hasn't changed. To a phone whose screen is off, each of those packets is a wake-up:
over 700 an hour on a link nobody uses (#1729).

What the patch does:

- `socket/remote_map/remote_state/path_watcher.rs`: `PathRest`, kept beside the list of open
  paths. Setting it times every path in the list, under the list's lock; a path that opens
  later gets the same (`rest_new_path`). Ending the rest gives them iroh's own values back and
  sends one PING each, as noq starts the keep-alive's timer only with a packet.
- `socket/remote_map/remote_state.rs`: a new path asks for the rest's timing, and
  `check_connections` leaves a connection at rest alone. Otherwise iroh looks for a better path
  once a minute whenever the round trip is over 10 ms, which a sleeping phone's always is, and
  sends up to nine probes to each address for it.
- `endpoint/connection.rs`, `endpoint.rs`, `socket/remote_map.rs`: the method, and exports.

The core decides when a connection rests (`core/nectarlink-core/src/session/rest.rs`), and its
tests are there too, as nothing builds the tests of a patched crate.

## A path to an address that turns up later

`Connection::open_path` opens a path to one address on a connection that's up. iroh tries the
addresses it was given only while it connects. A USB cable plugged in later is a new address
that no hole punching finds, as it's this device's own end of a tunnel, so the connection
stayed on Wi-Fi (#1868). The change is one method in `endpoint/connection.rs` that passes noq's
`open_path_ensure` on; iroh hears of the new path from noq and handles it like any other.
`Connection::close_path` closes one, for a cable that was pulled: iroh would wait 15 s for an
answer on it before it chose another. `Connection::set_stays` keeps a connection from looking
for other paths: with "USB only" on, the side that dialed opened the other one's way over
Wi-Fi itself as the cable died, before it noticed. `Connection::handshake_confirmed` passes
noq's on, for the check of a new tunnel: closed any sooner, it could be gone before the other
device had it up. `Connection::addrs_remote_named` passes on the addresses the other device says
it has, which it sends for hole punching: on a phone's hotspot, the one among them that's the
hotspot's own is opened and kept (`core/nectarlink-core/src/hotspot.rs`).

## A device that's only reached one way

`PathSelector` has two more methods, which say yes unless a selector answers otherwise. With
`may_use`, nothing that looks for a device goes to an address that isn't allowed for it, and no
path is opened there. iroh remembers the addresses of earlier connections and sends the first
packets of a new one to all of them, whatever address it's told to dial. With `looks_around`, a
connection looks for no other path, and the other device isn't told this one's addresses.
`Connection::set_stays` can only be set once a connection is up, when iroh has looked already.
The core uses both for a device that's only reached over Bluetooth
(`core/nectarlink-core/src/path_choice.rs`). The change is in `socket/remote_map/remote_state.rs`.

## Updating

When the workspace moves to another iroh, copy that version's `src/`, `build.rs` and
`Cargo.toml` here (without its examples, tests and dev-dependencies) and make the change
again. Remove this directory and its line in the workspace's `[patch.crates-io]` once iroh
has a way to do this. `cargo tree -i iroh` shows whether the copy is in use; cargo warns when a
patch isn't.
