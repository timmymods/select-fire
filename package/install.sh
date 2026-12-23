#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 || $1 == --help || $1 == -h ]]; then
  echo 'Usage: ./install.sh /path/to/PengVIn/mods'
  echo 'Installs Select Fire and preserves existing user settings.'
  [[ $# == 1 && ( $1 == --help || $1 == -h ) ]] && exit 0
  exit 2
fi
src=$(cd -- "$(dirname -- "$0")" && pwd -P)/select-fire
mods=$1
[[ -d $mods ]] || { echo "Mods directory not found: $mods" >&2; exit 1; }
[[ -f $src/libselect_fire.so && -f $src/mod.toml && -f $src/select-fire.ini ]] || { echo 'Incomplete package.' >&2; exit 1; }
[[ $(uname -m) == x86_64 ]] || { echo 'This build requires x86-64 Linux.' >&2; exit 1; }
dst=$mods/select-fire
mkdir -p -- "$dst"
for file in libselect_fire.so mod.toml; do
  tmp=$(mktemp "$dst/.select-fire-install.XXXXXX")
  if ! cp -- "$src/$file" "$tmp" || ! chmod 644 "$tmp" || ! mv -f -- "$tmp" "$dst/$file"; then
    rm -f -- "$tmp"
    echo "Could not install $file" >&2
    exit 1
  fi
done
if [[ ! -e $dst/select-fire.ini ]]; then
  cp -n -- "$src/select-fire.ini" "$dst/select-fire.ini"
fi
printf 'Installed to %s\nRestart PengVIn and enable Select Fire if needed.\n' "$dst"
