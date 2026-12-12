#!/bin/sh
set -eu
export LC_ALL=C
umask 077

bin_dir=$(CDPATH='' cd "$(dirname "$0")" && pwd)
base=/mnt/us/paperdrop
[ ! -L "$base" ]
mkdir -p "$base"
run=$(mktemp -d "$base/run.XXXXXX")
binary=$bin_dir/paperdrop
mode=${1:-check}
case "$mode" in check|receive) ;; *) exit 2 ;; esac

check() {
    expected=$(cat "$bin_dir/paperdrop.sha256") || return
    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum < "$binary") || return
    else
        actual=$(busybox sha256sum < "$binary") || return
    fi
    if [ "${actual%% *}" != "$expected" ]; then
        echo 'PaperDrop binary checksum mismatch' >&2
        return 1
    fi
    [ -x "$binary" ] || chmod +x "$binary" || return
    "$binary" --version && "$binary" capabilities && "$binary" doctor
}

result=0
if [ "$mode" = receive ]; then
    {
        check && "$binary" --config "$bin_dir/receive.json" receive
    } > "$run/report.log" 2>&1 || result=$?
else
    check > "$run/report.log" 2>&1 || result=$?
fi
printf 'exit=%s\n' "$result" > "$run/status.txt"
marker=$(mktemp "$base/.latest.XXXXXX")
trap 'rm -f "$marker"' EXIT
trap 'exit 1' HUP INT TERM
printf '%s\n' "${run##*/}" > "$marker"
mv -f "$marker" "$base/latest-run.txt"
exit "$result"
