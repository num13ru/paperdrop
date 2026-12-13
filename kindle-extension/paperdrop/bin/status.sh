#!/bin/sh
set -eu

base=/mnt/us/paperdrop
run=$(cat "$base/latest-run.txt" 2>/dev/null) || run=
message='No capability report yet'
case "$run" in
    run.[a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9][a-zA-Z0-9])
        if [ "$(cat "$base/$run/status.txt" 2>/dev/null)" = 'exit=0' ]; then
            message='Last PaperDrop command completed. Fetch the report.'
        else
            message='Last PaperDrop command failed. Fetch the report.'
        fi
        ;;
esac
if [ -r "$base/app-status.txt" ]; then
    IFS= read -r message < "$base/app-status.txt" || message='PaperDrop status unavailable'
fi
printf '%s\n' "$message"
if command -v eips >/dev/null 2>&1; then
    eips 1 1 "$message"
fi
