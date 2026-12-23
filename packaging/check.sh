#!/usr/bin/env bash
# Tries an installed Sidewise: alone, with three files, and from Git the way the
# README describes it. Leaves a picture of each window.
#
#   packaging/check.sh 'PROGRAM, WRITTEN AS IN THE SETTINGS OF GIT' FOLDER
set -euo pipefail
sidewise=$1
mkdir -p "$2"
out=$(cd "$2" && pwd)
run() { eval "$sidewise \"\$@\""; }

run --version
run --example --screenshot "$out/files.png"
run --example-merge --screenshot "$out/merge.png"

work=$(mktemp -d)
cd "$work"
git init -q
printf 'one\ntwo\nthree\n' > numbers.txt
git add numbers.txt
git -c user.name=Nobody -c user.email=nobody@example.invalid commit -q -m "Three numbers"
printf 'one\n2\nthree\nfour\n' > numbers.txt
git config difftool.sidewise.cmd "$sidewise --screenshot \"$out/git.png\" \"\$LOCAL\" \"\$REMOTE\""
git difftool --no-prompt --tool=sidewise
cd - > /dev/null
rm -rf "$work"

for picture in files merge git; do
    test -s "$out/$picture.png"
done
echo "Everything started."
