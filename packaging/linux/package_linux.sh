#!/usr/bin/env bash
# ==============================================================================
# Comprehensive packaging script for Linux:
# Generates Portable Directory, TAR.GZ, DEB, RPM, and AppImage formats
# from the Cargo-built binaries (svm, svm-cli, svm-native-host).
# ==============================================================================
set -euo pipefail
umask 022

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

cd "$PROJECT_ROOT"

APP_NAME="secure-vault-manager"
VERSION="2026.12.1"
ARCH="x86_64"
DIST_DIR="$PROJECT_ROOT/dist"
BUILD_MODE="release"

FORMAT_ALL=true
BUILD_TAR=false
BUILD_DEB=false
BUILD_RPM=false
BUILD_APPIMAGE=false

usage() {
    cat << EOF
Sử dụng: $(basename "$0") [TÙY CHỌN]

Định dạng xuất xưởng:
  --all              Đóng gói tất cả định dạng (TAR.GZ, DEB, RPM, AppImage - Mặc định)
  --tar              Chỉ đóng gói thư mục Portable và file .tar.gz
  --deb              Chỉ đóng gói gói Debian / Ubuntu (.deb)
  --rpm              Chỉ đóng gói gói Red Hat / Fedora (.rpm)
  --appimage         Chỉ đóng gói gói Portable AppImage (All-in-one tự chứa)

Tùy chọn cấu hình:
  -r, --release      Chế độ Release tối ưu hóa dung lượng (Mặc định)
  -d, --debug        Chế độ Debug kèm debug symbols
  -h, --help         Hiển thị hướng dẫn này

Ví dụ:
  ./packaging/linux/package_linux.sh              # Đóng gói toàn bộ các định dạng
  ./packaging/linux/package_linux.sh --appimage   # Chỉ tạo file AppImage
  ./packaging/linux/package_linux.sh --deb        # Chỉ tạo file .deb
EOF
    exit 0
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --all)
            FORMAT_ALL=true
            shift
            ;;
        --tar)
            FORMAT_ALL=false
            BUILD_TAR=true
            shift
            ;;
        --deb)
            FORMAT_ALL=false
            BUILD_DEB=true
            shift
            ;;
        --rpm)
            FORMAT_ALL=false
            BUILD_RPM=true
            shift
            ;;
        --appimage)
            FORMAT_ALL=false
            BUILD_APPIMAGE=true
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
        *)
            echo "Lỗi: Tham số không hợp lệ '$1'" >&2
            usage
            ;;
    esac
done

if [[ "${FORMAT_ALL}" == true ]]; then
    BUILD_TAR=true
    BUILD_DEB=true
    BUILD_RPM=true
    BUILD_APPIMAGE=true
fi

BUNDLE_DIR="$DIST_DIR/${APP_NAME}-${VERSION}-linux-${ARCH}"

echo "===================================================="
echo "  Packaging $APP_NAME v$VERSION for Linux ($ARCH)"
echo "  Mode: [${BUILD_MODE^^}]"
echo "  Targets: TAR=$BUILD_TAR, DEB=$BUILD_DEB, RPM=$BUILD_RPM, AppImage=$BUILD_APPIMAGE"
echo "===================================================="

# -----------------------------------------------------------------------------
# 1. Build binaries via Cargo
# -----------------------------------------------------------------------------
echo "-> [1/5] Building application (${BUILD_MODE} mode)..."
# shellcheck source=../cargo-build.sh
source "$PROJECT_ROOT/packaging/cargo-build.sh"
svm_cargo_build "${BUILD_MODE}"

mkdir -p "$DIST_DIR"

# -----------------------------------------------------------------------------
# 2. Portable staging directory (shared by TAR.GZ & AppImage)
# -----------------------------------------------------------------------------
prepare_bundle_dir() {
    if [[ -d "$BUNDLE_DIR" && -x "$BUNDLE_DIR/bin/svm" ]]; then
        return 0
    fi

    echo "-> Preparing Portable Staging Directory: $BUNDLE_DIR"
    rm -rf "$BUNDLE_DIR"
    mkdir -p "$BUNDLE_DIR/bin"
    mkdir -p "$BUNDLE_DIR/share/applications"
    mkdir -p "$BUNDLE_DIR/share/icons/hicolor/scalable/apps"

    install -m 755 "$SVM_BIN_DIR/svm" "$SVM_BIN_DIR/svm-cli" "$SVM_BIN_DIR/svm-native-host" "$BUNDLE_DIR/bin/"
    ln -sf bin/svm "$BUNDLE_DIR/svm"

    # Strip symbols in release mode
    if [[ "${BUILD_MODE}" == "release" ]]; then
        strip --strip-unneeded "$BUNDLE_DIR/bin/"* 2>/dev/null || true
    fi

    # Desktop & Assets
    if [[ -f "$SCRIPT_DIR/io.github.hephaestus.svm.desktop" ]]; then
        cp -p "$SCRIPT_DIR/io.github.hephaestus.svm.desktop" "$BUNDLE_DIR/share/applications/"
    fi
    if [[ -f "$SCRIPT_DIR/icons/hicolor/scalable/apps/io.github.hephaestus.svm.svg" ]]; then
        cp -p "$SCRIPT_DIR/icons/hicolor/scalable/apps/io.github.hephaestus.svm.svg" "$BUNDLE_DIR/share/icons/hicolor/scalable/apps/"
        cp -p "$SCRIPT_DIR/icons/hicolor/scalable/apps/io.github.hephaestus.svm.svg" "$BUNDLE_DIR/svm.svg"
    fi
    cp -p "$PROJECT_ROOT/README.md" "$BUNDLE_DIR/" 2>/dev/null || true
    if [[ -f "$PROJECT_ROOT/LICENSE" ]]; then cp -p "$PROJECT_ROOT/LICENSE" "$BUNDLE_DIR/"; fi
}

# -----------------------------------------------------------------------------
# 3. Build Portable TAR.GZ Package
# -----------------------------------------------------------------------------
if [[ "${BUILD_TAR}" == true ]]; then
    prepare_bundle_dir
    echo "-> Creating Portable TAR.GZ: $DIST_DIR/${APP_NAME}-${VERSION}-linux-${ARCH}.tar.gz"
    TAR_FILE="$DIST_DIR/${APP_NAME}-${VERSION}-linux-${ARCH}.tar.gz"
    (cd "$DIST_DIR" && tar -czf "$(basename "$TAR_FILE")" "$(basename "$BUNDLE_DIR")")
    echo "       ✓ Generated: $(basename "$TAR_FILE") ($(du -h "$TAR_FILE" | cut -f1))"
fi

# -----------------------------------------------------------------------------
# 4. Build Debian (.deb) Package (Native System Package)
# -----------------------------------------------------------------------------
if [[ "${BUILD_DEB}" == true ]]; then
    echo "-> Building Debian (.deb) package (native system dependencies)..."
    rm -f "$PROJECT_ROOT/build/packages"/*.deb "$DIST_DIR"/*.deb
    "$SCRIPT_DIR/build-deb.sh" "--${BUILD_MODE}"

    # Copy to dist/
    for deb in "$PROJECT_ROOT/build/packages"/*.deb; do
        if [[ -f "$deb" ]]; then
            cp -p "$deb" "$DIST_DIR/"
            echo "       ✓ Generated: $(basename "$deb") ($(du -h "$deb" | cut -f1))"
        fi
    done
fi

# -----------------------------------------------------------------------------
# 5. Build Red Hat (.rpm) Package (Native System Package)
# -----------------------------------------------------------------------------
if [[ "${BUILD_RPM}" == true ]]; then
    echo "-> Building RPM (.rpm) package (native system dependencies)..."
    rm -f "$PROJECT_ROOT/build/packages"/*.rpm "$DIST_DIR"/*.rpm
    "$SCRIPT_DIR/build-rpm.sh" "--${BUILD_MODE}" 2>/dev/null || true

    # Copy to dist/
    for rpm in "$PROJECT_ROOT/build/packages"/*.rpm; do
        if [[ -f "$rpm" ]]; then
            cp -p "$rpm" "$DIST_DIR/"
            echo "       ✓ Generated: $(basename "$rpm") ($(du -h "$rpm" | cut -f1))"
        fi
    done
fi

# -----------------------------------------------------------------------------
# 6. Build Portable AppImage (All-in-one Standalone Package)
# -----------------------------------------------------------------------------
if [[ "${BUILD_APPIMAGE}" == true ]]; then
    prepare_bundle_dir
    echo "-> Building Portable AppImage (all-in-one)..."

    APPIMAGE_TOOL=""
    RUNTIME_FILE="$SCRIPT_DIR/runtime-x86_64"

    if "$SCRIPT_DIR/fetch_appimage_tools.sh"; then
        APPIMAGE_TOOL="$SCRIPT_DIR/appimagetool"
    fi

    if [[ -n "$APPIMAGE_TOOL" ]]; then
        APPDIR="$DIST_DIR/.appdir"
        rm -rf "$APPDIR"
        mkdir -p "$APPDIR"
        cp -dpR "$BUNDLE_DIR"/* "$APPDIR/"

        # AppImage entry point setup
        rm -f "$APPDIR/svm"
        ln -sf bin/svm "$APPDIR/AppRun"
        cp -p "$SCRIPT_DIR/io.github.hephaestus.svm.desktop" "$APPDIR/"
        if [[ -f "$SCRIPT_DIR/icons/hicolor/scalable/apps/io.github.hephaestus.svm.svg" ]]; then
            cp -p "$SCRIPT_DIR/icons/hicolor/scalable/apps/io.github.hephaestus.svm.svg" "$APPDIR/"
            ln -sf io.github.hephaestus.svm.svg "$APPDIR/.DirIcon"
        fi

        APPIMAGE_PKG="$DIST_DIR/${APP_NAME}-${VERSION}-${ARCH}.AppImage"

        RUNTIME_ARG=""
        if [[ -f "$RUNTIME_FILE" ]]; then
            RUNTIME_ARG="--runtime-file $RUNTIME_FILE"
        fi

        ARCH=x86_64 "$APPIMAGE_TOOL" --appimage-extract-and-run $RUNTIME_ARG "$APPDIR" "$APPIMAGE_PKG" >/dev/null 2>&1 || \
        ARCH=x86_64 "$APPIMAGE_TOOL" $RUNTIME_ARG "$APPDIR" "$APPIMAGE_PKG" >/dev/null 2>&1 || true

        rm -rf "$APPDIR"
        if [[ -f "$APPIMAGE_PKG" ]]; then
            chmod +x "$APPIMAGE_PKG"
            echo "       ✓ Generated: $(basename "$APPIMAGE_PKG") ($(du -h "$APPIMAGE_PKG" | cut -f1))"
        else
            echo "   [!] Không thể tạo AppImage (yêu cầu FUSE hoặc runtime tương thích)."
        fi
    else
        echo "   [!] Không tải hoặc xác minh được appimagetool, bỏ qua AppImage."
    fi
fi

echo ""
echo "===================================================="
echo "✓ All Linux Packages Processed Successfully!"
echo "  Artifacts located in: $DIST_DIR"
echo "===================================================="
ls -lh "$DIST_DIR"/*.tar.gz "$DIST_DIR"/*.deb "$DIST_DIR"/*.rpm "$DIST_DIR"/*.AppImage 2>/dev/null || true

# Tự động sinh mã băm SHA256SUMS và release-manifest.json
if [[ -x "$PROJECT_ROOT/scripts/generate-manifest.sh" ]]; then
    echo ""
    "$PROJECT_ROOT/scripts/generate-manifest.sh"
fi
