#!/bin/sh
set -eu
base=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
case "${1:-}" in
  free|saver) tier=$1 ;;
  *) echo "Usage: ./build.sh free|saver" >&2; exit 2 ;;
esac
cd "$base/$tier/templates/go"
"$base/go.sh" build -trimpath -o "$base/$tier/my_go_bot" .
echo "Built $tier/my_go_bot"
