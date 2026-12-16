#!/usr/bin/env bash
# ==============================================================================
# @file packaging/cargo-build.sh
# @brief Biên dịch các binary cần đóng gói (svm, svm-cli, svm-native-host) bằng Cargo.
#        Dùng chung cho các script đóng gói Linux và macOS.
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
#
# Sử dụng: source packaging/cargo-build.sh; svm_cargo_build <release|debug> [target-triple]
# Sau khi gọi, biến SVM_BIN_DIR trỏ tới thư mục chứa các binary.
# ==============================================================================

svm_cargo_build() {
    local mode="${1:-release}"
    local triple="${2:-}"
    local root
    root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

    local args=(build --locked -p svm-desktop -p svm-cli -p svm-native-host)
    if [[ "${mode}" == "release" ]]; then
        args+=(--release)
    fi
    if [[ -n "${triple}" ]]; then
        args+=(--target "${triple}")
    fi

    echo "==> [Cargo] cargo ${args[*]}"
    (cd "${root}" && cargo "${args[@]}")

    if [[ -n "${triple}" ]]; then
        SVM_BIN_DIR="${root}/target/${triple}/${mode}"
    else
        SVM_BIN_DIR="${root}/target/${mode}"
    fi
    export SVM_BIN_DIR

    local bin
    for bin in svm svm-cli svm-native-host; do
        if [[ ! -f "${SVM_BIN_DIR}/${bin}" ]]; then
            echo "Lỗi: Không tìm thấy ${SVM_BIN_DIR}/${bin}" >&2
            return 1
        fi
    done
}
