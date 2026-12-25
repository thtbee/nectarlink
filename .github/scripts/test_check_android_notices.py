# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
import io
import json
import unittest
import zipfile

from check_android_notices import REQUIRED, SOURCE, problems

PART = {"NectarLink": "app", "NectarLink core": "app", "Figtree": "asset", "Material Symbols Rounded": "asset", "iroh": "crate"}


def package(folder="assets/licenses/", change=None, files=("index.json", "texts.txt")):
    """A package whose licenses are right, or as `change` leaves the index."""
    texts, places, entries = b"", [], []
    for name, words in REQUIRED.items():
        body = ("ü " + " ... ".join(words)).encode()
        places.append([len(texts), len(body)])
        texts += body + b"\n"
        entries.append({
            "part": PART.get(name, "library"), "name": name, "version": "1", "license": "L", "url": SOURCE,
            "texts": [len(places) - 1],
        })
    index = {"entries": entries, "texts": places}
    if change:
        change(index)
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as archive:
        for file, content in (("index.json", json.dumps(index)), ("texts.txt", texts)):
            if file in files:
                archive.writestr(folder + file, content)
    return data


class AndroidNotices(unittest.TestCase):
    def test_an_apk_and_a_bundle_with_all_of_them_pass(self):
        for folder in ("assets/licenses/", "base/assets/licenses/"):
            found, counts = problems(package(folder))
            self.assertEqual(found, [])
            self.assertEqual((counts["library"], counts["crate"]), (2, 1))

    def test_a_package_without_them_fails(self):
        for files in ((), ("index.json",), ("texts.txt",)):
            self.assertEqual(problems(package(files=files))[0], ["it has no licenses (assets/licenses)"])

    def test_a_missing_entry_text_or_address_is_named(self):
        def without(name):
            return lambda index: index["entries"].remove(next(e for e in index["entries"] if e["name"] == name))

        self.assertEqual(problems(package(change=without("Figtree")))[0], ["Figtree isn't listed"])
        self.assertIn("nothing is listed as 'crate'", problems(package(change=without("iroh")))[0])

        def no_text(index):
            index["entries"][2]["texts"] = []

        self.assertIn("Figtree has no license text", problems(package(change=no_text))[0])

        def no_source(index):
            index["entries"][0]["url"] = ""

        self.assertEqual(problems(package(change=no_source))[0], [f"it doesn't say that the source is at {SOURCE}"])

    def test_the_wrong_text_and_a_place_outside_the_file_fail(self):
        def swapped(index):
            index["entries"][0]["texts"] = index["entries"][1]["texts"]

        self.assertIn("NectarLink's license doesn't say 'GNU GENERAL PUBLIC LICENSE'", problems(package(change=swapped))[0])

        def outside(index):
            index["texts"][3][1] = 10**6

        self.assertEqual(problems(package(change=outside))[0], ["license text 3 isn't in texts.txt"])


if __name__ == "__main__":
    unittest.main()
