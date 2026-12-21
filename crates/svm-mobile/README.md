# svm-mobile

The vault core for a phone app, called from Kotlin through [UniFFI](https://mozilla.github.io/uniffi-rs/).
There is no Android app yet; this crate is the part it will load.

It covers unlocking (password, recovery key, fingerprint), items, 2FA codes, website matching for
autofill, the password generator, and syncing with an `.svm` file (`docs/16`). Android supplies the
`KeyStore` interface, which keeps the key for fingerprint unlock.

## Build for Android

With the NDK in `$NDK` and Android 8.0 (API 26) as the minimum:

```sh
rustup target add aarch64-linux-android
BIN=$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin
export CC_aarch64_linux_android=$BIN/aarch64-linux-android26-clang
export AR_aarch64_linux_android=$BIN/llvm-ar
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER=$CC_aarch64_linux_android
cargo build -p svm-mobile --lib --release --target aarch64-linux-android
```

Copy `libsvm_mobile.so` to `app/src/main/jniLibs/arm64-v8a/`.

## Generate the Kotlin code

```sh
cargo build -p svm-mobile --lib
cargo run -p svm-mobile --features bindgen --bin uniffi-bindgen -- \
  generate --library target/debug/libsvm_mobile.so --language kotlin --out-dir <folder>
```

The Kotlin code needs `net.java.dev.jna:jna:<version>@aar`.
