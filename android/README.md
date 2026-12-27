# NectarLink for Android

Kotlin + Jetpack Compose (Material 3) on top of the shared Rust core,
called through UniFFI (`core/nectarlink-ffi`).

## Build

From the repo root, run `./scripts/android-dev.ps1` to build one ABI, install it and tail NectarLink logs.

Needs the Android SDK (platform 37, NDK 30.0.16248370), Rust with the
Android targets, and `cargo-ndk`:

```
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
```

Then, from `android/`:

```
./gradlew assembleGithubDebug                    # phones + x86_64 emulator
./gradlew assembleGithubDebug -Pnectarlink.abis=x86_64 # emulator only (faster)
./gradlew testGithubDebugUnitTest testPlayDebugUnitTest testFdroidDebugUnitTest
./gradlew bundlePlayRelease assembleFdroidRelease  # the Google Play and F-Droid builds
```

There are three builds of the app, `github` (the default), `play` and `fdroid`:
[docs/technical/app-stores.md](../docs/technical/app-stores.md) says what each one
leaves out and how CI checks them.

Gradle builds the core with cargo-ndk (cargo profile `android`: release
optimizations, symbols kept for UniFFI and stripped when packaging) and
generates the Kotlin bindings from the built library. Both are generated
sources; nothing generated is checked in except the theme tokens
(`ui/theme/Tokens.kt`, from `cargo xtask tokens`). CI keeps a hash of the
bindings in `core/nectarlink-ffi/kotlin-bindings.sha256` and fails when they
change; after changing the ffi on purpose, run
`python core/nectarlink-ffi/check-bindings.py --update`.

## Licenses

Settings › Help and about › Licenses lists what the app is made with, each with its
license. The build puts it together: `cargo xtask notices --android` for the core, the
fonts and the icons, and the libraries from the variant's own classpath. A library
whose license isn't known stops the build; [`licenses/`](licenses/README.md) says what
to add.

## Layout

- `core/`: the bridge to the Rust core. `Core` owns the node and folds its
  events into `CoreState` (a pure reducer, unit-tested); `KeystoreKeyProtector`
  encrypts the identity key with a non-exportable Android Keystore key;
  `Ringer` rings on the alarm stream; battery and network monitors feed the
  core (Android doesn't let native code watch the network).
- `notifications/`: the notification listener (with the user's notification
  access) that hands notifications to the core for mirroring, and reads them
  (messaging-style content, actions, app icons); replies and actions from a
  PC run through `core/PhonePlatform`.
- `clipboard/`: sending text to the PC (share sheet, Quick Settings tile,
  the connection notification's button) through `SendActivity`, which reads
  the clipboard once it has focus, as Android requires; and writing text a
  PC sent. `SendActivity` also takes shared files.
- `files/`: opening files to send, publishing received files to
  Download/Nectarlink (MediaStore on Android 10+) or the folder the user
  picked (`ReceiveDestination`), and the transfer
  notifications with progress and Cancel.
- `media/`: this phone's media sessions for PCs (`PhoneMedia`, with
  notification access), and a PC's player in Android's media controls
  (`PcMedia`, a media session and its notification).
- `service/ConnectionService`: a "connected device" foreground service that
  keeps the phone reachable and holds the Wi-Fi multicast lock local
  discovery needs.
- `ui/`: pairing (QR scanner with CameraX + ZXing, no Google Play services;
  nearby pairing with a 6-digit code), home and settings. Bloom uses
  Material You colors from the wallpaper on Android 12+.

The identity lives in `noBackupFilesDir`, so it's never restored onto
another phone. `nectarlink://pair?...` links (a PC's QR code scanned with any
camera app) open the app and pair.

## Release & Signing

Release builds enable R8 code and resource shrinking (`isMinifyEnabled = true`,
`isShrinkResources = true` with `proguard-rules.pro` keeping JNA, UniFFI
bindings, Conscrypt, and the Elevated shell helper entrypoint).

No signing keys or passwords are stored in the repository:

- **Android:** set `NECTARLINK_KEYSTORE` (path to the `.jks` keystore, key alias
  `nectarlink`) and `NECTARLINK_KEYSTORE_PASSWORD` in the environment before
  running `./gradlew assembleGithubRelease`. In CI a job of its own signs the
  finished APK ([releasing](../docs/technical/releasing.md#signing)). When `NECTARLINK_KEYSTORE` is
  unset locally, `assembleGithubRelease` signs `app-github-release.apk` with the debug key,
  for testing only; never publish that build.
- **Windows:** `./scripts/package.ps1` builds `Nectarlink-<version>-x64-setup.exe`,
  and `.github/workflows/release.yml` publishes `SHA256SUMS.txt` alongside the
  release artifacts. The in-app updaters on Windows and Android take the SHA-256
  they check a download against from the channel's signed feed, which is made from
  those sums.

