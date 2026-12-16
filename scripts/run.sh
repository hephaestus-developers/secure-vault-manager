#!/usr/bin/env bash
# ==============================================================================
# @file scripts/run.sh
# @brief Script khởi chạy ứng dụng Desktop hoặc công cụ CLI của SVM.
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"

TARGET="app"
BUILD_MODE="debug"

usage() {
    cat <<EOF
Sử dụng: ./scripts/run.sh [TÙY CHỌN] [-- CÁC THAM SỐ TRUYỀN VÀO APP]

Tùy chọn:
  --app              Khởi chạy ứng dụng Desktop (Mặc định)
  --cli              Khởi chạy công cụ dòng lệnh svm-cli
  --host             Khởi chạy tiến trình svm-native-host
  -r, --release      Chạy phiên bản Release
  -d, --debug        Chạy phiên bản Debug (Mặc định)
  -h, --help         Hiển thị hướng dẫn này

Ví dụ:
  ./scripts/run.sh
  ./scripts/run.sh --cli -- --help
  ./scripts/run.sh -r
EOF
    exit 0
}

EXTRA_ARGS=()
while [[ $# -gt 0 ]]; do
    case "$1" in
        --app)
            TARGET="app"
            shift
            ;;
        --cli)
            TARGET="cli"
            shift
            ;;
        --host)
            TARGET="host"
            shift
            ;;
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
        --)
            shift
            EXTRA_ARGS=("$@")
            break
            ;;
        *)
            EXTRA_ARGS+=("$1")
            shift
            ;;
    esac
done

cd "${ROOT_DIR}"

CARGO_FLAGS=()
if [[ "${BUILD_MODE}" == "release" ]]; then
    CARGO_FLAGS+=(--release)
fi

case "${TARGET}" in
    cli) PACKAGE="svm-cli"; BIN="svm-cli" ;;
    host) PACKAGE="svm-native-host"; BIN="svm-native-host" ;;
    *) PACKAGE="svm-desktop"; BIN="svm" ;;
esac

echo "==> [SVM Run] Thực thi: ${BIN} ${EXTRA_ARGS[*]:-}"
exec cargo run -p "${PACKAGE}" --bin "${BIN}" ${CARGO_FLAGS[@]+"${CARGO_FLAGS[@]}"} -- ${EXTRA_ARGS[@]+"${EXTRA_ARGS[@]}"}
