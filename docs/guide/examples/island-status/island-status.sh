#!/bin/sh
# SPDX-License-Identifier: GPL-3.0-or-later
# Sends a program's status to Nectar Island. Needs curl. See README.md.
#   ./island-status.sh '{ "program": "My quota", "text": "62% left", "value": 62 }'
#   ./island-status.sh '{ "program": "My quota", "remove": true }'
set -eu

if [ "$(uname)" = Darwin ]; then
    folder="$HOME/Library/Application Support/Nectarlink"
else
    folder="${XDG_DATA_HOME:-$HOME/.local/share}/Nectarlink"
fi
file="${NECTARLINK_APP_DIR:-$folder}/api-token.json"
if [ ! -f "$file" ]; then
    echo "Turn on Local automation API in NectarLink: Settings > Connection." >&2
    exit 1
fi
# Read each time: the port and the token can change.
port=$(sed -n 's/.*"port"[^0-9]*\([0-9][0-9]*\).*/\1/p' "$file")
token=$(sed -n 's/.*"token"[^"]*"\([0-9a-f]*\)".*/\1/p' "$file")

# The token goes in through a pipe, so no other user sees it in the list of processes.
# The first time this waits for your answer in NectarLink's window, up to 45 seconds.
printf 'header = "Authorization: Bearer %s"\n' "$token" |
    curl -sS --config - --max-time 75 -H 'Content-Type: application/json' \
        --data-binary "$1" "http://127.0.0.1:$port/v1/island"
echo
