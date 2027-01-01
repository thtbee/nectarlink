# SPDX-License-Identifier: GPL-3.0-or-later
# Additional permission: LICENSES/APP-STORE-EXCEPTION.md
# shellcheck shell=bash
# A second PC for the file tests (ios/Tests/files/RealTransferTests.swift). Sourced by
# test.sh. The simulator reads this Mac's files, so the tests get its folder:
#
#   link        its pairing link
#   files/      what it receives
#   send/<n>    a file the test puts here, naming one per line what the PC should send
#   send/<n>.done  appears once they've arrived, or .failed
files_pc_start() {
    local client=$1 dir
    dir=$(mktemp -d /tmp/nl-files.XXXXXX)
    files_pc=$dir
    mkdir -p "$dir/send" "$dir/files"
    cat >"$dir/node.toml" <<TOML
name = "Files PC"
data_dir = "$dir/data"
lan = false
[files]
folder = "$dir/files"
[clipboard]
receive = "file"
TOML
    "$client" --log info daemon --config "$dir/node.toml" >"$dir/files-pc.log" 2>&1 &
    files_pc_pids=($!)
    # A code is good for five minutes and the tests can take longer to get here, so a new one
    # is shown until somebody took it.
    (
        until grep -q "NectarLink is running as" "$dir/files-pc.log"; do sleep 0.2; done
        until grep -q "Paired with" "$dir/files-pair.log" 2>/dev/null; do
            "$client" --data-dir "$dir/data" pair >"$dir/files-pair.log" 2>&1 &
            pairing=$!
            until grep -q 'nectarlink://pair' "$dir/files-pair.log" || ! kill -0 "$pairing" 2>/dev/null; do sleep 0.2; done
            if grep -o 'nectarlink://pair[^"[:space:]]*' "$dir/files-pair.log" | head -1 | grep . >"$dir/link.part"; then
                mv "$dir/link.part" "$dir/link"
            fi
            wait "$pairing" || sleep 1
        done
    ) &
    files_pc_pids+=($!)
    (
        while :; do
            for order in "$dir"/send/*.order; do
                [ -e "$order" ] || continue
                files=()
                while IFS= read -r file; do [ -z "$file" ] || files+=("$file"); done <"$order"
                mv "$order" "${order%.order}.taken"
                if "$client" --data-dir "$dir/data" send "Files iPhone" "${files[@]}" >>"$dir/files-send.log" 2>&1; then
                    touch "${order%.order}.done"
                else
                    touch "${order%.order}.failed"
                fi
            done
            sleep 0.2
        done
    ) &
    files_pc_pids+=($!)
}

# Keeps the logs in $1.
files_pc_stop() {
    kill "${files_pc_pids[@]}" 2>/dev/null || true
    cp "$files_pc"/*.log "$1/" 2>/dev/null || true
    rm -rf "${files_pc:?}"
}
