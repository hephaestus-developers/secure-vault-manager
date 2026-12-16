#!/usr/bin/env bash
# ==============================================================================
# @file scripts/build.sh
# @brief Script biên dịch toàn bộ dự án Secure Vault Manager (SVM).
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

BUILD_TYPE="Debug"
PACKAGES=(--workspace)

usage() {
    cat <<EOF
Sử dụng: ./scripts/build.sh [TÙY CHỌN]

Tùy chọn:
  -r, --release      Biên dịch ở chế độ tối ưu (Release mode)
  -d, --debug        Biên dịch ở chế độ kiểm thử (Debug mode - Mặc định)
  --app-only         Chỉ biên dịch ứng dụng Desktop (svm, crate svm-desktop)
  --core-only        Chỉ biên dịch Rust Core (svm-core)
  --cli-only         Chỉ biên dịch công cụ dòng lệnh (svm-cli)
  --host-only        Chỉ biên dịch Native Messaging Host (svm-native-host)
  -h, --help         Hiển thị hướng dẫn này

Ví dụ:
  ./scripts/build.sh --release
  ./scripts/build.sh --app-only
EOF
    exit 0
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        -r|--release)
            BUILD_TYPE="Release"
            shift
            ;;
        -d|--debug)
            BUILD_TYPE="Debug"
            shift
            ;;
        --app-only)
            PACKAGES=(-p svm-desktop)
            shift
            ;;
        --core-only)
            PACKAGES=(-p svm-core)
            shift
            ;;
        --cli-only)
            PACKAGES=(-p svm-cli)
            shift
            ;;
        --host-only)
            PACKAGES=(-p svm-native-host)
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

CARGO_FLAGS=()
PROFILE_DIR="debug"
if [[ "${BUILD_TYPE}" == "Release" ]]; then
    CARGO_FLAGS+=(--release)
    PROFILE_DIR="release"
fi

echo "==> [SVM Build] Bắt đầu biên dịch dự án ở chế độ [${BUILD_TYPE}]..."

cd "${ROOT_DIR}"
cargo build "${PACKAGES[@]}" ${CARGO_FLAGS[@]+"${CARGO_FLAGS[@]}"}

echo "==> [SVM Build] Hoàn tất thành công! Binaries nằm tại: target/${PROFILE_DIR}/"
