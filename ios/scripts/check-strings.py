#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
"""The iPhone app's texts: every one in the code is in the String Catalog, in every language.

    python3 ios/scripts/check-strings.py            fails with a list of what's missing or wrong
    python3 ios/scripts/check-strings.py --new      only prints the texts the catalog lacks

Reads `String(localized: "key", defaultValue: "English", comment: "…")` and
`LocalizedStringResource("key", defaultValue: "English")` in ios/**/*.swift, and what Shortcuts and Siri
get, whose English is its own key: `Summary("Lock …")` and an App Shortcut's `phrases: […]`. Whether a value
is a number or a word it can't tell from the code; the catalog says it.
"""

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CATALOGS = {name: ROOT / "Resources" / f"{name}.xcstrings" for name in ("Localizable", "InfoPlist", "AppShortcuts")}
LANGUAGES = [
    "ar", "de", "en", "es", "fa", "fr", "id", "ja", "ko", "pl", "pt-BR", "ru", "tr", "uk", "vi", "zh-Hans",
    "zh-Hant",
]
# What each language needs of a text with a count (Unicode's rules for whole numbers). Russian, Polish
# and Ukrainian say "2 files" and "5 files" differently.
PLURALS = {
    "ar": {"zero", "one", "two", "few", "many", "other"},
    "pl": {"one", "few", "many", "other"},
    "ru": {"one", "few", "many", "other"},
    "uk": {"one", "few", "many", "other"},
    **dict.fromkeys(["de", "en", "tr", "es", "fa", "fr", "pt-BR"], {"one", "other"}),
    **dict.fromkeys(["id", "ja", "ko", "vi", "zh-Hans", "zh-Hant"], {"other"}),
}
# App Review looks for the names of other phone systems and stores, and the last two are features of
# our other app.
FORBIDDEN = re.compile(r"\b(Android|Google Play|F-Droid|HarmonyOS|APK|Elevated|Assist|Shizuku)\b")
# Names that stay as they are, wherever the English has them.
NAMES = ["NectarLink", "Deck", "Timeline", "Bloom", "Graphite", "iPhone", "Wi-Fi", "Bluetooth", "Face ID"]
# Apple writes these its own way in some languages.
LOCAL_NAMES = {
    ("Wi-Fi", "de"): "WLAN", ("Wi-Fi", "es"): "wifi", ("Face ID", "zh-Hans"): "面容ID", ("Wi-Fi", "zh-Hans"): "Wi-Fi",
    # Polish declines it: "na iPhonie".
    ("iPhone", "pl"): "iPhon",
    ("Bluetooth", "zh-Hans"): "蓝牙", ("Bluetooth", "zh-Hant"): "藍牙",
    ("Bluetooth", "fa"): "بلوتوث", ("Wi-Fi", "fa"): "وای‌فای",
}
# iOS itself isn't in Persian: what stands in its Settings is written there as an iPhone shows it.
IOS_NAMES = re.compile(r"«Settings › [^»]*»")
PLACEHOLDER = re.compile(r"%(?:(\d+)\$)?(@|lld|lf|%)")
# What Shortcuts and Siri put into a sentence: "Lock ${pc}".
PARAMETER = re.compile(r"\$\{\w+\}")


class Reader:
    """Reads one Swift file's string literals where a localized text is made."""

    START = re.compile(r"\b(?:String\s*\(\s*localized\s*:|LocalizedStringResource\s*\()\s*(?=\")")

    def __init__(self, path):
        self.path = path
        self.text = path.read_text(encoding="utf-8")

    def literal(self, at, named=False):
        """The literal starting at `at`: its text with each interpolation as \\x00, and where it ends.
        With `named`, an interpolation is what Shortcuts calls it: `${pc}`."""
        text, out = self.text, []
        if text.startswith('"""', at):
            raise ValueError("write a localized text on one line")
        i = at + 1
        while text[i] != '"':
            if text[i] == "\\":
                if text[i + 1] == "(":
                    depth, i = 1, i + 2
                    inside = i
                    while depth:
                        if text[i] == '"':
                            _, i = self.literal(i)
                            continue
                        depth += {"(": 1, ")": -1}.get(text[i], 0)
                        i += 1
                    out.append("${%s}" % text[inside : i - 1].strip("\\.$") if named else "\x00")
                    continue
                if text[i + 1] == "u":
                    end = text.index("}", i)
                    out.append(chr(int(text[i + 3 : end], 16)))
                    i = end + 1
                    continue
                out.append({"n": "\n", "t": "\t"}.get(text[i + 1], text[i + 1]))
                i += 2
                continue
            out.append(text[i])
            i += 1
        return "".join(out), i + 1

    def argument(self, at, name):
        found = re.compile(rf"\s*,\s*{name}\s*:\s*(?=\")").match(self.text, at)
        return self.literal(found.end()) if found else (None, at)

    def summaries(self):
        for start in re.finditer(r"\bSummary\s*\(\s*(?=\")", self.text):
            yield self.place(start), self.literal(start.end(), named=True)[0]

    def phrases(self):
        """Each App Shortcut's phrases, the first of which is their key."""
        for start in re.finditer(r"\bphrases\s*:\s*\[\s*(?=\")", self.text):
            found, at = [], start.end()
            while self.text[at] == '"':
                phrase, at = self.literal(at, named=True)
                found.append(phrase)
                at = re.compile(r"[\s,]*").match(self.text, at).end()
            yield self.place(start), found

    def place(self, match):
        line = self.text.count("\n", 0, match.start()) + 1
        return f"{self.path.relative_to(ROOT).as_posix()}:{line}"

    def texts(self):
        for start in self.START.finditer(self.text):
            key, at = self.literal(start.end())
            english, at = self.argument(at, "defaultValue")
            table, at = self.argument(at, "table")
            comment, _ = self.argument(at, "comment")
            yield self.place(start), key, english, comment or ""


def shape(text):
    """`text` with every placeholder as \\x00, to hold code and catalog against each other."""
    return PLACEHOLDER.sub(lambda m: "%" if m[2] == "%" else "\x00", text)


def kinds(text):
    """Placeholder kinds in the order of the values they take."""
    found, position = {}, 0
    for number, kind in PLACEHOLDER.findall(text):
        if kind == "%":
            continue
        position += 1
        found[int(number or position)] = kind
    return found


def forms(entry):
    """A localization's texts: {None: text}, {"one": …, "other": …}, or Siri's phrases by number."""
    if "stringSet" in entry:
        return {n: {"state": entry["stringSet"]["state"], "value": v} for n, v in enumerate(entry["stringSet"]["values"])}
    if "stringUnit" in entry:
        return {None: entry["stringUnit"]}
    return {name: value["stringUnit"] for name, value in entry["variations"]["plural"].items()}


def check_catalog(name, catalog, problems):
    if catalog["sourceLanguage"] != "en":
        problems.append(f"{name}: the source language is {catalog['sourceLanguage']}")
    for key, entry in catalog["strings"].items():
        languages = entry.get("localizations", {})
        for missing in set(LANGUAGES) - set(languages):
            problems.append(f"{name} {key}: not in {missing}")
        if "en" not in languages:
            continue
        english = forms(languages["en"])
        for language, localization in languages.items():
            where = f"{name} {key} ({language})"
            if language not in LANGUAGES:
                problems.append(f"{where}: not one of the app's languages")
                continue
            variants = forms(localization)
            if 0 in english:
                if set(variants) != set(english):
                    problems.append(f"{where}: {len(variants)} phrases, in English {len(english)}")
                    continue
            elif (None in variants) != (None in english):
                problems.append(f"{where}: plural forms in one of English and {language}, not in the other")
            elif None not in variants and not PLURALS[language] <= set(variants):
                problems.append(f"{where}: lacks the forms {sorted(PLURALS[language] - set(variants))}")
            for form, unit in variants.items():
                text = unit["value"]
                source = english.get(form, english.get("other", english.get(None)))["value"]
                if form not in (None, "other") and "other" in english:
                    source = english["other"]["value"]
                if sorted(PARAMETER.findall(text)) != sorted(PARAMETER.findall(source)):
                    problems.append(f"{where}: {PARAMETER.findall(text)}, in English {PARAMETER.findall(source)}")
                if unit["state"] != "translated":
                    problems.append(f"{where}: marked {unit['state']}")
                if not text.strip() or text != text.strip():
                    problems.append(f"{where}: empty, or with a space at an end")
                wanted, found = kinds(source), kinds(text)
                # "One file" may leave the number out.
                if found != wanted and not (form not in (None, "other") and found.items() <= wanted.items()):
                    problems.append(f"{where}: placeholders {found}, in English {wanted}")
                if match := FORBIDDEN.search(text):
                    problems.append(f"{where}: says {match[0]!r}")
                if "—" in text and "—" not in source:
                    problems.append(f"{where}: has a dash the English doesn't")
                for word in NAMES:
                    ours = LOCAL_NAMES.get((word, language), word)
                    # iOS puts the app's name over its question, so a sentence there may leave it out.
                    if name == "InfoPlist" and word == "NectarLink":
                        continue
                    if word in "".join(IOS_NAMES.findall(text)):
                        continue
                    if re.search(rf"\b{re.escape(word)}\b", source) and ours.lower() not in text.lower():
                        problems.append(f"{where}: {word!r} is missing")
                if language in ("ar", "fa") and name != "AppShortcuts" and re.match(r"%(\d+\$)?@|\$\{|[A-Za-z]", text):
                    problems.append(f"{where}: starts with a Latin word or a name, so it needs U+200F before it")


def main():
    problems, code, spoken = [], {}, {}
    for path in sorted(ROOT.rglob("*.swift")):
        relative = path.relative_to(ROOT).as_posix()
        if {"Generated", "Gallery", "Tests", "UITests", "build", ".build"} & set(path.relative_to(ROOT).parts):
            continue
        try:
            for where, key, english, comment in Reader(path).texts():
                if "\x00" in key:
                    problems.append(f"{where}: the key {key!r} is put together at run time")
                elif english is None:
                    problems.append(f"{where}: {key!r} has no defaultValue")
                elif key in code and code[key][1] != english:
                    problems.append(f"{where}: {key!r} is {code[key][1]!r} at {code[key][0]}, and {english!r} here")
                else:
                    code.setdefault(key, (where, english, comment))
            for where, summary in Reader(path).summaries():
                code.setdefault(summary, (where, summary, ""))
            for where, phrases in Reader(path).phrases():
                spoken[phrases[0]] = (where, phrases)
        except (ValueError, IndexError) as error:
            problems.append(f"{relative}: can't be read: {error}")

    catalogs = {name: json.loads(path.read_text(encoding="utf-8")) for name, path in CATALOGS.items()}
    known = catalogs["Localizable"]["strings"]

    if "--new" in sys.argv:
        for key, (where, english, comment) in sorted(code.items()):
            if key not in known:
                print(json.dumps({"key": key, "en": english.replace("\x00", "%@"), "comment": comment, "at": where}, ensure_ascii=False))
        return 0

    for key, (where, english, _) in sorted(code.items()):
        if key not in known:
            problems.append(f"{where}: {key!r} isn't in the catalog")
            continue
        if entry := known[key].get("localizations", {}).get("en"):
            texts = forms(entry)
            text = texts.get("other", texts.get(None))["value"]
            if shape(text) != english:
                problems.append(f"{where}: {key!r} says {english!r}, the catalog {shape(text)!r}")
    for key in sorted(set(known) - set(code)):
        problems.append(f"Localizable {key}: no longer in the code")
    shortcuts = catalogs["AppShortcuts"]["strings"]
    for key, (where, phrases) in sorted(spoken.items()):
        entry = shortcuts.get(key)
        if entry is None or [t["value"] for t in forms(entry["localizations"]["en"]).values()] != phrases:
            problems.append(f"{where}: the phrases {phrases} aren't those in AppShortcuts")
    for key in sorted(set(shortcuts) - set(spoken)):
        problems.append(f"AppShortcuts {key}: no longer in the code")
    for name, catalog in catalogs.items():
        check_catalog(name, catalog, problems)

    for problem in problems:
        print(problem.replace("\x00", "\\(…)"))
    print(f"{len(known)} texts in {len(LANGUAGES)} languages, {len(problems)} problems")
    return 1 if problems else 0


if __name__ == "__main__":
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8")
    sys.exit(main())
