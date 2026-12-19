#!/bin/sh
# Run on Linux with two freshly published SDK folders and the upstream archives.
# Usage: package.sh saver/ free/ go1.27.5.linux-amd64.tar.gz ziglang-0.14.1-linux-x86_64.whl
set -eu
[ "$#" -eq 4 ] || exit 2
base=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
tmp=$(mktemp -d "$PWD/.tank-go.XXXXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
dst="$tmp/portable"
mkdir -p "$dst/toolchain"
echo "174b28eaedab04ef98bf14ee72d24122d14f66fcde618c76028b61d9f88fff91  $3" | sha256sum -c -
echo "6eb9d4d759b292c83810dbee2e9e8e3fbfbf01d864e6e9811bae711fd74e1c2f  $4" | sha256sum -c -
for tier in saver free; do
    python3 "$base/../publish_sdk_blackbox.py" --verify --platform linux --out "$1"
    grep -q "\"tier\":\"$tier\"" "$1/budget.json"
    cp -R "$1" "$dst/$tier"
    chmod +x "$dst/$tier/bin/tank_arena"
    shift
done
tar xzf "$1" -C "$dst/toolchain"
unzip -qo "$2" -d "$dst/toolchain"
for file in build.sh go.sh tank-zig-cc README.md; do
    cp "$base/$file" "$dst/"
done
chmod +x "$dst/build.sh" "$dst/go.sh" "$dst/tank-zig-cc"
tar --owner=0 --group=0 -C "$tmp" -czf tank-sdk-go-linux-x86_64.tar.gz portable
