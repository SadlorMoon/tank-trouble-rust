#!/bin/sh
set -eu
base=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
export GOROOT="$base/toolchain/go"
export PATH="$GOROOT/bin:$base/toolchain/ziglang:$base:$PATH"
export GOTOOLCHAIN=local CGO_ENABLED=1 CC=tank-zig-cc GOPROXY=off
export GOENV=off GOWORK=off GOFLAGS=-buildvcs=false
export GOMAXPROCS="${GOMAXPROCS:-2}"
exec "$GOROOT/bin/go" "$@"
