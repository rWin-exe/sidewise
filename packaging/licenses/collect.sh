#!/usr/bin/env bash
# Writes the licenses of everything that the finished program holds into one file.
# Needs jq and cargo-about ("cargo install cargo-about --features cli").
#
#   packaging/licenses/collect.sh THIRD-PARTY.txt
set -euo pipefail
out=$(realpath "$1")
cd "$(dirname "$0")/../.."
cargo about generate --locked --fail -c packaging/licenses/about.toml packaging/licenses/about.hbs -o "$out"

# Two fonts are left. Noto Sans is no library, and the text about Hack holds several
# licenses at once, which the tool can't sort.
add() {
    printf '\n%s\n%s\n\n' "$(printf '=%.0s' {1..80})" "$1"
    cat "$2"
}
fonts=$(cargo metadata --format-version 1 --locked | jq -er '.packages[] | select(.name == "epaint_default_fonts") | .manifest_path')
{
    add 'The font Noto Sans, by the Noto project authors' assets/fonts/LICENSE-NotoSans.txt
    add 'The font Hack' "$(dirname "$fonts")/fonts/Hack-Regular.txt"
} >> "$out"
