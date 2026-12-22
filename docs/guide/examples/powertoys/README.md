# Example: NectarLink from a launcher

`nectarlink-ptrun` is a small command-line program that shows how a Windows
launcher (PowerToys Command Palette or Run, Flow Launcher, Raycast) can talk to
NectarLink's [local API](../../../api.md). It isn't an extension you can install,
and it isn't part of NectarLink's downloads: build it, and have your own plugin
call it, or take from it what you need.

It has two commands. `query` prints a JSON list of things to show, `invoke` does
one of them.

## Try it

1. In NectarLink, open **Settings › Connection** and turn on **Local automation API**.
   NectarLink then writes the port and a random token to
   `%LOCALAPPDATA%\Nectarlink\api-token.json`, which the program reads.
2. Build it with [Rust](https://rustup.rs):

   ```powershell
   cargo build --release --manifest-path docs/guide/examples/powertoys/Cargo.toml
   ```

3. Ask for the list, with or without something typed:

   ```powershell
   nectarlink-ptrun query ""
   nectarlink-ptrun query "ring"
   nectarlink-ptrun query "https://example.org"
   ```

   Each item has a `title`, a `subtitle`, and the `action` and `arg` to pass to
   `invoke`. The last ones are recent items from the Timeline: a link opens on
   the phone, a file is sent again, copied text goes to the phone's clipboard.
4. Do one:

   ```powershell
   nectarlink-ptrun invoke ring
   nectarlink-ptrun invoke send-clipboard
   nectarlink-ptrun invoke camera photo
   nectarlink-ptrun invoke camera scan
   nectarlink-ptrun invoke send-url "https://example.org"
   nectarlink-ptrun invoke send-text "Hello from the PC"
   nectarlink-ptrun invoke send-file "C:\Users\Alice\Desktop\notes.pdf"
   ```
