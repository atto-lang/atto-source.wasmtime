#!/usr/bin/env bash
# Preserve the exact previously pinned wheel bytes, but extract only the solver.
set -euo pipefail
test "$#" -eq 1
dest=$1
test ! -e "$dest"
mkdir -p "$dest"
digest=794843e4946ade1561e40a75ffc1163b45d36b493fd6cc269ad1d6a65bddb8e5
curl --fail --silent --show-error --location --proto '=https' --max-time 60 https://pypi.org/pypi/z3-solver/4.13.3.0/json > "$dest/release.json"
url=$(jq -er --arg hash "$digest" '[.urls[] | select(.digests.sha256 == $hash and .packagetype == "bdist_wheel") | .url] | if length == 1 then .[0] else error("wheel identity mismatch") end' "$dest/release.json")
case "$url" in https://files.pythonhosted.org/*) ;; *) exit 1;; esac
curl --fail --silent --show-error --location --proto '=https' --max-time 120 "$url" > "$dest/wheel.zip"
printf '%s  %s\n' "$digest" "$dest/wheel.zip" | sha256sum --check
mapfile -t entries < <(unzip -Z1 "$dest/wheel.zip" | grep -E '(^|/)bin/z3$')
test "${#entries[@]}" = 1
unzip -p "$dest/wheel.zip" "${entries[0]}" > "$dest/z3"
chmod 700 "$dest/z3"
"$dest/z3" --version | grep -Fx 'Z3 version 4.13.3 - 64 bit'
