// SPDX-License-Identifier: MPL-2.0
//! The integration tests, in one test binary: each file used to link its own
//! executable against the whole core (iroh, the TLS stack, SQLite) (#1053).

mod events;
mod gateway;
mod registry;
mod two_nodes;
