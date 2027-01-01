# Releasing

How a version of NectarLink gets from `main` to people's devices, and how the
apps update themselves afterwards.

## What a release is

A GitHub release with these files, all built by `build.yml` and attached
by the `Release` workflow's draft job:

| File | Built by |
|---|---|
| `Nectarlink-<version>-x64-setup.exe` | The `windows` job: `scripts/package.ps1`, then a check that it installs and uninstalls. `windows-upgrade` checks that it updates 0.1.7 and the last release |
| `Nectarlink-<version>-arm64-setup.exe` | The `windows-arm64` job: cross-compiled and packaged via `scripts/package.ps1 -Arch arm64`. `windows-arm64-start` installs it on an ARM machine, opens the window once and quits (`scripts/smoke-start.ps1`) |
| `Nectarlink-<version>-macos-universal.dmg` | `macos-build` compiles the app for Apple silicon and Intel side by side, `macos-app` joins them (`desktop/packaging/macos/build-dmg.sh`), and `macos` signs and notarizes it when the Apple secrets are set (see Signing), then checks that it launches |
| `nectarlink_<version>_amd64.deb`, `nectarlink-<version>-1.x86_64.rpm`, `Nectarlink-<version>-x86_64.AppImage`, its `.AppImage.zsync`, `Nectarlink-<version>-linux-x86_64.tar.gz` | The `linux` job's x86_64 build (Ubuntu 24.04), which checks that each package starts and that `install.sh` installs and removes it |
| `nectarlink_<version>_arm64.deb`, `nectarlink-<version>-1.aarch64.rpm`, `Nectarlink-<version>-aarch64.AppImage`, its `.AppImage.zsync`, `Nectarlink-<version>-linux-aarch64.tar.gz` | The `linux` job's aarch64 build, the same steps and checks on a native Ubuntu 24.04 ARM runner with Qt's `linux_gcc_arm64` (#356) |
| `Nectarlink-<version>-linux-aarch64-cli.tar.xz` | The `linux-arm64-cli` job runs `desktop/packaging/linux/build-cli-tarball.sh` on Ubuntu 24.04 ARM, checks the extracted binary and the example `node.toml`, and includes its GPL-3.0-or-later license and the headless node's systemd units |
| `Nectarlink-<version>-linux-x86_64-cli.tar.xz` | The same archive for x86_64, made by the `linux` job's x86_64 build after the packages (the .deb and .rpm also carry `/usr/bin/nectarlink` and the units) |
| `Nectarlink-<version>-plasma.plasmoid` | The widget for KDE Plasma, made by the `linux` job's x86_64 build (`desktop/plasma/pack.py`), for the AppImage. The other Linux packages have it inside |
| `install.sh` | The one-line Linux install, from `desktop/packaging/linux/install.sh` |
| `Nectarlink-<version>-android.apk` | The `android` job: a release build for 64-bit and 32-bit ARM. `android-signed` signs it with the release key and checks that each APK has the certificate installed apps have |
| `Nectarlink-<version>-android-arm64-v8a.apk`, `Nectarlink-<version>-android-armeabi-v7a.apk` | The same app with one processor's libraries only, about half the size. The app updates itself to the phone's own; apps up to 0.1.7 and the PC take the one above, so its name stays |
| `SHA256SUMS.txt` | The draft job, over every file above |

The Windows and Android jobs also make `Nectarlink-<version>-windows-x64-symbols.zip`,
`-windows-arm64-symbols.zip` and `-android-symbols.zip`: debug symbols and the R8 mapping, so crash
dumps and stack traces from that build can be read. They aren't on the release: they stay in
the run's `windows`, `windows-arm64` and `android` artifacts for 90 days, so keep a copy of a
stable release's before then.

A Windows crash outside Rust shows in a problem report as `native at <module>+0x<offset>`, with
`frames:` (each `<module>+0x<offset>`, innermost first) when the app could note them as it
crashed. `scripts/resolve-crash.ps1 -Run <run id> -Frames "<those lines>"` downloads that
run's symbols and names the function and line of each place in NectarLink's own modules
(`-Symbols <zip or folder>` for symbols already at hand, `-Arm64` for the Arm build). The
report's version says which run: the Nightly or release run that published it.

Qt comes from the copy CI saved, or is downloaded again when GitHub has dropped
that (`.github/actions/install-qt`). The download uses `aqtinstall` at a fixed
commit, its Python packages with fixed versions and hashes, and only takes
files that match the SHA-256 `download.qt.io` gives for them, whichever mirror
they come from (`.github/scripts/install_qt.py`).

Each app's updater needs its own file and `SHA256SUMS.txt`: it only
accepts an installer that `SHA256SUMS.txt` lists with a matching hash.
Each Windows updater picks the installer for its own architecture, and each
Linux install takes its own kind of package.

## Steps

1. **Version.** `Cargo.toml` (`[workspace.package] version`) is where
   it's set: the Windows app, the installer and the Android app
   (`versionName`, and `versionCode` derived from it) all read it. Use
   `MAJOR.MINOR.PATCH`; a pre-release such as `0.2.0-beta.1` is allowed, and
   `[workspace.metadata.release] name` gives the release a name. Also
   change the `version` of the path dependencies in
   `[workspace.dependencies]`, and add a `<release>` line for it to
   `desktop/packaging/linux/org.nectarlink.desktop.metainfo.xml`.
   `.github/scripts/set-version.sh <version>` does the Cargo.toml part and also
   writes `android/app/version.properties`, the copy F-Droid's update checker
   reads; the Android build stops if a release's two don't match. It also sets the
   KDE Plasma widget's (`desktop/plasma/package/metadata.json`), which CI checks.
2. **Changelog.** Give the version's heading in CHANGELOG.md its date, a
   summary paragraph before the first `###`, and a `### Downloads` table
   like the last release's. The `Release` workflow stops at once if one is
   missing or a link is to another version's file; try it with
   `python .github/scripts/release-notes.py check <version> CHANGELOG.md`.
   It can't tell whether the summary says what people must do themselves,
   such as what macOS asks after an update. What's new in the apps is built in from this file
   and, in Simplified Chinese, from docs/CHANGELOG.zh-CN.md, for Nightlies too; CI warns
   of lines without their Chinese. It shows the bold leads of the first five entries of each
   group (the phone counts its own and the PC's apart), so move what matters most to the top.
   The notes on GitHub, which the update feeds link to, are in English.
3. **Checks.** `./scripts/check.ps1 -Android` locally, and a green CI run on
   the commit to release. On main only the newest waiting push gets a run, so
   a commit in between may have none: tag the one that ran, or start CI by hand
   while the commit is the newest (`gh workflow run CI --ref main`), which
   counts the same.
4. **Device tests.** CI compiles the tests in `android/app/src/androidTest`,
   but they need Android itself. `android-emulator.yml` runs them on Android 12
   on main, after starting, updating and pairing the app: look for a green run
   of it on the commit to release, or start it by hand. For another Android
   version, start an emulator with Android 11 or newer and run them from
   `android/`:

   ```
   ./gradlew connectedGithubDebugAndroidTest -Pnectarlink.abis=x86_64
   ```

   Only with the emulator connected (`adb devices`): Gradle installs the app on
   every device it finds, and removes it with its data afterwards. A skipped
   test means the emulator lacks what it needs, such as a screen lock for the
   unlock keys.
5. **Tag and push.** `git tag v<version>` on that commit and push the tag.
   The `Release` workflow refuses a tag that doesn't match `Cargo.toml`. It
   builds with `build.yml`, the same workflow nightlies use.
6. **Review the draft.** The workflow creates a draft release whose notes
   start with a short summary paragraph, then this version's CHANGELOG.md
   section in a part that opens on a click (`release-notes.py`). The summary
   is the text under the version's heading in CHANGELOG.md, before its
   first `###`. Edit the notes if
   anything users must do is missing, check the files are there, then
   **Publish**, as the latest release and not as a pre-release (`channels.yml`
   does nothing for one). Publishing runs `channels.yml`, which waits for a
   reviewer and then points the stable feed at the release; installed copies on
   Stable see it within half a day, sooner when a paired PC tells its phone.
   [The order on the day](#the-day-of-a-release) is below.
7. **Crashes it fixes.** For each crash issue this version fixes, add
   `{ "sig": "<signature from the title>", "issue": <number>, "fixed_in": "<version>" }`
   to `.github/known-crashes.json` on `main`. An app that crashed that way then
   offers the update instead of sending another report.
8. **README.** Once the release is out, point its download table at the
   new files. It links straight to each one: the two Windows installers,
   the four Linux desktop packages for x86_64 and the four for ARM64, the ARM64 CLI archive, the APK, and the
   Mac DMG on a row of its own.
   Change the version in every link.

## Channels and nightlies

Installs follow a channel, picked in Settings: **Stable** (releases) or
**Nightly**. Each channel has a signed feed on the `channels` branch
(`stable.sig.json`, `nightly.sig.json`), carrying the newest build's version,
name, notes page, each file's download address and SHA-256, and its monotonic
`seq` and `signed_at` timestamp (`.github/scripts/write-feed.py`; the format
and verification are in `desktop/update/src/feed.rs` and
`core/nectarlink-feed-signature`). Current apps read only the signed
`<channel>.sig.json` feed with a conditional request (`If-None-Match`), so an
unchanged feed costs a few hundred bytes; they verify both Ed25519 and ML-DSA-65
signatures and the feed's `seq`/freshness, and never fall back to the GitHub
Releases API (which would bypass the signature). The unsigned `stable.json` and
`nightly.json` files are still published beside them for legacy 0.1.6 and older
installs, which read the unsigned feed and fell back to GitHub's latest release.
See the [security model](security-model.md#automatic-updates-and-release-verification)
for signing, key pinning, `seq`, and freshness details. A Nightly install reads
both channels' signed feeds, so it takes a release that's newer than its
nightly.

`nightly.yml` runs only when started by hand (Actions, or
`gh workflow run Nightly`, with `-f summary="..."` for the paragraph that
opens its notes; without one it's written from the commits). The iPhone app's commits stay out
of the notes, and of a canary's, until `IPHONE_APP_IS_OUT` in `release-notes.py` is true. When `main` changed (more than docs or the iPhone app) since
the last nightly and CI passed on it, it builds `<next>-nightly.N` with
`build.yml`, publishes it as a pre-release named for a flower
(`nightly-name.py`, "Golden Lavender"), points the nightly feed at it and keeps
the last six nightlies. `<next>` is the version in `Cargo.toml`, or the next
patch when that's already released; `set-version.sh` sets it for the build.
Run it by hand from the Actions tab (with **force** to build even if nothing
changed).

Right after a nightly or a release is out, start `update-check.yml`: a clean
Windows machine installs the version before it, runs its real update task and
has to end up as after a fresh install of the new one.

```
gh workflow run "Update check" -f from=v1.2.3-nightly.8 -f to=1.2.3-nightly.9
```

Version order: `1.2.3-nightly.N` comes after `1.2.2` and before `1.2.3`, and
`nightly.10` after `nightly.9`. Android's `versionCode` is
`major·10⁷ + minor·10⁵ + patch·10³ + build`, where `build` is N for a nightly
and 999 for a release; the Windows file and package versions end in the same
number, and Linux packages use `1.2.3~nightly.N`, which apt and dnf sort
before `1.2.3`. So a nightly install moves to the release when it's out, and
a phone can't go from a nightly back to an older release without
reinstalling.

### The second place

The apps ask `https://downloads.nectarlink.org` first, and GitHub for what it doesn't give, for a check
somebody waits for, and once a day. 0.1.8 asks it when GitHub doesn't give a feed or a file (from
nightly.11 on); versions before only know GitHub. It's a Cloudflare R2 bucket,
`nectarlink-downloads`, with

- `v<version>/<file name>`: every file the version's feed names, cached for a year;
- `v<version>/SHA256SUMS.txt`: the release's own list, checked against the feed first;
- `install.sh`: the newest stable release's, for people who can't open GitHub, cached for five minutes;
- `channels/<channel>.sig.json`: the same signed feeds as on the `channels` branch, cached for five minutes.

`.github/scripts/second-place.py` fills it, as the last step of `nightly.yml` and `channels.yml`: the
files first, each checked against the signed feed, and then the feed. By then everything on GitHub is
published, so a failure there makes the run red and changes nothing else: the apps still find the new version at
GitHub, most of them within a day. Do it again soon all the same. Afterwards it removes older
versions: the newest two releases, the newest two nightlies and what the feeds there name stay. A
version is 0.7 to 0.8 GB, and 10 GB are free.

It needs three secrets in the `feed-signing` environment: `R2_ENDPOINT`
(`https://<account ID>.r2.cloudflarestorage.com`), `R2_KEY_ID` and `R2_SECRET`, from an R2 API token that
may only read and write objects in this bucket. With none of them set the step says so and does nothing.

To do it again, after a failure or for a version that's out already:

```
gh workflow run "Second place" -f channel=nightly
```

It copies what the channel's feed on GitHub names now, and what's there already isn't sent again. For
stable, running `channels.yml` with the release's tag does it too, and signs the feed afresh. Check with

```
curl -sI https://downloads.nectarlink.org/channels/nightly.sig.json
```

which has to answer 200 without a redirect or a challenge page: the apps take neither.

**The repository has moved** from `thtbee/nectarlink` to `offhive/nectarlink`, in January 2027. The feeds go on
naming files and notes under `github.com/thtbee/nectarlink`, as `write-feed.py` writes them: apps up to
0.1.9-nightly.1 drop any other address. Later ones read their feeds from the new address and take files and notes under
either of the two, and no other. GitHub answers for the old address:
`raw.githubusercontent.com` directly, a release's file with a redirect on HTTPS, which every version
follows. That ends when somebody takes the old name. After that the apps take the files, and the feeds, from
the second place. Those from before 0.1.8-nightly.11 can't, and need the old address, so never make or fork a
repository called `nectarlink` under `thtbee`. Everything else links to the new one:
`.github/scripts/check_addresses.py` lists what may still name the old one, and CI fails for the rest.

The proof that a release's sums came from the release workflow doesn't move along: GitHub finds it only under
the repository's name at the time. `channels.yml` asks under the name of now, and for 0.1.7 and 0.1.8 it then
checks the copies in `.github/attestations` (`check-sums.sh`), so the stable feed can still be pointed at them.

### Canary

`canary.yml` builds `main` as it is, for people who want to try what landed
before a nightly. It runs twice a day (03:17 and 15:17 UTC) and builds the
newest commit CI has built and tested, when the apps changed since the last
canary (not for docs, `.github/`, the iPhone app or `tools/report-worker/` alone). Start one by
hand with `gh workflow run Canary` (`-f force=true` builds even when nothing
changed). The new files are uploaded as a draft before the old canary goes, so
its links keep working in the meantime.

A canary is the pre-release under the tag `canary`, replaced each time, with
fixed file names (`Nectarlink-canary-x64-setup.exe`, the APK, the DMG and the
Linux packages), so a download link keeps working. Its release notes start
with a warning that it's untested. No feed points at it and the apps never
offer it: its version is the last nightly's with build metadata,
`1.2.3-nightly.N+canary.<commit>`, which orders like that nightly. So it
installs over that nightly (same key, same Android `versionCode`), and the
next nightly or release updates it as usual.

## Signing

Everything is compiled first, in jobs without any key. Once all of it is
built, `android-signed` and `macos` in `build.yml` take the finished apps, sign
them and check them. Their secrets belong to an environment
(**Settings › Environments**), which the calling workflow names:

| Environment | Used by | Runs from | Waits for a reviewer |
|---|---|---|---|
| `canary-signing` | Canary, Nightly | `main` | No |
| `release-signing` | Release | tags `v*` | Yes, once per release |
| `feed-signing` | Nightly, Channels: the update feed's key. Those and Second place: the keys of [the second place](#the-second-place) | `main` and tags `v*` | Yes |

A secret in the environment is used before a repository secret of the same
name. The feed's signer is compiled in a job of its own too (`signer`).

**Android.** Release builds are signed with the key in `ANDROID_KEYSTORE`
(base64 of the `.jks`) and `ANDROID_KEYSTORE_PASSWORD`; the key's alias is
`nectarlink`. Both signing environments hold the same key, so a canary, a
nightly and a release install over each other. Android only installs an update
signed with the same key as the installed app, so:

- Keep an offline backup of the keystore and its password. If the key is
  lost, no existing install can ever be updated again; everyone would have to
  uninstall and reinstall.
- `build.yml` has the certificate's SHA-256, taken from 0.1.7's published
  APK, and stops before anything is published when a signed APK has another
  one. It's public: `apksigner verify --print-certs <apk>` shows it.
- Builds signed with the debug key (local `assembleGithubRelease` without
  `NECTARLINK_KEYSTORE`) can't update to or from official releases.
- To sign locally: set `NECTARLINK_KEYSTORE` to the `.jks` path and
  `NECTARLINK_KEYSTORE_PASSWORD`, then `./gradlew assembleGithubRelease`.

**macOS.** `desktop/packaging/macos/build-dmg.sh` builds a universal app
(`aarch64-apple-darwin` and `x86_64-apple-darwin`, joined with `lipo`), signs
every library, framework and executable inside out with a Developer ID
certificate, the hardened runtime and `NectarLink.entitlements` (Qt Quick's
JIT needs two of them), notarizes the app and the DMG with `notarytool` and
staples the tickets. `build.yml` does it when these secrets are set in the
signing environment, and falls back to an ad-hoc signature (the user must click "Open Anyway")
when they aren't, as on forks:

| Secret | What |
|---|---|
| `APPLE_CERT_P12` | Base64 of the **Developer ID Application** certificate with its private key, exported from Keychain Access as a `.p12` |
| `APPLE_CERT_PASSWORD` | The password the `.p12` was exported with |
| `APPLE_API_KEY` | Base64 of an App Store Connect API key (`.p8`) with the Developer role, which `notarytool` signs in with |
| `APPLE_API_KEY_ID` | That key's ID |
| `APPLE_API_ISSUER` | The issuer ID shown on App Store Connect's Keys page |
| `APPLE_HOST_PROFILE` | Optional. Base64 of the **Developer ID** provisioning profile for `app.nectarlink.desktop` with the **System Extension** capability, made for the certificate above. Without it the camera extension is in the app but macOS won't install it |
| `APPLE_VCAM_PROFILE` | Optional. Base64 of a provisioning profile for `app.nectarlink.desktop.camera-extension`; the extension works without one |

`desktop/vcam/macos/README.md` says how to make the profiles. With
`APPLE_HOST_PROFILE` set, the build fails rather than ship a camera
extension the app can't install.

The five signing secrets go together: the `macos` job stops when only some
of them are set, or a profile is set without them. With all five, the script
runs with `REQUIRE_SIGNING=1`, so a rejected notarization fails the build
instead of shipping an unsigned app. To sign on your own Mac, set
`SIGN_IDENTITY` (a `Developer ID Application: ...` name from `security
find-identity -v -p codesigning`) and either `NOTARY_PROFILE` (made once with
`xcrun notarytool store-credentials`) or the three `APPLE_API_*` variables,
then run `bash desktop/packaging/macos/build-dmg.sh`. `ARCH=arm64` builds for
the Mac's own chip only, which is what Homebrew's Qt supports; a universal
build needs the universal Qt from the Qt installer. The Mac updater doesn't
exist yet, so the DMG isn't in the update feed.

**Windows.** The installer and the app aren't Authenticode-signed yet, so
SmartScreen warns on first download until the files build reputation. Options
for open-source projects: [SignPath Foundation](https://signpath.org) (free
certificates for qualifying projects, signing in CI) or Azure Trusted
Signing. Either plugs in after `package.ps1` builds the installer, before
`SHA256SUMS.txt` is written.

## How the apps update

- **Windows** (`desktop/app/src/updater/` and `desktop/update/`): checks its channel's feed 30
  seconds after start, then every 12 hours on Stable and every hour on
  Nightly (twice as long on battery), sooner after a check that failed, when
  the window opens, and when a phone tells it of a
  build (`update_relay.rs`, `event.update`); it tells its phones when it sees
  one. The **Nectarlink Update** task reads the channel from
  `%ProgramData%\Nectarlink\update-channel`, which the app writes; any user
  may change it, and it only picks between this repository's own builds. With **Install updates automatically** on,
  it downloads the installer when it finds one (not over a metered network,
  `stage_ahead`), waits until nobody has used the PC for a few minutes
  (`quiet_for`) and nothing is in
  progress, then starts the **Nectarlink Update** task that the installer
  registers (`desktop/installer/nectarlink.nsi`). It runs a small program of its
  own, `nectarlink-updater.exe`, as SYSTEM, which downloads and checks the
  installer itself, has it unpacked beside the running version, waits until the
  app tried that (`--trial`), and then installs it. The same program, left
  waiting as the user, reopens the app. The task logs to `update.log` in the
  install folder and writes the result to `update-result.json`. Details and the security reasoning:
  [security model](security-model.md#automatic-updates-and-release-verification).
- **Android** (`update/AppUpdater.kt`): hears of new builds from its PC
  (`onHint`), and checks on its own daily on Stable or every hour on
  Nightly, and when the app opens; installs through `PackageInstaller`.
  Android 12 and later skip the confirmation once NectarLink installed the
  running version itself; the first update after a manual install asks once.

**Going back.** `.github/scripts/oldest-ok.txt` is the oldest version a PC may go back
to; it goes into every feed as `oldest_ok`, and into setup, for a PC updated by hand. Raise it to the fixed
version when a release closes a security hole, to the first nightly that has the fix if there is one: a release
counts as newer than its own nightlies. A number above the feed's own version is ignored.
A later version can come without the updater: its setup, its own task and `winget` work over one that has it, and
the updater leaves such a version alone (`PutInPlace`; the part `without` of `scripts/test-updater.ps1`). A PC never takes a lower one again. What setup changes besides the files (folder rights, tasks, the
registry) isn't undone when a PC goes back, so it has to stay readable by the version before.

**The updater itself** goes into use last: setup puts a new one beside the old one, and the task points to it
once the new version ran properly: it takes the other's name, so the tasks stay as setup registered them.
The updater must never register a task itself (Defender takes that for malware). When a definition in
`desktop/update/src/tasks.rs` changes, raise `TASKS_LEVEL` in `nectarlink.nsi`, and the next setup registers them anew. Antivirus programs and Smart App
Control judge an unsigned program by its reputation, so the fewer different updaters there are, the better:
its version number is its own and nothing from the app's goes into it. `scripts/build-updater.ps1` builds it with
the C runtime in it, as it runs where the app's copy isn't, and `package.ps1` stops when it needs a DLL that
doesn't come with Windows.

For now it's still rebuilt with every release, and a rebuild isn't the same file: the compiler, a dependency or
another crate's version number changes a few bytes. To ship the same file until its code changes:

1. A file in the repository, `desktop/update/shipped.json`, names for x64 and ARM64 the updater in use: the
   release it's attached to, its SHA-256, and a hash of what it was built from (`desktop/update/`,
   `core/nectarlink-feed-signature/`, their dependencies in `Cargo.lock` and `rust-toolchain.toml`).
2. `scripts/package.ps1` works that hash out again. The same: it downloads that updater, checks its SHA-256 and
   packs it. Different: it builds a new one. A download that fails or doesn't match stops the build and never
   falls back to a rebuilt one.
3. A release with a new updater attaches it as a file of its own, listed in `SHA256SUMS.txt`, and a commit
   afterwards updates `shipped.json`. Nightlies in between build theirs, as nobody keeps those for long.
4. A security fix in a dependency changes the hash, so it's never held back by this. CI builds the updater from
   source either way, so its tests always run on the code in the repository.

## Testing an update before publishing

`.github/workflows/updater.yml` (started by hand) runs whole updates on Windows with builds that crash, hang,
miss a DLL or can't use the data, cuts the swap and the way back off at every step, checks what the task
refuses, and installs on a Windows without the Visual C++ runtime.

CI runs `scripts/smoke-update-arrives.ps1` on each Windows build: it installs the build, leaves it alone, and
waits until the app has found the newest published version in the real feed, downloaded it before a quiet moment,
installed it and opened again. It does so once from GitHub, with the second place out of reach, and once from the
second place, with GitHub out of reach. Right after a release there's nothing newer than the build, and it says so.

The last nightly is the rehearsal: it's built, signed, published and installed
the way the release will be. So update the last release to it, before the tag:

```
gh workflow run "Update check" -f from=v1.2.2 -f to=1.2.3-nightly.9
```

and once by hand on a phone and a Linux PC that run the last release, with
**Nightly** picked in Settings (`adb logcat -s AppUpdater` on the phone). What's
merged after that nightly hasn't been rehearsed.

## The day of a release

An update that breaks can't be fixed by an update, so each step waits for the one before.

1. The rehearsal above passed, and nothing but the version and the changelog changed since.
2. Push the tag. `Release` drafts the release. When a run is started again and says that there's a draft
   already, delete that draft first.
3. In the draft: the notes, all files (`gh release view v<version> --json assets --jq '.assets | length'` is one more
   than `SHA256SUMS.txt` has lines), **Set as the latest release** ticked, **Set as a pre-release** not.
   In the notes, and in the release post: how much free space the update needs on Windows. That's twice what the
   build's log says after `Staged`, plus 50 MB, on the drive with Windows (about 380 MB for 0.1.8). With less, 0.1.7
   stops installing updates by itself until somebody clicks **Update**, or runs the installer, with enough room.
   Don't change a file: `channels.yml` refuses a release whose files aren't the ones that were built.
4. **Publish.** Nobody is offered it yet, but the download page and `install.sh` have it.
5. Approve the `Channels` run. From here on the apps update. Its last step, **Check that the apps get it**, reads the
   feed where they do and asks for every file. A run that fails before **Publish the stable feed** has offered nothing
   to anybody: start it again.
6. Start the update check from the last release, and from the last nightly:

   ```
   gh workflow run "Update check" -f from=v1.2.2 -f to=1.2.3
   gh workflow run "Update check" -f from=v1.2.3-nightly.9 -f to=1.2.3
   ```

**To take it back,** make the release before it GitHub's newest again (`gh release edit v1.2.2 --latest`: install.sh and
AppImage managers take that one), then run `Channels` by hand with it: `gh workflow run Channels -f tag=v1.2.2`,
and approve it. Who hasn't updated yet stays where they are, after five minutes at most. Who has, keeps the new version
until a newer one is out, so the fix needs a higher number. Any other run that would point a feed at an older version is
refused (`publish-feed.sh`).

An app on 0.1.7 that has already found the new version still installs it when somebody clicks **Update**. Once the
stable feed names the older version again, and not before, make the release a draft too
(`gh release edit v1.2.3 --draft`), so there's no file to download. Then set `Cargo.toml` to the next number before another nightly:
`nightly.yml` doesn't count a draft as released.

**After a Nightly that was cut off** between its release and its feed, use **Re-run failed jobs** within a day: it goes on
with the same files. Later, start a new one with **force**.
