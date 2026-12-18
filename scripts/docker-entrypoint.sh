#!/bin/sh
set -eu
# An image change selects a fresh binary. Restarts of this image retain its installed update.
base=/usr/local/lib/easyapi/easyapi
image=$(cat /usr/local/lib/easyapi/image.sha256)
runtime="/var/lib/easyapi-runtime/$image"
umask 077
mkdir -p "$runtime"
if [ ! -e "$runtime/easyapi" ]; then
    tmp=$(mktemp "$runtime/.bootstrap.XXXXXX")
    trap 'rm -f "$tmp"' EXIT
    cp "$base" "$tmp"
    chmod 0755 "$tmp"
    sync -f "$tmp"
    if ! ln "$tmp" "$runtime/easyapi"; then
        test -x "$runtime/easyapi"
    fi
    rm -f "$tmp"
    sync -f "$runtime"
    trap - EXIT
fi
exec "$runtime/easyapi" "$@"
