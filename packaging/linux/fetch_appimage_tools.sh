#!/usr/bin/env bash
# Tải appimagetool và runtime ở phiên bản cố định, chỉ giữ lại khi SHA-256 khớp.
set -euo pipefail

DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

fetch() {
    local name="$1" sha="$2" url="$3"
    local dest="$DIR/$name"
    if [[ -f "$dest" ]] && echo "$sha  $dest" | sha256sum --check --status; then
        return 0
    fi
    curl --fail --silent --show-error --location --output "$dest.download" "$url" || return 1
    if ! echo "$sha  $dest.download" | sha256sum --check --status; then
        rm -f "$dest.download"
        echo "   [!] SHA-256 không khớp: $name" >&2
        return 1
    fi
    chmod +x "$dest.download"
    mv "$dest.download" "$dest"
}

fetch appimagetool ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 \
    https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage || exit 1
fetch runtime-x86_64 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
    https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 || exit 1
