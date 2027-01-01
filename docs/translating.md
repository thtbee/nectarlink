# Translating NectarLink

NectarLink's Android, desktop and iPhone apps can be translated into any language.
Simplified Chinese, Traditional Chinese, German, Spanish, Japanese, Polish, Turkish,
Brazilian Portuguese, Vietnamese, Russian, Ukrainian, Indonesian, Korean, Arabic, French and Persian are complete today.

## How to help

**On Weblate** (once the project is set up there; see below): pick a language,
translate in the browser, and Weblate opens a pull request with your work. No
tools or Git needed.

**In a pull request**: edit the files directly.

- Android: `android/app/src/main/res/values-<language>/strings.xml`, for example
  `values-de/strings.xml` or `values-pt-rBR/strings.xml` (Indonesian is `values-in`: Android
  looks there, not in `values-id`). Copy the entries
  from `values/strings.xml` and translate their text. Keep placeholders such as
  `%1$s` and `%2$d` exactly as they are; their order in the sentence can change.
- PC app (Windows, macOS and Linux): `desktop/app/i18n/nectarlink_<language>.ts`, for example
  `nectarlink_de.ts`. Start a new language by copying
  `desktop/app/i18n/template/nectarlink.ts` (every string, none translated),
  then fill in the `<translation>` elements with Qt Linguist or a text editor.
  Placeholders are `%1`, `%2` and so on.
- iPhone app: `ios/Resources/Localizable.xcstrings`, one file with every language, and
  `ios/Resources/InfoPlist.xcstrings` for the sentences iOS shows when it asks for a permission.
  Xcode opens both as a table; in a text editor, change the `value` of your language. Placeholders are
  `%@` (a name) and `%lld` (a number); with two of them, `%1$@` and `%2$@` say which is which. A text
  with a count has one form for each case your language tells apart (`one`, `few`, `many`, `other`).
- The widget for KDE Plasma: `desktop/plasma/po/<language>.po`, for example `de.po`, with
  Poedit, Lokalize or a text editor. Its description in Plasma's list of widgets is
  `Description[de]` in `desktop/plasma/package/metadata.json`.

A few things that keep translations consistent:

- Name each language in its own language in pickers ("Deutsch", "简体中文").
- Keep the product name "NectarLink" as it is.
- Keep feature names in English too: Elevated, Assist, Deck, Shelf, Nectar
  Island, Timeline, the themes (Bloom, Glass, Hive, Graphite and the others), and the
  update channels Stable, Nightly and Canary. Leave
  the name undeclined and fit the words around it instead ("die Timeline",
  "tryb Elevated", "в Timeline"). Where the English uses the word in its
  ordinary sense ("a stable connection"), translate it as usual.
- Short UI labels stay short; the English text is already written to fit.
- Right-to-left languages (Arabic, Persian): when a translation starts with a placeholder or a
  Latin word ("%1 متصل"), begin it with a right-to-left mark (U+200F), or a device name like
  "Pixel" turns the whole line left to right.
- Languages with digits of their own (Persian): in the PC app, write a number's placeholder as
  `%L1` (`%Ln` in plurals) and it shows in those digits ("۱۲"). Names, versions and addresses stay
  `%1`. Android does this by itself for `%1$d`.
- Persian: join prefixes and endings with a half-space (U+200C, "می‌شود", "فایل‌ها"), and use the
  Persian ی and ک, never the Arabic ي and ك.
- If a string's meaning isn't clear from its context, ask in the pull request
  or on [Discussions](https://github.com/offhive/nectarlink/discussions).

## What's new in Simplified Chinese

What's new in both apps shows one line per change, and `docs/CHANGELOG.zh-CN.md`
has those lines in Simplified Chinese; in every other language they're in
English. Write the Chinese under its English line, indented by two spaces, and
leave the English as it is:

```markdown
- Hide the tray icon
  可隐藏托盘图标
```

It's plain text on one line, up to 48 characters, with no full stop. Call
features and settings what the app calls them in Chinese (`nectarlink_zh_CN.ts`
and `values-zh-rCN/strings.xml`); the names above stay in English. A line
without Chinese shows in English.
`python .github/scripts/whats_new_zh.py --update` adds lines that are missing,
and without `--update` it checks the file.

## Partly translated languages

A language can be merged while it's still in progress. Until it's complete it
isn't offered anywhere, and it isn't shipped: a phone or PC set to that
language keeps showing English rather than a mix.

- Android: the APK only contains the languages listed in
  `android/app/src/main/res/xml/locales_config.xml` (`localeFilters` in
  `android/app/build.gradle.kts` reads that file). Android lint doesn't fail
  on missing translations (`android/app/lint.xml`).
- PC app: the packages only compile the catalogues for languages in
  `i18n::LANGUAGES` (`desktop/app/src/i18n.rs`; `scripts/package.ps1` and the Linux and Mac build scripts read it).

## Shipping a finished language

When a language is complete:

1. Android: add it to `res/xml/locales_config.xml` and to
   `AppLanguage.languages` (`ui/AppLanguage.kt`), with its name in its own
   language. `LocalesTest` checks that the two match and that every offered
   language has every string.
2. PC app: add it to `i18n::LANGUAGES` with its name in its own language. A
   test checks that every offered catalogue has no unfinished strings.
   The widget for KDE Plasma has the same languages: `desktop/plasma/pack.py --check`.
3. iPhone app: add it to every text in `ios/Resources/*.xcstrings`, to `LANGUAGES` and `PLURALS` in
   `ios/scripts/check-strings.py` and to the languages in `ios/project.yml`.
4. Add a line to `CHANGELOG.md` crediting the translators.

## For developers: keeping catalogues current

Android strings live in `values/strings.xml`; nothing else to run.

In the PC app, after adding or changing text in QML or in Rust (`tr!`), update
the generated header and every catalogue, the template included:

```bash
cargo xtask strings
lupdate desktop/app/qml desktop/app/i18n/rust_strings.h -ts desktop/app/i18n/nectarlink_*.ts desktop/app/i18n/template/nectarlink.ts
```

New strings appear as unfinished in each catalogue, so translators see them.
Offered languages must have their new strings translated in the same change;
the test above fails otherwise.

In the iPhone app, a text is written in the code with its key and its English:
`String(localized: "problem.offline", defaultValue: "\(pc) is offline.")`. Add it to
`Localizable.xcstrings` in all 17 languages in the same change, with the words the other two apps use
for the same thing. `python3 ios/scripts/check-strings.py` lists what's missing, left over or wrong,
and CI runs it.

## Setting up Weblate (maintainers)

[Hosted Weblate](https://hosted.weblate.org/) is free for open-source projects
(the Libre plan). Create a project named NectarLink with the repository
`https://github.com/offhive/nectarlink.git`, branch `main`, and have Weblate
push to a fork and open pull requests rather than push to `main`. Then add
two components:

| Setting | Android app | PC app |
|---|---|---|
| File format | Android String Resource | Qt Linguist translation file |
| File mask | `android/app/src/main/res/values-*/strings.xml` | `desktop/app/i18n/nectarlink_*.ts` |
| Monolingual base language file | `android/app/src/main/res/values/strings.xml` | (none: TS files are bilingual) |
| Template for new translations | `android/app/src/main/res/values/strings.xml` | `desktop/app/i18n/template/nectarlink.ts` |
| Language code style | Android style | POSIX style using underscore (`zh_CN`) |
| Edit base file | Off | Off |

Turn on the placeholder checks (Weblate enables the Android and Qt format
checks for these formats), and the "Add missing languages" add-on if you want
Weblate to offer every language. Pull requests from Weblate run through CI like
any other.

## Linux packages

The Linux package scripts compile every language offered in desktop Settings
with Qt Linguist (`lrelease`), including Brazilian Portuguese (`pt_BR`). Install
`qt6-l10n-tools` and Python 3 before packaging; `LRELEASE` can point to a
custom Qt Linguist executable. Catalogues are installed in `share/nectarlink`
and loaded by Qt for both QML and Rust text.
Choose **Português (Brasil)** in Settings, or follow a system set to `pt-BR`.
