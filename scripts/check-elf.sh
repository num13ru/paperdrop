#!/bin/sh
set -eu
export LC_ALL=C

binary=${1:?Pass the Kindle release binary path}
kind=$(file -b "$binary")
elf=$(llvm-readelf -h -A -l -d "$binary")
if ! printf '%s\n' "$kind" | grep -Eq '^ELF 32-bit LSB (pie )?executable, ARM, .*statically linked' ||
   ! printf '%s\n' "$elf" | grep -Eq 'Description: ARM v7$' ||
   ! printf '%s\n' "$elf" | grep -Eq 'Description: AAPCS VFP$' ||
   printf '%s\n' "$elf" | grep -Eq '(^[[:space:]]+INTERP[[:space:]]|\(NEEDED\))'; then
    echo 'Artifact must be a static little-endian ARMv7 hard-float executable.' >&2
    exit 1
fi
printf '%s\n' "$kind" "$elf"
