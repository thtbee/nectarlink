# NectarLink for iPhone

The iPhone app: SwiftUI on top of the same Rust core as the PC and Android apps. iOS 26 and later.

iOS stops an app seconds after it leaves the screen, and doesn't let one app read another's
notifications or messages. So this isn't the Android app in Swift: the phone connects when it's opened,
and the PC keeps what's waiting for it.

## Layout

```text
ios/
├── project.yml            XcodeGen project: run `xcodegen` here, the .xcodeproj isn't in git
├── Packages/
│   ├── NectarlinkCore/    The Rust core as a static library, with its generated Swift
│   ├── NectarlinkDesign/  Colors (generated from docs/design/tokens.json), type, components
│   └── NectarlinkShared/  What the app and its extensions share: outbox, snapshot, keychain
├── App/
│   ├── App/               Start, the core's life, background tasks, links
│   ├── Platform/          What the core asks of iOS: keys, discovery, files, photos
│   ├── Features/          One folder per screen
│   └── Intents/           Shortcuts and Controls
├── Extensions/            Share sheet, widgets and Controls
├── Resources/             Texts in every language, privacy manifest
├── Tests/
└── scripts/
```

Logic belongs in the core, once, in Rust. Swift does the screens and Apple's services. Only the app runs
the core: extensions hand it files and never open its database.

## Build

Xcode 27 on an Apple silicon Mac:

```sh
scripts/build-ios-core.sh   # the Rust core and its Swift
cd ios && xcodegen && open NectarLink.xcodeproj
```

Without a Mac, push a branch named `ios/…`: the **iOS** workflow builds the app and runs its tests in the
simulator.

GPL-3.0-or-later with the [app store permission](../LICENSES/APP-STORE-EXCEPTION.md), like the other apps.
