#!/usr/bin/env bash
# LEVEL=--max selects the max level. Round trip through files: compress, then `fitsq v` in a new process; its SHA-256 must match sha256sum of the original.
F=./target/release/fitszip.exe; T=$(mktemp -d); export F T
one() { o="$T/$BASHPID.fq"; "$F" c $LEVEL "$1" "$o" >/dev/null || { echo "FAIL compress $1"; return; }
  a=$("$F" v "$o" | grep -oE 'sha256 [0-9a-f]{64}' | cut -c8-)
  case "$1" in *.gz) b=$(gzip -dc "$1" | sha256sum | cut -c1-64);; *) b=$(sha256sum < "$1" | cut -c1-64);; esac
  [ -n "$a" ] && [ "$a" = "$b" ] && echo "OK $(stat -c %s "$o") $1" || echo "FAIL $1"; rm -f "$o"; }
export -f one
printf '%s\0' "${@:2}" | xargs -0 -P "$1" -I{} bash -c 'one "$1"' _ {}
rm -rf "$T"
