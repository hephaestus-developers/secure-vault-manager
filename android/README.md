# Secure Vault Manager for Android

A native Kotlin app (Jetpack Compose) over the same Rust core as the desktop app
(`crates/svm-mobile`). It works offline. The Internet permission is only for syncing with a computer
on the same network, after its QR code was scanned; see
[local network sync](../docs/17.%20Local%20Network%20Sync.md). Devices can also exchange changes
through an encrypted `.svm` file that the user moves or keeps in a synced folder; see
[the merge rules](../docs/16.%20Sync%20and%20Merge%20Rules.md).

Needs Android 8.0 (API 26) or later.

## Build

You need JDK 17 or later, Rust, and the Android SDK with these packages:

```sh
sdkmanager "platforms;android-37.1" "ndk;30.0.16138531"
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
```

Point `ANDROID_HOME` at the SDK, or write `sdk.dir=/path/to/sdk` in `local.properties`. Then, from the
root of the repository:

```sh
./scripts/build-android.sh                       # debug APK, in dist/android/
./scripts/build-android.sh --abi arm64-v8a -i    # one processor, and install it
./scripts/build-android.sh --release             # signed release, see below
```

On Windows use `scripts\build-android.ps1`. The script checks the tools first and says what is missing.
To call Gradle yourself, in this folder:

```sh
./gradlew :app:assembleDebug                      # all processors
./gradlew :app:assembleDebug -Psvm.abis=arm64-v8a # one processor, quicker
./gradlew :app:installDebug
```

Gradle builds the Rust library and generates its Kotlin code. The version comes from the
workspace's `Cargo.toml`.

## Test

```sh
./gradlew :app:testDebugUnitTest          # login form detection, item fields
./gradlew :app:connectedDebugAndroidTest  # the real core and the screens, on a phone or emulator
```

Use an emulator or a phone without a vault for the second one: it creates and removes vaults, and
the app is uninstalled afterwards.

## Autofill in Chrome

Chrome fills in from its own password manager until you choose "Autofill using another service" in
its settings. The app shows a shortcut to that setting while it is needed.

## Release

A release is signed with the key named by these variables. Without them the APK is unsigned and
cannot be installed.

| Variable | Value |
| :--- | :--- |
| `SVM_KEYSTORE` | Full path of the keystore |
| `SVM_KEYSTORE_PASSWORD` | Its password |
| `SVM_KEY_ALIAS` | Name of the key |
| `SVM_KEY_PASSWORD` | Password of the key |

```sh
keytool -genkeypair -keystore ~/svm-release.jks -alias svm -keyalg RSA -keysize 4096 -validity 10000  # once
export SVM_KEYSTORE=~/svm-release.jks SVM_KEY_ALIAS=svm
./scripts/build-android.sh --release   # asks for the password
```

Keep the key and a copy of it safe: Android installs an update only when it is signed with the same
key, and uninstalling the app deletes the vault on the phone.

## Where things are

| Path in `app/src/main/java/…/svm` | Contents |
| :--- | :--- |
| `Session.kt` | The one open vault, shared by the app and autofill; auto-lock |
| `BiometricKeyStore.kt` | Fingerprint unlock with the Android Keystore |
| `ComputerSync.kt` | Connecting to the computer whose QR code was scanned |
| `SyncFiles.kt` | Reading and writing the sync file |
| `ItemFields.kt` | Which fields each item type has |
| `Language.kt` | The language of the app, chosen in its settings |
| `ui/` | Screens; `Theme.kt` has the colours and fonts of the desktop app, `Widgets.kt` the parts all screens share |
| `QrImages.kt`, `ui/ScanScreen.kt` | Scanning a QR code, for 2FA or for syncing; the Rust core reads it, and the camera is only asked for there |
| `autofill/` | Filling and saving logins in browsers and apps; `KeyboardRows.kt` has the suggestions above the keyboard |

## Not there yet

Attachments and earlier versions, using passkeys (they are shown and kept), and editing more than
one website of a login. Editing an item on the phone leaves the parts it does not show as they were.
