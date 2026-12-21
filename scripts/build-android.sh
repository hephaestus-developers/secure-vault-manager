#!/usr/bin/env bash
# ==============================================================================
# @file scripts/build-android.sh
# @brief Script biên dịch APK của ứng dụng Android (Debug/Release).
# @author Hai Pham Ngoc <ngochai285nd@gmail.com>
# @copyright (c) 2026 Hephaestus Developers. All rights reserved.
# ==============================================================================

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
ANDROID_DIR="${ROOT_DIR}/android"
GRADLE_FILE="${ANDROID_DIR}/app/build.gradle.kts"
DIST_DIR="${ROOT_DIR}/dist/android"

VARIANT="debug"
ABIS="arm64-v8a,armeabi-v7a,x86_64"
INSTALL=false

show_help() {
    cat <<'HELP'
Sử dụng: ./scripts/build-android.sh [TÙY CHỌN]

Biên dịch lõi Rust và ứng dụng Android, rồi chép APK vào dist/android/.

  -r, --release    Bản phát hành đã rút gọn và ký (mặc định: debug)
  -a, --abi ABI    Chỉ biên dịch cho các bộ xử lý này, cách nhau bằng dấu phẩy:
                   arm64-v8a, armeabi-v7a, x86_64 (mặc định: cả ba)
  -i, --install    Cài APK vào điện thoại hoặc máy ảo đang kết nối
  -h, --help       Hiển thị hướng dẫn này

Bản phát hành cần khóa ký:
  SVM_KEYSTORE            Đường dẫn tới keystore
  SVM_KEY_ALIAS           Tên khóa
  SVM_KEYSTORE_PASSWORD   Mật khẩu keystore (script sẽ hỏi nếu chưa đặt)
  SVM_KEY_PASSWORD        Mật khẩu khóa (mặc định: giống mật khẩu keystore)
HELP
}

fail() {
    echo "Lỗi: $1" >&2
    shift
    for line in "$@"; do echo "    ${line}" >&2; done
    exit 1
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        -r|--release) VARIANT="release"; shift ;;
        -a|--abi)
            [[ $# -ge 2 ]] || fail "Thiếu giá trị cho $1."
            ABIS="$2"; shift 2 ;;
        -i|--install) INSTALL=true; shift ;;
        -h|--help) show_help; exit 0 ;;
        *) echo "Tùy chọn không hợp lệ: $1" >&2; show_help >&2; exit 1 ;;
    esac
done

# --- Công cụ ------------------------------------------------------------------

TARGETS=""
IFS=',' read -r -a ABI_LIST <<< "${ABIS}"
[[ ${#ABI_LIST[@]} -gt 0 ]] || fail "Danh sách bộ xử lý đang trống."
for abi in "${ABI_LIST[@]}"; do
    case "${abi}" in
        arm64-v8a) TARGETS="${TARGETS} aarch64-linux-android" ;;
        armeabi-v7a) TARGETS="${TARGETS} armv7-linux-androideabi" ;;
        x86_64) TARGETS="${TARGETS} x86_64-linux-android" ;;
        *) fail "Bộ xử lý không hợp lệ: '${abi}'. Hãy dùng arm64-v8a, armeabi-v7a hoặc x86_64." ;;
    esac
done

command -v cargo >/dev/null 2>&1 || fail "Chưa cài Rust. Xem https://rustup.rs"
if [[ -n "${JAVA_HOME:-}" ]]; then
    JAVA_BIN="${JAVA_HOME}/bin/"
else
    JAVA_BIN=""
fi
"${JAVA_BIN}java" -version >/dev/null 2>&1 || fail "Chưa cài Java. Cần JDK 17 trở lên."

if command -v rustup >/dev/null 2>&1; then
    INSTALLED="$(cd "${ROOT_DIR}" && rustup target list --installed)"
    MISSING=""
    for target in ${TARGETS}; do
        grep -qx "${target}" <<< "${INSTALLED}" || MISSING="${MISSING} ${target}"
    done
    [[ -z "${MISSING}" ]] || fail "Thiếu target Rust. Hãy chạy:" "rustup target add${MISSING}"
fi

# Gradle cũng ưu tiên local.properties trước biến môi trường.
SDK=""
if [[ -f "${ANDROID_DIR}/local.properties" ]]; then
    SDK="$(sed -n 's/^sdk\.dir=//p' "${ANDROID_DIR}/local.properties" | tr -d '\r')"
fi
if [[ -z "${SDK}" ]]; then
    for folder in "${ANDROID_HOME:-}" "${ANDROID_SDK_ROOT:-}" "${HOME}/Android/Sdk" "${HOME}/Library/Android/sdk"; do
        if [[ -n "${folder}" && -d "${folder}" ]]; then SDK="${folder}"; break; fi
    done
fi
[[ -n "${SDK}" && -d "${SDK}" ]] || fail "Không tìm thấy Android SDK. Hãy đặt biến ANDROID_HOME."
export ANDROID_HOME="${SDK}"

# Phiên bản chỉ khai báo ở một nơi: android/app/build.gradle.kts.
NDK="$(sed -n 's/.*ndkVersion = "\(.*\)".*/\1/p' "${GRADLE_FILE}")"
API="$(sed -n 's/.*release(\([0-9]*\)).*minorApiLevel = \([0-9]*\).*/\1.\2/p' "${GRADLE_FILE}")"
[[ -n "${NDK}" && -n "${API}" ]] || fail "Không đọc được phiên bản SDK và NDK trong ${GRADLE_FILE}."
PACKAGES=""
[[ -d "${SDK}/platforms/android-${API}" ]] || PACKAGES="${PACKAGES} \"platforms;android-${API}\""
[[ -d "${SDK}/ndk/${NDK}" ]] || PACKAGES="${PACKAGES} \"ndk;${NDK}\""
[[ -z "${PACKAGES}" ]] || fail "Android SDK thiếu gói. Hãy chạy:" \
    "\"${SDK}/cmdline-tools/latest/bin/sdkmanager\"${PACKAGES}"

# --- Khóa ký ------------------------------------------------------------------

if [[ "${VARIANT}" == "release" ]]; then
    if [[ -z "${SVM_KEYSTORE:-}" || -z "${SVM_KEY_ALIAS:-}" ]]; then
        fail "Bản phát hành cần khóa ký, nếu không APK sẽ không cài được." \
            "Tạo khóa (một lần, rồi giữ một bản sao ở nơi an toàn):" \
            "  keytool -genkeypair -keystore ~/svm-release.jks -alias svm -keyalg RSA -keysize 4096 -validity 10000" \
            "Rồi đặt:" \
            "  export SVM_KEYSTORE=~/svm-release.jks SVM_KEY_ALIAS=svm"
    fi
    [[ -f "${SVM_KEYSTORE}" ]] || fail "Không tìm thấy keystore: ${SVM_KEYSTORE}"
    SVM_KEYSTORE="$(cd "$(dirname "${SVM_KEYSTORE}")" && pwd)/$(basename "${SVM_KEYSTORE}")"
    if [[ -z "${SVM_KEYSTORE_PASSWORD:-}" ]]; then
        [[ -t 0 ]] || fail "Chưa đặt SVM_KEYSTORE_PASSWORD."
        read -r -s -p "Mật khẩu keystore: " SVM_KEYSTORE_PASSWORD
        echo
    fi
    SVM_KEY_PASSWORD="${SVM_KEY_PASSWORD:-${SVM_KEYSTORE_PASSWORD}}"
    export SVM_KEYSTORE SVM_KEY_ALIAS SVM_KEYSTORE_PASSWORD SVM_KEY_PASSWORD
    # Báo sai mật khẩu ngay, thay vì sau khi biên dịch xong.
    "${JAVA_BIN}keytool" -list -keystore "${SVM_KEYSTORE}" -alias "${SVM_KEY_ALIAS}" \
        -storepass:env SVM_KEYSTORE_PASSWORD >/dev/null 2>&1 \
        || fail "Không mở được khóa '${SVM_KEY_ALIAS}'. Hãy kiểm tra mật khẩu và tên khóa."
fi

ADB="${SDK}/platform-tools/adb"
if [[ "${INSTALL}" == true ]]; then
    [[ -x "${ADB}" ]] || fail "Không tìm thấy adb. Hãy cài gói platform-tools của Android SDK."
    "${ADB}" get-state >/dev/null 2>&1 || fail "Cần đúng một thiết bị đang kết nối và đã cho phép gỡ lỗi USB." \
        "Xem danh sách: \"${ADB}\" devices" \
        "Nếu có nhiều thiết bị, hãy chọn một: export ANDROID_SERIAL=<mã thiết bị>"
fi

# --- Biên dịch ----------------------------------------------------------------

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "${ROOT_DIR}/Cargo.toml" | head -n 1)"
if [[ "${VARIANT}" == "release" ]]; then TASK="assembleRelease"; else TASK="assembleDebug"; fi

echo "==> [SVM Android] Biên dịch bản ${VARIANT} ${VERSION} (${ABIS})..."
(cd "${ANDROID_DIR}" && ./gradlew ":app:${TASK}" "-Psvm.abis=${ABIS}")

BUILT="${ANDROID_DIR}/app/build/outputs/apk/${VARIANT}/app-${VARIANT}.apk"
[[ -f "${BUILT}" ]] || fail "Không thấy APK tại ${BUILT}."

NAME="secure-vault-manager-${VERSION}"
[[ "${#ABI_LIST[@]}" -ne 1 ]] || NAME="${NAME}-${ABIS}"
[[ "${VARIANT}" == "release" ]] || NAME="${NAME}-debug"
APK="${DIST_DIR}/${NAME}.apk"
mkdir -p "${DIST_DIR}"
cp "${BUILT}" "${APK}"
echo "==> [SVM Android] Đã tạo: ${APK} ($(($(wc -c < "${APK}") / 1024)) KB)"

if [[ "${INSTALL}" == true ]]; then
    echo "==> [SVM Android] Cài vào thiết bị..."
    # Không tự gỡ bản cũ: gỡ ứng dụng là xóa kho trên điện thoại.
    "${ADB}" install -r "${APK}" || fail "Không cài được APK." \
        "Nếu báo INSTALL_FAILED_UPDATE_INCOMPATIBLE: bản đang cài được ký bằng khóa khác (debug và release khác khóa)." \
        "Phải gỡ bản đó trước. Gỡ ứng dụng sẽ XÓA KHO trên điện thoại, nên hãy đồng bộ ra tệp .svm trước."
fi
