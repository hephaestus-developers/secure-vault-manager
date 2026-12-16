# Changelog

All notable changes to Secure Vault Manager are listed here, newest first.

The layout follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Versions use calendar numbering: `YEAR.MONTH.PATCH`.

## [Unreleased]

### Before you upgrade

- **Back up your vault.** The first unlock with your master password upgrades it to a
  new format. Older app versions cannot open it after that.
- Older versions also cannot read new encrypted backups or new attachments.
- This version still reads old vaults, backups, and attachments.

### Security

- Master passwords and recovery keys now use 600,000 PBKDF2 rounds instead of 100,000.
  This makes a stolen vault harder to guess.
- HTTPS logins and 2FA codes are no longer filled on unencrypted HTTP pages.
  Pages on your own computer (`localhost`) still work.
- Filling from the popup no longer sends passwords to frames from other sites, such as ads.
- Passkeys report "user verified" only after a real fingerprint or system password check.
- New attachments are rejected if their end has been cut off. Add old attachments again
  to protect them too.
- SSH keys stop working as soon as they are trashed or deleted.
- SSH signing is refused if approval is required but cannot be requested, or if the vault
  locks while waiting for approval.
- Passwords waiting to be imported are wiped from memory when the vault locks.
- Encryption now uses the `ring` library instead of custom code. Existing data stays readable.

### Added

- Database items: fields for each database engine, a connection URI and command builder,
  and autofill for database web pages.
- Extension tests, TypeScript type checking, and a GitHub CI workflow.

### Changed

- The desktop app is rewritten in Rust with GPUI Kit instead of Qt 6. It keeps the same
  layout, themes, icons, and translations, and no longer needs Qt libraries to run. On Linux it
  needs a Vulkan or EGL graphics driver.
- Redesigned light and dark themes: softer dark mode, a teal accent, a flat item list, and fewer
  outlines. Both themes now share one style template.
- Sites that require user verification now show a system prompt each time you use a passkey.
  Other sites show no prompt and are told you were not verified, so some may ask for an
  extra step.
- Importing and exporting now require an unlocked vault.
- A Rust crash in a background thread no longer closes the app. A crash during a direct call
  from the desktop UI still does.
- AppImage tools are downloaded and hash-checked during packaging instead of stored in the
  repository.

### Fixed

- Creating a passkey now fails with an error if the key could not be saved. Before, the site
  was told it worked, which could lock you out.
- Resetting a vault keeps its attachments with the backup instead of deleting them.
- Exporting no longer changes the permissions of the destination folder.
- A failed attachment export no longer leaves a partial file behind.
- If saving an item fails, the app no longer keeps the unsaved change in memory.
- The app waits for open browser and SSH connections when closing, to prevent a crash.
- 2FA code fields are detected more accurately, and the autofill menu stays within one form.
- Tests no longer write to your real browser folders, and C++ test failures are no longer hidden.
- Documentation now states the correct recovery key length (24 characters).

## [2026.11.0] - 2026-11-25

First version with calendar numbering. The project was numbered 0.1.0 before this.

### Added

- **Vault:** encrypted local storage, multiple vaults, nine item types, custom fields,
  revision history, trash, and encrypted attachments.
- **Unlocking:** master password, fingerprint or system login, and a 24-character recovery key.
- **Desktop app:** Qt 6 interface with light and dark themes, English and Vietnamese,
  setup wizard, system tray, auto-lock, and vault reset.
- **Browser extension:** autofill, save prompts, unlocking from a web page, and sync with the
  desktop app, for Chrome, Edge, Brave, and Firefox.
- **Passkeys:** create and use passkeys on websites, with a fallback to the browser's own.
- **2FA:** one-time codes, QR code scanning, and autofill for codes split across several boxes.
- **SSH agent:** key generation, and approval before signing.
- **Import and export:** Bitwarden, 1Password, KeePass, CSV, and encrypted SVM backups.
- **Packaging:** builds for Linux, Windows, and macOS.
- **Documentation:** requirements, architecture, file format, threat model, and privacy policy.

### Changed

- Recovery keys are now 24 characters long. Older 16-character keys still work.
- The extension connects to the desktop app without a pairing PIN.
- The save prompt has three states and can ignore chosen sites.
- The app program was renamed to `svm`, with app ID `io.github.hephaestus.svm`.

### Fixed

- 2FA secrets in Base32 are decoded correctly.
- Save prompts no longer flicker or appear twice on single-page apps.
- The passkey window appears above page content and works inside frames.
- Maximized windows have square corners.
- Windows builds include the required system features.

### Security

- Stricter checks on website addresses and passkey sites.
- The clipboard is cleared automatically, and copied secrets are hidden from clipboard history.
- Memory protection and use of the operating system's key storage.

[Unreleased]: https://github.com/hephaestus-developers/secure-vault-manager/compare/744bcd1...HEAD
[2026.11.0]: https://github.com/hephaestus-developers/secure-vault-manager/commits/744bcd1
