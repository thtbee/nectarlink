# libopus

The desktop app decodes a phone's sound sent as Opus (#1043) with libopus
1.3 (https://opus-codec.org). It isn't kept here: the `audiopus_sys` crate
carries its source, and the build compiles it and links it into the app
statically (see `core/nectarlink-core/Cargo.toml` and `.cargo/config.toml`).

`COPYING` is libopus' license, copied from that source. Its terms ask for the
notice to go with every binary that includes libopus, so `cargo xtask notices`
puts it in the third-party notices of every desktop package.
