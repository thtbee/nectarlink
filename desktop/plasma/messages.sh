#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
#
# Writes the widget's texts to po/plasma_applet_org.nectarlink.phone.pot, the
# way Plasma's own widgets do, and brings each po/<language>.po up to date.
# A new language: msginit -i po/*.pot -o po/<language>.po -l <language>
# Needs gettext.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
pot=po/plasma_applet_org.nectarlink.phone.pot
find package -name '*.qml' | LC_ALL=C sort | xgettext --files-from=- --from-code=UTF-8 --language=JavaScript \
    --keyword --keyword=i18n:1 --keyword=i18nc:1c,2 --keyword=i18np:1,2 --keyword=i18ncp:1c,2,3 \
    --add-comments --package-name=NectarLink --msgid-bugs-address=https://github.com/thtbee/nectarlink/issues \
    --output="${pot}"
# When it was made says nothing, and would change it each time.
sed -i -e '/^"POT-Creation-Date:/d' -e 's/charset=CHARSET/charset=UTF-8/' "${pot}"
for po in po/*.po; do
    [[ ! -f "${po}" ]] || msgmerge --quiet --update --backup=none "${po}" "${pot}"
done
