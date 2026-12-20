#!/usr/bin/env bash
# ==============================================================================
# @file packaging/linux/build-rpm.sh
# @brief Build Red Hat / Fedora package (.rpm) for Secure Vault Manager
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/../.." && pwd)"

PKG_BASE_NAME="secure-vault-manager"
PKG_VERSION="2026.12.1"
BUILD_MODE="release"

usage() {
    cat << EOF
Sử dụng: $(basename "$0") [TÙY CHỌN]

Tùy chọn đóng gói RPM:
  -r, --release      Đóng gói bản xuất xưởng Release (Mặc định: tối ưu dung lượng, strip symbols)
  -d, --debug        Đóng gói bản kiểm thử Debug (giữ nguyên debug symbols)
  -h, --help         Hiển thị hướng dẫn này

Ví dụ:
  ./packaging/linux/build-rpm.sh              # Đóng gói Native Release
  ./packaging/linux/build-rpm.sh --debug      # Đóng gói bản Debug (.rpm)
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

EXTRA_SPEC_HEADERS=""
if [[ "${BUILD_MODE}" == "release" ]]; then
    BUILD_LABEL="Release"
    PKG_NAME="${PKG_BASE_NAME}"
else
    BUILD_LABEL="Debug"
    PKG_NAME="${PKG_BASE_NAME}-debug"
    EXTRA_SPEC_HEADERS="Provides: ${PKG_BASE_NAME} = %{version}-%{release}
Conflicts: ${PKG_BASE_NAME}
%define __strip /bin/true
%global debug_package %{nil}"
fi

RPM_ROOT="${ROOT_DIR}/build/packages/rpmbuild-${BUILD_MODE}"
OUTPUT_DIR="${ROOT_DIR}/build/packages"

echo "======================================================================"
echo "==> [Build RPM] Chế độ đóng gói: [${BUILD_LABEL^^}]"
echo "==> [Build RPM] Gói mục tiêu: ${PKG_NAME}-${PKG_VERSION}"
echo "======================================================================"

# Biên dịch các binary bằng Cargo (bỏ qua bước nào đã cập nhật)
# shellcheck source=../cargo-build.sh
source "${ROOT_DIR}/packaging/cargo-build.sh"
svm_cargo_build "${BUILD_MODE}"

echo "==> [Build RPM] Chuẩn bị môi trường rpmbuild tại: ${RPM_ROOT}"
rm -rf "${RPM_ROOT}"
mkdir -p "${RPM_ROOT}"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}
mkdir -p "${OUTPUT_DIR}"

SPEC_FILE="${RPM_ROOT}/SPECS/${PKG_NAME}.spec"

cat << EOF > "${SPEC_FILE}"
Name:           ${PKG_NAME}
Version:        ${PKG_VERSION}
Release:        1%{?dist}
Summary:        Enterprise-grade zero-knowledge local password and credential manager
License:        MIT
URL:            https://github.com/hephaestus-developers/secure-vault-manager
Requires:       libxcb, libxkbcommon, libxkbcommon-x11
Recommends:     vulkan-loader, libwayland-client, mesa-vulkan-drivers
${EXTRA_SPEC_HEADERS}

%description
Secure Vault Manager is a high-performance, private, and secure credential vault
with a native GPUI interface and a zero-knowledge Rust core.

%install
rm -rf \$RPM_BUILD_ROOT
mkdir -p \$RPM_BUILD_ROOT/opt/secure-vault-manager
mkdir -p \$RPM_BUILD_ROOT/usr/bin
mkdir -p \$RPM_BUILD_ROOT/usr/share/applications
mkdir -p \$RPM_BUILD_ROOT/usr/share/metainfo
mkdir -p \$RPM_BUILD_ROOT/usr/share/icons/hicolor
mkdir -p \$RPM_BUILD_ROOT/etc/chromium/native-messaging-hosts
mkdir -p \$RPM_BUILD_ROOT/etc/opt/chrome/native-messaging-hosts
mkdir -p \$RPM_BUILD_ROOT/usr/lib/mozilla/native-messaging-hosts

mkdir -p \$RPM_BUILD_ROOT/opt/secure-vault-manager/bin
install -m 755 "${SVM_BIN_DIR}/svm" "${SVM_BIN_DIR}/svm-cli" "${SVM_BIN_DIR}/svm-native-host" \$RPM_BUILD_ROOT/opt/secure-vault-manager/bin/

if [ "${BUILD_MODE}" = "release" ]; then
    strip --strip-unneeded \$RPM_BUILD_ROOT/opt/secure-vault-manager/bin/* || true
fi

ln -sf /opt/secure-vault-manager/bin/svm \$RPM_BUILD_ROOT/usr/bin/svm
ln -sf /opt/secure-vault-manager/bin/svm-cli \$RPM_BUILD_ROOT/usr/bin/svm-cli
ln -sf /opt/secure-vault-manager/bin/svm-native-host \$RPM_BUILD_ROOT/usr/bin/svm-native-host

mkdir -p \$RPM_BUILD_ROOT/usr/share/bash-completion/completions
mkdir -p \$RPM_BUILD_ROOT/usr/share/zsh/site-functions
mkdir -p \$RPM_BUILD_ROOT/usr/share/fish/vendor_completions.d
"${SVM_BIN_DIR}/svm-cli" completions bash > \$RPM_BUILD_ROOT/usr/share/bash-completion/completions/svm-cli
"${SVM_BIN_DIR}/svm-cli" completions zsh > \$RPM_BUILD_ROOT/usr/share/zsh/site-functions/_svm-cli
"${SVM_BIN_DIR}/svm-cli" completions fish > \$RPM_BUILD_ROOT/usr/share/fish/vendor_completions.d/svm-cli.fish

install -m 644 "${ROOT_DIR}/packaging/linux/io.github.hephaestus.svm.desktop" \$RPM_BUILD_ROOT/usr/share/applications/
install -m 644 "${ROOT_DIR}/packaging/linux/io.github.hephaestus.svm.metainfo.xml" \$RPM_BUILD_ROOT/usr/share/metainfo/
if [ -d "${ROOT_DIR}/packaging/linux/icons/hicolor" ]; then
    cp -r "${ROOT_DIR}/packaging/linux/icons/hicolor/"* \$RPM_BUILD_ROOT/usr/share/icons/hicolor/
fi

sed 's|@SVM_NATIVE_HOST_PATH@|/opt/secure-vault-manager/bin/svm-native-host|g' \
    "${ROOT_DIR}/packaging/native-messaging/chrome.json.in" \
    > \$RPM_BUILD_ROOT/etc/chromium/native-messaging-hosts/io.hephaestus.secure_vault_manager.json
cp \$RPM_BUILD_ROOT/etc/chromium/native-messaging-hosts/io.hephaestus.secure_vault_manager.json \
   \$RPM_BUILD_ROOT/etc/opt/chrome/native-messaging-hosts/io.hephaestus.secure_vault_manager.json

sed 's|@SVM_NATIVE_HOST_PATH@|/opt/secure-vault-manager/bin/svm-native-host|g' \
    "${ROOT_DIR}/packaging/native-messaging/firefox.json.in" \
    > \$RPM_BUILD_ROOT/usr/lib/mozilla/native-messaging-hosts/io.hephaestus.secure_vault_manager.json

%files
/opt/secure-vault-manager/
/usr/bin/svm
/usr/bin/svm-cli
/usr/bin/svm-native-host
/usr/share/applications/io.github.hephaestus.svm.desktop
/usr/share/metainfo/io.github.hephaestus.svm.metainfo.xml
/usr/share/icons/hicolor/*
/usr/share/bash-completion/completions/svm-cli
/usr/share/zsh/site-functions/_svm-cli
/usr/share/fish/vendor_completions.d/svm-cli.fish
/etc/chromium/native-messaging-hosts/io.hephaestus.secure_vault_manager.json
/etc/opt/chrome/native-messaging-hosts/io.hephaestus.secure_vault_manager.json
/usr/lib/mozilla/native-messaging-hosts/io.hephaestus.secure_vault_manager.json
EOF

if command -v rpmbuild >/dev/null 2>&1; then
    echo "==> [Build RPM] Thực thi rpmbuild..."
    rpmbuild --define "_topdir ${RPM_ROOT}" -bb "${SPEC_FILE}"
    find "${RPM_ROOT}/RPMS" -name "*.rpm" -exec cp {} "${OUTPUT_DIR}/" \;
    echo "  ✓ Gói RPM đã được tạo thành công trong ${OUTPUT_DIR}/"
else
    echo "==> [Build RPM] rpmbuild spec file đã được tạo tại: ${SPEC_FILE}"
    echo "    (Mẹo: Cài đặt gói 'rpm' hoặc 'rpm-build' để đóng gói tệp .rpm hoàn chỉnh)"
fi
