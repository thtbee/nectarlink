# The three Android builds: GitHub, Google Play and F-Droid

The phone app is built three ways from the same code. They share the app ID
(`app.nectarlink`), the version and nearly every feature; they differ in what
their store allows and in who updates them.

| | GitHub (`github`) | Google Play (`play`) | F-Droid (`fdroid`) |
|---|---|---|---|
| Where it comes from | GitHub Releases, Nightly | Google Play | F-Droid, built from source by F-Droid |
| Updates | Itself (Settings › Help and about, Stable or Nightly) | Google Play | F-Droid |
| Signed by | Our key | Our key (Play App Signing), uploaded with an upload key | F-Droid's key |
| Elevated (Wireless debugging, Shizuku, root, USB) | Yes | Yes, after a disclosure, with the changes below | Yes |
| Assist on demand, Pause for banking apps | Yes | Yes (a build flag takes them out) | Yes |
| Pausing other apps' accessibility services for banking apps | Yes | No | Yes |
| Installing an app sent from a PC | Yes | No: its notification opens Downloads | Yes |
| All files access for phone storage on the PC | Yes | No: picked folders only | Yes |
| Ring and unlock prompts over the lock screen (full-screen intent, draw over apps) | Yes | No: a high-priority notification | Yes |
| Desk clock reminders at the exact minute (Alarms & reminders permission, #1470) | Yes, asked for the first time a task gets a time | No: exact while the app runs, else up to an hour late, and the app says so | Yes |
| Asks to run unrestricted in the background | Yes | No: opens the battery settings list | Yes |
| Nectarlink Services (custom ROM add-on) | Yes | No | Yes |
| A PC stopping, clearing or turning off phone apps (Elevated, #762) | Yes | No | Yes |
| Backing up texts and calls on a PC (#755) | Yes | No | No |
| Touching the phone lights a screen turned off for mirroring (Elevated, #1424) | Yes | No: the PC's screen button, its power button, a call or an alarm | Yes |
| Elevated sharing the screen without Android's prompt on Android 13 and older | Yes | Only when Elevated started with root: otherwise Android asks each time | Yes |
| The phone's wallpaper on the PC's Home on Android 13 and later (#1120) | Yes, with All files access | No | Yes, with All files access |
| Donation and GitHub links | Yes | No (a privacy page link instead) | Yes |
| Licenses page (Settings › Help and about) | Yes, and it opens the source | Yes, with the source's address as plain text | Yes, and it opens the source |
| Disclosures before Android's permission prompts | No | Yes, on setup's and Home's cards, else in a dialog | No |
| Daily count | On by default | Off until the user switches it on, on setup's last page or in Settings, first sent a day after that | Off by default |

Everything else is the same: live texts and calls, notifications, photos, files,
clipboard, screen sharing, control from the PC, webcam, microphone, Deck, chat,
unlock with phone.

## How it's built

`android/app/build.gradle.kts` has one flavor dimension, `store`, with the three
builds. `github` is the default, and the release workflow publishes it
(`assembleGithubRelease`). Each build sets `BuildConfig` fields the code checks:

- `STORE`: `"github"`, `"play"` or `"fdroid"` (also what a problem report says
  under "install").
- `PLAY`: the Google Play build's rules.
- `STORE_PAGE`: where the crash card's Update goes in the store builds.
- `SERVICES_ADDON`: whether the app looks for Nectarlink Services.
- `BANKING_PAUSE`: whether Assist on demand and Pause for banking apps are in.
- `BANKING_PAUSE_OTHER_ACCESSIBILITY`: whether Pause for banking apps can also
  turn off services the user picks from other apps (#1187). Off in the Play build.
- `DAILY_COUNT_DEFAULT`: whether the daily count starts on.

Source sets:

- `src/main`: everything the builds share.
- `src/github`: the self-updater (`update/AppUpdater`, `UpdateCard`), its
  permission and receiver, and the links to GitHub and donations (`StoreLinks`).
- `src/play`: the manifest that takes out what Play doesn't allow
  (`tools:node="remove"`), the folder picker and Android's trash request (the
  two screens only the Play build declares), and its links.
- `src/play/without-banking-pause`: the same manifest, also taking out what only
  Assist on demand and Pause for banking apps use. Used instead of
  `src/play/AndroidManifest.xml` with `-Pnectarlink.play.bankingPause=false`.
  Change the two together.
- `src/fdroid`: its links and the add-on's, app management's and accessibility
  services' `<queries>` (as in `src/github`).
- `proguard-services.pro`: keeps the add-on's contract and client, in the GitHub
  and F-Droid builds only; R8 drops the unreachable client from the Play build.
- `update/AppUpdater.kt` in `src/play` and `src/fdroid`: the stand-in for the
  updater in each store build, which only opens the store's page.
- `src/storeUpdates`: what the Play and F-Droid builds share, since their store
  updates the app: the update card, which shows nothing (`update/UpdateCard.kt`).

Signing is per build, not per build type: `github` uses our key from
`NECTARLINK_KEYSTORE` (or the debug key locally), `play` the upload key from
`NECTARLINK_PLAY_UPLOAD_KEYSTORE` (unsigned without it), `fdroid` our key if
given and unsigned otherwise, since F-Droid signs what it builds. Debug builds
of all three use the debug key.

Gradle tasks:

```
./gradlew assembleGithubRelease                 # what GitHub Releases publishes
./gradlew bundlePlayRelease                     # Play's App Bundle (.aab)
./gradlew bundlePlayRelease -Pnectarlink.play.bankingPause=false
./gradlew assembleFdroidRelease                 # what F-Droid builds
./gradlew testGithubDebugUnitTest testPlayDebugUnitTest testFdroidDebugUnitTest
```

The Play bundle keeps every language in its base (the in-app language picker
switches to any of them) and carries the native symbol tables for Play's crash
reports. No APK carries Google's dependency-info block (F-Droid refuses APKs
with it); the bundle does, for Play.

## What the Google Play build changes

Play's policies, and the review of this build (2026-11-24 and 2026-12-04),
shape these:

- **Disclosures** (`ui/Disclosures.kt`). Before Android's own prompt or settings
  page, the app says what it reads and where it goes. Each shows again until
  the permission is granted.
  - Setup's cards (notifications, calls, texts, photos) and Home's (those,
    contacts and the installed apps list) say it themselves, with **Accept** and
    **Not now**. Android's prompt follows Accept directly, so there are as many
    steps as in the GitHub build.
  - From Settings and the features guide, whose rows are too short for it, a
    dialog says it, with **Continue** and **Not now**.
  - Control from the PC (named as the Accessibility service) and Elevated each
    have a dialog with nothing else in it, wherever they're turned on.
  - Usage access is explained on the Pause for banking apps page itself.
  - The installed apps list has no Android permission behind it, so it doesn't
    go to PCs until the user accepts it (a Home card and a row under Settings ›
    Power and permissions).
- **No other questions of its own.** Android's notification and local network
  prompts come without a dialog before them, in every build. Sending the last
  copy when NectarLink starts is off until it's switched on in Settings ›
  Clipboard.
- **Elevated** stays, as something the user turns on after its disclosure, and:
  - doesn't give itself Android 15's sensitive-notification access (one-time
    codes in texts still reach the PC through Messages), puts it back to
    Android's rule as its helper starts in case a GitHub build gave it, and
    doesn't offer `notify.sensitive` from Android 15 on;
  - never lets the screen be shared without Android's own prompt (`PROJECT_MEDIA`
    isn't allowed): its helper shares the screen through a display of its own,
    and a fallback to MediaProjection asks Android. On Android 13 and older the
    shell can't capture the screen, so unless Elevated started with root, every
    screen share there takes the fallback and Android asks. It puts the app-op
    back to Android's rule as its helper starts, in case a GitHub build allowed it.
    A view of the screen from another phone or tablet always goes through
    MediaProjection, in every build, after NectarLink's own question, so on Play
    Android asks each time;
  - gives itself WRITE_SECURE_SETTINGS only when the user turns on something
    that writes secure settings (Wireless debugging back on, Assist on demand,
    Pause for banking apps), and gives it back at the helper's next start once
    none of them is on, and when the user turns Elevated off (every build gives
    back what its helper granted then, `GiveBack`);
  - leaves "turn Wireless debugging back on by itself" off until the user turns
    it on in Settings;
  - doesn't write the phone's messages as the shell: no marking texts read
    (the messaging app's own Mark as read still works), unread, or deleting them;
  - never starts the camera or microphone for a PC without a tap on the phone
    (no "Start without asking", no `PcStartActivity`);
  - never starts at all, however it would (Wireless debugging, Shizuku, root or
    a PC on USB), before the user accepted its disclosure (`ElevatedConsent`,
    checked in `Elevated.start()`, the USB start itself, setting up through root
    or Shizuku, and pairing); a Play install over a GitHub one that had Elevated
    set up shows Set up, behind the disclosure;
  - still reads the clipboard in the background, so what's copied on the phone
    reaches the PC, and its disclosure says so;
  - doesn't let a PC stop, clear or turn off other apps (#762 isn't offered,
    and the helper refuses it);
  - never opens, lists or reads the phone's input devices (`/dev/input`,
    `/sys/class/input`, `getevent`), which Play Protect takes for a keylogger:
    touching the phone doesn't light a screen turned off for mirroring, and the
    phone doesn't offer `mirror.screen.pickup`, so the PC's notice points to its
    screen button instead (#1424).
- **Uninstalling from a PC** opens Android's own uninstall dialog on the phone
  (with or without Elevated), never `pm uninstall`; the PC hears back once the
  app is gone. The phone offers `mirror.apps.uninstall.ask`, so a 0.1.7 PC says
  to confirm on the phone.
- **Deleting photos from a PC** opens Android's own "Move to trash?" on the
  phone, and the phone offers `photos.delete.ask` (Android 11 and later, which
  have that dialog), so a 0.1.7 PC says to confirm there instead of asking for
  All files access. It offers that only while it may read the place photos were
  taken (`ACCESS_MEDIA_LOCATION`): without it a PC's Move would trash the only
  whole original.
- **The place photos were taken** (`ACCESS_MEDIA_LOCATION`) is asked for with the
  photos and named in their disclosure. Someone who allowed photos before 0.1.8 sees
  that disclosure once when the app opens, and after **Not now** only from Settings.
  Play's Data safety form has to name it: it's location inside the photos, sent
  only to the user's own paired devices.
- **Assist's accessibility service is never hidden.** The other builds disable
  it as a component while it's off, so banking apps that refuse sideloaded apps
  with one don't see it (`AssistListing`, #931); the Play build always lists it,
  and enables it again if a GitHub build hid it before.
- **The daily follow-up** (the daily count, reports waiting to go, replies to
  them) runs every six hours in the background from the updater's stand-in,
  since there's no update check to run it with (`FollowUpSchedule`). The daily
  count is off until the user switches it on, on setup's last page or in
  Settings (`Reports.dailyCountOn`), and the first count goes a day after that,
  so the user can still turn it off first.
- **No GitHub paths:** no Releases link in What's new, no "Open on GitHub" in
  reports, no repository or donation rows, and the Discord invite doesn't
  promise early builds. Settings › Storage and privacy links the privacy page
  (nectarlink.org/privacy).
- **Where the source is, as text.** The
  [app-store permission](../../LICENSES/APP-STORE-EXCEPTION.md) asks that people who
  get the app from a store are told where its source is. The repository also has the
  APKs and a donation link, so this build doesn't link it: Settings › Help and about ›
  Licenses says `github.com/offhive/nectarlink` as plain text (`SOURCE_ADDRESS`), and
  nothing there can be tapped. The listing's description has to end with:

  > NectarLink is free software under the GNU General Public License, version 3 or
  > later. Its source code is at github.com/offhive/nectarlink

The fallbacks the review planned, in the order to use them: build the bundle
without Assist on demand and Pause for banking apps
(`-Pnectarlink.play.bankingPause=false`, built and checked by CI on every
change); then, if Play objects to broad photo access, the Photo Picker (not
built yet); then a Play build without Elevated (not built yet).

## F-Droid

**Paused for now:** there's no F-Droid listing yet, and CI doesn't build or check
this flavour. Run `./gradlew assembleFdroidRelease`,
`android/scripts/check-store-build.py fdroid` and
`.github/scripts/check_android_notices.py` by hand before picking it up again.

The F-Droid build is the GitHub build without its self-updater. Its recipe, as
F-Droid's [fdroiddata](https://gitlab.com/fdroid/fdroiddata) repository takes it,
is [`metadata/app.nectarlink.yml`](../../android/fdroid/app.nectarlink.yml); the store
texts F-Droid shows come from `fastlane/metadata/android/` in this repository.

Nothing in the build is non-free: no Google Play services, Firebase or ML Kit
(QR codes are read with ZXing). Dependencies come from Google's Maven, Maven
Central and JitPack (libadb-android, built from its source). The anti-features
the recipe declares, and why:

- none for the daily count: it starts off in this build and carries nothing
  personal;
- `NonFreeNet` isn't needed: "Connect over mobile data" uses iroh's open-source
  relays and address lookup, run by n0, only when the user turns it on.

F-Droid's update checker can't run `build.gradle.kts`, which works the version
out from `Cargo.toml`, so it reads `android/app/version.properties` at each `vX.Y.Z`
tag. `.github/scripts/set-version.sh` writes both, and the Android build stops if a
release's two disagree. F-Droid's build server installs Rust with rustup in a shell
Gradle doesn't inherit, so the Gradle tasks fall back to `~/.cargo/bin/cargo` and put
its folder first on PATH for what cargo starts.

**Reproducible builds.** F-Droid can publish our own signed APK when its build
of the same commit matches ours byte for byte. What that needs, and where we are:

- Rust: the toolchain is pinned (`rust-toolchain.toml`), the dependencies by
  `Cargo.lock`, and cargo-ndk by version in the recipe. Paths into the
  build machine would end up in the native library's panic messages: our release
  jobs rewrite them with the variables `scripts/build-paths.py` sets, and the
  recipe would have to set the same ones before two builds can match.
- Java and Kotlin: R8's output is stable for the same inputs; the build has no
  timestamps or machine names.
- Packaging: no dependency-info block in APKs; the same NDK (30.0.16248370)
  and build tools.

Until two builds have been compared, the recipe lets F-Droid sign the app. An
F-Droid install then can't update to or from the GitHub or Play build without
uninstalling first, as Android only accepts updates signed with the same key.

## What CI checks

The **Android store builds** job (`.github/workflows/ci.yml`) currently checks
only the Google Play build (F-Droid is paused in CI; see above): it runs Play's
unit tests, builds Play's bundle and APK for `arm64-v8a`, `armeabi-v7a` and
`x86_64`, and runs `android/scripts/check-store-build.py play` on each. On
`main`, and in a pull request that touches the Play build, it also runs Play's
lint and builds the bundle without banking pause. The script checks:

- the merged manifest: the permissions and components Play leaves out are gone,
  none of the permissions Play reviews on their own that NectarLink doesn't use
  came in with a library (advertising ID, location, exact alarms, receiving or
  writing SMS, outgoing calls, device admin), what it needs is there, and the
  app isn't debuggable;
- Assist's accessibility service config doesn't set `isAccessibilityTool`;
- the code: no update feed, release download (at GitHub or `downloads.nectarlink.org`), donation page or GitHub release
  or issue addresses, no self-updater classes, and no `WRITE_SMS` (the shell
  writing the phone's messages);
- the native libraries: `arm64-v8a` ones are there, and every 64-bit one has
  each LOAD segment aligned to 16 KB pages (`llvm-readelf -l`), as Play
  requires, and is stored on a 16 KB boundary in APKs.

`.github/scripts/check_android_notices.py` then checks that each file carries the
licenses of what it's made with, as CI and the release workflow do for the GitHub
build.

Pull requests and manual runs keep the files as the artifact
`nectarlink-android-play` (the unsigned bundle, the one without banking pause,
and an APK signed with a throwaway debug key to install for a look).

When checking the F-Droid build manually (`./gradlew assembleFdroidRelease` and
`python3 android/scripts/check-store-build.py fdroid ...`), the script runs the
equivalent manifest, code, and 16 KB alignment checks plus verifying there is
no dependency-info block in the APK signing block.
