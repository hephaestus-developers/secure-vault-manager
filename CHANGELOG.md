# Changelog

All notable changes to Secure Vault Manager are listed here, newest first.

The layout follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Versions use calendar numbering: `YEAR.MONTH.PATCH`.

## [Unreleased]

### Added

- An Android app (Android 8.0 or later) with your items, 2FA codes, fingerprint unlock, autofill,
  and syncing with the desktop app. Its lock screen is the vault door of the desktop app, which
  opens and closes the same way. A lost recovery key can be replaced in its settings. 2FA QR codes
  are scanned with the camera or read from a picture, and autofill suggestions appear above the
  keyboard on Android 11 or later. Vaults can be added, renamed and deleted, and the app speaks
  English or Vietnamese whatever the language of the phone. Build it from `android/`.
- **Sync with a phone over the local network** (Settings → Data). The phone scans a QR code, both
  devices show the same number, and nothing is sent until you allow it on the computer. The vault
  goes directly from one device to the other, encrypted. You look through the changes on the phone.
  Syncing with an `.svm` file still works.

### Fixed

- Syncing a newly set up device no longer renames the vault it joins. Update every device to get
  this.

## [2026.12.2] - 2026-12-21

### Before you upgrade

- **Back up your vault.** The first unlock upgrades it to a new format (v6), which older app
  versions refuse to open. The previous file is kept next to it as `vault.svm.v<old>-backup`.
- Older versions cannot import backups made by this version. Update all your devices before you
  sync them.

### Added

- **Sync between devices with a file** (Settings → Data). Devices share one encrypted `.svm` file,
  in a synced folder or carried over by hand. You see what changes before it happens, and choose
  what to keep when an item was edited on both sides. Deleted items are deleted everywhere, and a
  copy of the vault is kept before each sync. Attachments and edit history are not synced.
- `svm-mobile`, the vault core for a future Android app. There is no app yet.

### Changed

- Importing a backup skips items that are already the same, so they get no needless history entry.

### Security

- Only the store extension, and builds you load unpacked yourself, may talk to the app. Before,
  any installed extension whose name contained "Secure Vault Manager" was let in.
- SSH requests that come through a forwarded agent always show the warning and are never
  remembered. Before, a request from the last host of a chain looked like a local one.
- "Allow once" for the command line now ends when the vault locks or access is revoked, also for
  a connection that stays open.
- Password strength now measures how hard a password is to guess. `Password123!` is weak, and a
  passphrase of several words is strong. Saved passwords are scored again when the vault opens.
- Secrets that were shortened in memory are now wiped completely.

### Fixed

- AI assistants that send a request right after the previous answer no longer get "Too many calls
  at once" by mistake.
- `svm-cli init` refuses to run where a vault already exists. Before, it replaced the vault
  without asking.
- An item brought back from the trash by importing a backup no longer loses its attachments and
  history 30 days later.
- Restoring an older version of an item that was edited more than 20 times restores the version
  you picked.
- Attachment files are deleted only after the vault is saved. When a save fails, nothing changes.
- A failed master password or recovery key change is no longer applied by the next save.
- Scanning a 2FA QR code keeps its algorithm, number of digits, and period, so sites with 8 digits,
  60 seconds, or SHA-256 / SHA-512 get correct codes. Scan the QR code again for 2FA codes that were
  saved without these settings.
- Biometric unlock from the browser no longer freezes the app while the system asks for it.
- The browser, SSH, and command line channels keep working after a temporary system error.
- Websites that read the public key of a new passkey in the browser now get it.
- KDE and X11 desktops no longer show a second title bar.

### Performance

- Importing saves the vault once instead of once per item.

## [2026.12.1] - 2026-12-20

### Before you upgrade

- **Back up your vault.** The first unlock upgrades it to a new format (v5, Argon2id).
  Older app versions refuse to open it after that, so they cannot misread the new item types
  as logins. The previous file is kept next to it as `vault.svm.v<old>-backup`.
- Older versions also cannot import new encrypted backups or new attachments.
- This version still reads old vaults, backups, and attachments.

### Security

- Generated passwords are now fully uniform: before, 28 of the 76 characters came up about a third more often than the rest, which made passwords slightly easier to guess.
- Master passwords and recovery keys now use Argon2id (64 MiB of memory per guess) instead
  of PBKDF2. Guessing the password of a stolen vault with GPUs is much more expensive.
  Older vaults switch over on their first unlock.
- The vault file records which algorithms it uses, and its whole header is now checked
  when the vault opens. Editing any header byte makes the vault refuse to open.
- Encrypted `.svm` backups also use Argon2id. Older backups can still be imported.
- HTTPS logins and 2FA codes are no longer filled on unencrypted HTTP pages.
  Pages on your own computer (`localhost`) still work.
- Filling from the popup no longer sends passwords to frames from other sites, such as ads.
- Passkeys report "user verified" only after a real fingerprint or system password check.
- New attachments are rejected if their end has been cut off. Add old attachments again
  to protect them too.
- SSH keys stop working as soon as they are trashed or deleted.
- SSH private keys have their own hidden field. Before, they were shown in the notes. Keys
  already there move to the new field.
- SSH signing is refused if approval is required but cannot be requested, or if the vault
  locks while waiting for approval.
- Passwords waiting to be imported are wiped from memory when the vault locks.
- Encryption now uses the `ring` library instead of custom code. Existing data stays readable.
- The extension's popup no longer reads passwords or 2FA codes itself to copy them. The
  desktop app copies them, so they get its clipboard protections: hidden from clipboard
  history and cleared after a delay.
- Web pages can no longer trick you into clicking the autofill menu or the passkey **Save**
  or **Sign In** button. Clicks are refused when the page made them itself, when they come
  in the first 0.3 seconds, or when the button is transparent or covered.
- A request for a password or 2FA code that does not say which site it comes from is now
  refused. Before, it was allowed.
- A login saved for an IPv6 address, such as `http://[::1]`, is filled only on that address.
  Before, it matched every website opened by an IPv6 address.
- The extension no longer asks for the `tabs` permission.
- The app and the command line can no longer overwrite each other's changes: only one of them
  can change the vault at a time, and the other opens it read-only.
- Turning off approval of SSH signing is now stored inside the encrypted vault, so another
  program cannot turn it off by editing the settings file.
- The browser bridge only accepts connections from `svm-native-host`.
- `svm-cli` asks for the master password without showing it, reads it with `--password-stdin`,
  and warns when it is given on the command line.
- The QR scanner no longer copies the 2FA code to the clipboard on its own. Press **Copy**
  to copy it.

### Added

- **Command line access without the master password**: turn on **Settings → Developer → Allow
  Command Line Access**, and `svm-cli` uses the vault that is open in the app. The app shows which
  command asks, and can remember your answer for that terminal for some minutes. Deleting
  for good is asked about every time.
- New item type **Environment**: a set of environment variables. Paste or import a `.env` file;
  values can be references to other items.
- `svm-cli run` starts a command with an environment or the references in a `.env` file;
  `svm-cli read` prints one value; `svm-cli inject` fills in a template; `svm-cli env` manages
  environments. References look like `svm://Vault/Item/field`; the link button next to a field
  copies one.
- **MCP server for AI assistants** (`svm-cli mcp`): assistants can find items and ask to run a
  command with an environment you shared with them. They never get secret values from the vault, values in
  the output are replaced, and you approve each command. Off by default.
- SSH agent: ECDSA keys, and Windows. The approval dialog shows the program, what is signed
  (sign-in, Git, or other data), and the server, and can remember the answer. Each key can
  always ask, or not be offered at all.
- `svm-cli ssh git-setup` makes Git sign with a key in the vault, and `svm-cli ssh doctor` checks
  the setup. `svm-cli completions` prints completions for bash, zsh, and fish.
- Post-quantum sealed backups: export items for another vault's public key
  (X25519 + ML-KEM-768). Only that vault can open the file, and no shared password is
  needed. In the app: **Settings → Data → Export for Recipient** and **Copy Public Key**.
  In the CLI: `svm-cli identity` and `svm-cli export --recipient <KEY|@FILE>`.
  Importing a sealed backup needs no password.
- Database items:
  - Pick the database type from a list (PostgreSQL, MySQL, Oracle, Elasticsearch, and more) or
    type your own. A known type fills in its default port; a port you set yourself is kept.
  - One click adds a SID, an alias, or connection options.
  - Management URLs, for tools such as Kibana, phpMyAdmin, or the MinIO console that use the
    database's own account. The extension fills that account there.
  - CLI: `--db-type`, `--db-host`, `--db-port`, and `--db-name` for `item add` and `item edit`.
- Custom logos: while editing an item, click its logo to choose an image or paste one. It is
  scaled down to at most 128×128 pixels, stored inside the encrypted vault, and included in
  backups. Editing the item in an older app version can drop the logo.
- Autofill rule **Only fill on this exact host and port**, for services that share one machine.
  It is the default for the management URLs of databases.
- Credit cards: card type (recognised from the number, or picked from a list), valid-from
  date, issuing bank, phone numbers, website, PIN, and credit and cash limits. The PIN is
  hidden like the security code.
- Identities: first name, initial, last name, gender, birth date, work, address, phone
  numbers, email, username, and website. An email or phone number saved in the old contact
  field moves to its own field.
- Servers: an admin console (URL, username, password) and a hosting provider (name, website,
  support URL, support phone). The console password is hidden like the main one.
- New item type **Bank Account**: bank, name on account, account type, account number, routing
  number, SWIFT, IBAN, PIN, website, and branch name, phone, and address. The account number,
  IBAN, and PIN are hidden. The editor points out mistyped IBANs, SWIFT codes, and US routing
  numbers.
- Times in the app (last modified, history, passkeys) are shown in the computer's time zone
  instead of UTC.
- New lock screen: a vault door with a round lock above the password field. The lock turns while the
  password is checked; when it is right, the rim turns green and the door opens onto the vault.
  Locking closes the door again. Skipped when the system asks for reduced motion.
- The sidebar no longer has a **Passkeys** filter. Logins with a passkey keep their **Passkey** tag.
- Right-clicking an empty item list offers **New Item** and, while searching, **Clear Search**.
- New item type **Crypto Wallet**: wallet app or device, wallet type, recovery phrase, passphrase,
  password, PIN, website, and the wallet's network, address, private key, and derivation path.
  The recovery phrase, passphrase, password, PIN, and private key are hidden. The editor points
  out recovery phrases with a missing word and mistyped addresses.
- The lock screen says when a vault was saved by a newer app version, instead of reporting a
  wrong password.
- Wi-Fi networks: **Show QR Code** displays a code that phones scan to join the network. It is
  made on this computer and hidden again after a minute. Enterprise networks have none, as
  they need an account.
- Wi-Fi networks: a list of security types, hidden networks, and the base station's name,
  password, address, AirPort ID, and attached storage password. Search finds network names.
- Suggested fields: one click adds an interest rate or issue number to a card, or Zalo,
  Telegram, WhatsApp, or a reminder question and answer to an identity. Their labels can be
  changed, so any of them can become a field of your own.
- SSH keys: RSA keys (2048 bits and up) and keys with a passphrase now work in the SSH agent,
  in OpenSSH, PKCS#1, and PKCS#8 formats. New keys can be Ed25519, RSA 3072, or RSA 4096.
  Pasting a private key fills in its public key and fingerprint, and the app says why a key
  cannot be loaded. In the CLI: `item add --ssh-key <FILE>` and `ssh keygen --type rsa`.
- CLI: `item add` and `item edit` have flags for every card, identity, server, Wi-Fi, bank account,
  and crypto wallet field, and `--field "LABEL=VALUE"` and `--secret-field "LABEL=VALUE"` for custom fields.
- Extension tests, TypeScript type checking, and a GitHub CI workflow.
- Custom fields can be **Yes/No** (a switch) or **Date** (a calendar picker, saved as
  `YYYY-MM-DD`), as well as text and hidden.
- The **Item** menu in the title bar now acts on the selected item: Edit, Add to/Remove from
  Favorites, Move to Vault, and Move to Trash.
- The language button in the title bar opens a menu of languages, each named in the
  current language.
- CLI: `item edit` changes an item's fields, and `item move <ID> <VAULT>` moves it to
  another vault (by ID or name). `item add` accepts `--notes` and `--vault`.
- 1Password import keeps dates, month/year values, e-mail addresses, street addresses,
  and card numbers from item sections. Before, they were dropped.
- The browser extension uses the desktop app's language (Vietnamese or English) and its
  light or dark theme. It keeps them while the app is closed.
- The extension warns when its version and the desktop app's version differ, and says which
  one to update. Hover over the name in the popup header to see both versions.

### Changed

- The website icon setting moved from **General** to **Security & Privacy**, as it contacts the
  websites in your vault. Your choice is kept.
- The extension uses the desktop app's teal colours instead of blue.
- While unlocked, the popup checks the vault status every 5 seconds instead of every
  1.5 seconds.

- The desktop app is rewritten in Rust with GPUI Kit instead of Qt 6. It keeps the same
  layout, themes, icons, and translations, and no longer needs Qt libraries to run. On Linux it
  needs a Vulkan or EGL graphics driver.
- Redesigned light and dark themes: softer dark mode, a teal accent, a flat item list, and fewer
  outlines. Both themes now share one style template.
- A cleaner layout:
  - The light theme uses two background tones instead of three, and its accent color is a
    little brighter.
  - Groups of fields are outlined instead of drawn as filled cards. Labels are no longer in
    capitals.
  - The sidebar no longer has a "Categories" heading; a divider separates the categories.
  - The selected item has a lighter highlight with no border. The sidebar's current entry
    uses a neutral highlight.
  - Empty Notes sections are hidden.
  - In Settings, a fade at the bottom of a page shows when there is more to scroll. Switching
    tabs starts the new page at the top.
  - The title bar shows the name of the open vault.
- Weak passwords are marked "Weak" in the item list and next to the password.
- A redesigned About dialog, opened from **Help → About**:
  - It lists the encryption the app uses: ChaCha20-Poly1305 with Argon2id, post-quantum sealed
    backups, passkeys and 2FA codes, and the SSH agent.
  - It shows the version and platform, with a button that copies them for bug reports.
  - The product name is no longer translated.
- On first launch the app now opens in Vietnamese. If you already chose a language, it is
  kept. You can switch with the language button in the title bar.
- Sites that require user verification now show a system prompt each time you use a passkey.
  Other sites show no prompt and are told you were not verified, so some may ask for an
  extra step.
- Importing and exporting now require an unlocked vault.
- A Rust crash in a background thread no longer closes the app. A crash during a direct call
  from the desktop UI still does.
- AppImage tools are downloaded and hash-checked during packaging instead of stored in the
  repository.


### Removed

- The unused C interface of the core library (the `svm_*` functions the old Qt app called), together with its status codes. The desktop app has called the Rust API directly since the GPUI migration.
- Items no longer carry the extra `categoryIndex` field the old app needed. Items saved by older versions still open normally.
- 177 unused icons from the browser extension (about 750 KB smaller), plus 42 unused desktop icons and 250 unused translation strings.
- Leftover build paths from the CMake era when looking for `svm-native-host`.

### Fixed

- The app no longer crashes when you switch to a vault with fewer items.
- The app no longer freezes while website icons download, for example after switching vaults.
- Websites without an icon are no longer asked again every time the app opens, only after 7 days
  (1 hour when the computer seems offline). Saved icons are refreshed after 30 days.
- The popup header no longer shows the vault status. The popup's own screen already shows it.
- The extension's layout no longer breaks with long text, such as Vietnamese labels or long
  titles and usernames:
  - The popup has a fixed size, and only its list scrolls. A scrollbar no longer cuts off
    the right edge.
  - Vault badges shrink instead of hiding the title.
  - The save-login dialog's buttons no longer spill outside the dialog.
  - The QR scanner bar stays on one line.
- The save-login notice and the QR result card now have a light theme.

- Autofill from the in-page menu still works after the browser has paused the extension's
  background worker.
- The extension reports its real version to the desktop app. Before, it always sent 2026.11.0.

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
- `svm-cli item get` printed passwords, 2FA secrets, card numbers and hidden fields even
  without `--reveal`. They are now masked unless `--reveal` is given.
- In `svm-cli item add`, `--password <P>` after the command was also read as the master
  password, so the vault failed to unlock. Before the command, `--password` is the master
  password. After `item add`/`item edit`, it is the item's password. `--master-password`
  can be used anywhere.
- `svm-cli export --recipient <KEY>` no longer treats the key as a positional argument.
- Clearing an item's password now also clears its old strength score.
- Menu labels line up in one column, including submenu rows such as **Item → Move to Vault**.
  Keyboard shortcuts also line up, in their own left-aligned column. **Edit Item** now shows its
  shortcut (Ctrl+E).
- Text in the dark theme looks cleaner. It is drawn with grayscale smoothing instead of subpixel
  smoothing, which left orange and blue fringes on light-on-dark text and made it look thin and
  blurry. The light theme is unchanged.
- The Help menu is only as wide as its entries. Before, it used the 240px minimum width of the
  longer menus.
- **View → Language** and **View → Theme** open submenus. Language lists the languages, and
  Theme offers Light and Dark, with a check mark on the one in use. Theme replaces the old
  "Switch to Dark/Light Theme" item.
- The View menu's sidebar entry works. Before, only Ctrl+B collapsed or expanded the sidebar.
  The entry is now named for what it will do: **Collapse Sidebar** or **Expand Sidebar**.
- The lock screen offers **Biometrics** only when biometric unlock is turned on. Before, it
  showed the button whenever the system supported biometrics, even after the user turned the
  feature off. The Settings switch now shows the real state as well.
- Double-clicking a title-bar button or menu (theme, language, settings, Vault/Item/View/Help)
  no longer maximizes or restores the window. Double-clicking the empty part of the title bar
  still does.
- The app logo in the title bar, onboarding, lock screen and About dialog no longer shows
  jagged edges or stray light pixels at its corners. It is now drawn at the exact size shown.
- Text fields show a thin colored border when focused instead of a thick ring.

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
