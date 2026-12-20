#!/usr/bin/env bash
# ==============================================================================
# @file packaging/linux/build-deb.sh
# @brief Build Debian / Ubuntu package (.deb) for Secure Vault Manager
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"

PKG_BASE_NAME="secure-vault-manager"
# Phiên bản: ưu tiên biến môi trường SVM_VERSION (CI truyền từ tag), mặc định đọc từ Cargo.toml.
PKG_VERSION="${SVM_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' "${ROOT_DIR}/Cargo.toml" | head -n1)}"
PKG_ARCH="amd64"
BUILD_MODE="release"

usage() {
    cat << EOF
Sử dụng: $(basename "$0") [TÙY CHỌN]

Tùy chọn đóng gói:
  -r, --release      Đóng gói bản xuất xưởng Release (Mặc định: tối ưu kích thước, tự động strip symbols)
  -d, --debug        Đóng gói bản kiểm thử Debug (giữ nguyên debug symbols cho gdb/valgrind)
  -h, --help         Hiển thị hướng dẫn này

Ví dụ:
  ./packaging/linux/build-deb.sh              # Đóng gói Native Release
  ./packaging/linux/build-deb.sh --debug      # Đóng gói bản Debug
EOF
    exit 0
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        -r|--release)
            BUILD_MODE="release"
            shift
            ;;
        -d|--debug)
            BUILD_MODE="debug"
            shift
            ;;
        -h|--help)
            usage
            ;;
        *)
            echo "Lỗi: Tham số không hợp lệ '$1'" >&2
            usage
            ;;
    esac
done

if [[ "${BUILD_MODE}" == "release" ]]; then
    BUILD_LABEL="Release"
    PKG_NAME="${PKG_BASE_NAME}"
    DEB_NAME="${PKG_NAME}_${PKG_VERSION}_${PKG_ARCH}.deb"
    PKG_DESC_SUFFIX=""
else
    BUILD_LABEL="Debug"
    PKG_NAME="${PKG_BASE_NAME}-debug"
    DEB_NAME="${PKG_NAME}_${PKG_VERSION}_${PKG_ARCH}.deb"
    PKG_DESC_SUFFIX=" (Debug Build with DWARF Symbols)"
fi

echo "======================================================================"
echo "==> [Build DEB] Chế độ đóng gói: [${BUILD_LABEL^^}]"
echo "==> [Build DEB] Tên gói: ${DEB_NAME}"
echo "======================================================================"

# Biên dịch các binary bằng Cargo (bỏ qua bước nào đã cập nhật)
# shellcheck source=../cargo-build.sh
source "${ROOT_DIR}/packaging/cargo-build.sh"
svm_cargo_build "${BUILD_MODE}"

STAGING_DIR="${ROOT_DIR}/build/packages/deb-staging"
OUTPUT_DIR="${ROOT_DIR}/build/packages"
OPT_DIR="${STAGING_DIR}/opt/secure-vault-manager"

echo "==> [Build DEB] Chuẩn bị staging directory tại: ${STAGING_DIR}"
rm -rf "${STAGING_DIR}"
mkdir -p "${STAGING_DIR}/DEBIAN"
mkdir -p "${OPT_DIR}/bin"
mkdir -p "${STAGING_DIR}/usr/bin"
mkdir -p "${STAGING_DIR}/usr/share/applications"
mkdir -p "${STAGING_DIR}/usr/share/metainfo"
mkdir -p "${STAGING_DIR}/usr/share/doc/${PKG_NAME}"
mkdir -p "${STAGING_DIR}/etc/chromium/native-messaging-hosts"
mkdir -p "${STAGING_DIR}/etc/opt/chrome/native-messaging-hosts"
mkdir -p "${STAGING_DIR}/usr/lib/mozilla/native-messaging-hosts"
mkdir -p "${OUTPUT_DIR}"

# 1. Cài đặt các binary
echo "==> [Build DEB] Cài đặt binaries vào ${OPT_DIR}/bin..."
install -m 755 "${SVM_BIN_DIR}/svm" "${SVM_BIN_DIR}/svm-cli" "${SVM_BIN_DIR}/svm-native-host" "${OPT_DIR}/bin/"

# 2. Tối ưu hóa kích thước (Strip Symbols) nếu là bản RELEASE
if [[ "${BUILD_MODE}" == "release" ]]; then
    echo "==> [Build DEB] Đang tối ưu hóa kích thước: loại bỏ debug symbols (strip)..."
    strip --strip-unneeded "${OPT_DIR}/bin/svm" 2>/dev/null || true
    strip --strip-unneeded "${OPT_DIR}/bin/svm-cli" 2>/dev/null || true
    strip --strip-unneeded "${OPT_DIR}/bin/svm-native-host" 2>/dev/null || true
else
    echo "==> [Build DEB] Chế độ DEBUG: Giữ nguyên debug symbols cho gdb/valgrind."
fi

# 4. Tạo symlinks trong /usr/bin/ trỏ vào /opt/secure-vault-manager/bin/
echo "==> [Build DEB] Tạo symlinks trong /usr/bin/..."
ln -sf "/opt/secure-vault-manager/bin/svm" "${STAGING_DIR}/usr/bin/svm"
ln -sf "/opt/secure-vault-manager/bin/svm-cli" "${STAGING_DIR}/usr/bin/svm-cli"
ln -sf "/opt/secure-vault-manager/bin/svm-native-host" "${STAGING_DIR}/usr/bin/svm-native-host"

# Tự hoàn thành lệnh svm-cli cho bash, zsh và fish
install -d "${STAGING_DIR}/usr/share/bash-completion/completions" \
    "${STAGING_DIR}/usr/share/zsh/vendor-completions" \
    "${STAGING_DIR}/usr/share/fish/vendor_completions.d"
"${SVM_BIN_DIR}/svm-cli" completions bash > "${STAGING_DIR}/usr/share/bash-completion/completions/svm-cli"
"${SVM_BIN_DIR}/svm-cli" completions zsh > "${STAGING_DIR}/usr/share/zsh/vendor-completions/_svm-cli"
"${SVM_BIN_DIR}/svm-cli" completions fish > "${STAGING_DIR}/usr/share/fish/vendor_completions.d/svm-cli.fish"

# 5. Cài đặt Desktop Entry & AppStream Metadata
install -m 644 "${ROOT_DIR}/packaging/linux/io.github.hephaestus.svm.desktop" "${STAGING_DIR}/usr/share/applications/io.github.hephaestus.svm.desktop"
install -m 644 "${ROOT_DIR}/packaging/linux/io.github.hephaestus.svm.metainfo.xml" "${STAGING_DIR}/usr/share/metainfo/io.github.hephaestus.svm.metainfo.xml"

# 6. Cài đặt bộ Icons hicolor
echo "==> [Build DEB] Cài đặt hicolor icons..."
if [[ -d "${ROOT_DIR}/packaging/linux/icons/hicolor" ]]; then
    mkdir -p "${STAGING_DIR}/usr/share/icons/hicolor"
    cp -r "${ROOT_DIR}/packaging/linux/icons/hicolor/"* "${STAGING_DIR}/usr/share/icons/hicolor/"
fi

# 7. Cài đặt Native Messaging Manifests cấp hệ thống
sed 's|@SVM_NATIVE_HOST_PATH@|/opt/secure-vault-manager/bin/svm-native-host|g' \
    "${ROOT_DIR}/packaging/native-messaging/chrome.json.in" \
    > "${STAGING_DIR}/etc/chromium/native-messaging-hosts/io.hephaestus.secure_vault_manager.json"
cp "${STAGING_DIR}/etc/chromium/native-messaging-hosts/io.hephaestus.secure_vault_manager.json" \
   "${STAGING_DIR}/etc/opt/chrome/native-messaging-hosts/io.hephaestus.secure_vault_manager.json"

sed 's|@SVM_NATIVE_HOST_PATH@|/opt/secure-vault-manager/bin/svm-native-host|g' \
    "${ROOT_DIR}/packaging/native-messaging/firefox.json.in" \
    > "${STAGING_DIR}/usr/lib/mozilla/native-messaging-hosts/io.hephaestus.secure_vault_manager.json"

# 8. Cài đặt Copyright & License documentation
cat << 'EOF' > "${STAGING_DIR}/usr/share/doc/${PKG_NAME}/copyright"
Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/
Upstream-Name: Secure Vault Manager
Upstream-Contact: Hai Pham Ngoc <ngochai285nd@gmail.com>
Source: https://github.com/hephaestus-developers/secure-vault-manager

Files: *
Copyright: 2026 Hephaestus Developers
License: MIT

Files: debian/*
Copyright: 2026 Hephaestus Developers
License: MIT

License: MIT
 Permission is hereby granted, free of charge, to any person obtaining a copy
 of this software and associated documentation files (the "Software"), to deal
 in the Software without restriction, including without limitation the rights
 to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
 copies of the Software, and to permit persons to whom the Software is
 furnished to do so, subject to the following conditions:
 .
 The above copyright notice and this permission notice shall be included in all
 copies or substantial portions of the Software.
EOF

# 9. Tạo DEBIAN/control
INSTALLED_SIZE=$(du -sk "${STAGING_DIR}" | cut -f1)

CONFLICTS_LINE=""
PROVIDES_LINE=""
if [[ "${BUILD_MODE}" == "debug" ]]; then
    CONFLICTS_LINE="Conflicts: secure-vault-manager"
    PROVIDES_LINE="Provides: secure-vault-manager"
fi

# Phiên bản glibc tối thiểu: lấy symbol GLIBC_x.y cao nhất mà các binary thực sự tham chiếu.
GLIBC_MIN="$(objdump -T "${OPT_DIR}/bin/"* 2>/dev/null | grep -o 'GLIBC_[0-9][0-9.]*' | sed 's/GLIBC_//' | sort -uV | tail -n1 || true)"
GLIBC_MIN="${GLIBC_MIN:-2.31}"

# svm links libxcb / libxkbcommon and loads Vulkan (or EGL) and Wayland at runtime.
DEPENDS_LIST="libc6 (>= ${GLIBC_MIN}), libxcb1, libxkbcommon0, libxkbcommon-x11-0, libvulkan1 | libegl1"

cat << EOF > "${STAGING_DIR}/DEBIAN/control"
Package: ${PKG_NAME}
Version: ${PKG_VERSION}
Section: utils
Priority: optional
Architecture: ${PKG_ARCH}
Installed-Size: ${INSTALLED_SIZE}
Maintainer: Hai Pham Ngoc <ngochai285nd@gmail.com>
Depends: ${DEPENDS_LIST}
Recommends: libwayland-client0, libwayland-egl1, mesa-vulkan-drivers, libglib2.0-bin
Homepage: https://github.com/hephaestus-developers/secure-vault-manager
Description: Enterprise-grade zero-knowledge local password and credential manager${PKG_DESC_SUFFIX}
 Secure Vault Manager (SVM) is a high-performance offline password and secret
 vault. It features end-to-end encryption using ChaCha20-Poly1305 and Argon2id,
 WebAuthn passkey management, TOTP authenticator tokens, and SSH agent socket
 integration.
EOF

if [[ -n "${CONFLICTS_LINE}" ]]; then
    echo "${CONFLICTS_LINE}" >> "${STAGING_DIR}/DEBIAN/control"
fi
if [[ -n "${PROVIDES_LINE}" ]]; then
    echo "${PROVIDES_LINE}" >> "${STAGING_DIR}/DEBIAN/control"
fi

# 10. Chuẩn hóa phân quyền và thực hiện build gói .deb
echo "==> [Build DEB] Đang đóng gói .deb bằng dpkg-deb..."
find "${STAGING_DIR}" -type d -exec chmod 755 {} +
find "${STAGING_DIR}/opt/secure-vault-manager/bin" -type f -exec chmod 755 {} +
find "${STAGING_DIR}/usr/share" -type f -exec chmod 644 {} +
find "${STAGING_DIR}/etc" -type f -exec chmod 644 {} +
chmod 755 "${STAGING_DIR}/DEBIAN"
chmod 644 "${STAGING_DIR}/DEBIAN/control"

dpkg-deb --build --root-owner-group "${STAGING_DIR}" "${OUTPUT_DIR}/${DEB_NAME}"

DEB_SIZE=$(ls -lh "${OUTPUT_DIR}/${DEB_NAME}" | awk '{print $5}')
UI_SIZE=$(ls -lh "${OPT_DIR}/bin/svm" | awk '{print $5}')

echo "======================================================================"
echo "  ✓ Gói Debian đã được tạo thành công:"
echo "    - File: ${OUTPUT_DIR}/${DEB_NAME} (Dung lượng: ${DEB_SIZE})"
echo "    - Giao diện svm (UI): ${UI_SIZE}"
echo "======================================================================"
