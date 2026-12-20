/**
 * @file extension/src/services/domain.ts
 * @brief Định nghĩa kiểu dữ liệu miền (Domain Schemas) cho Browser Extension.
 */

export type Category =
  | "login"
  | "card"
  | "note"
  | "identity"
  | "ssh_key"
  | "api_credential"
  | "database"
  | "wifi"
  | "software_license"
  | "bank_account"
  | "crypto_wallet"
  | "environment"
  /** Only from apps before vault v4; passkeys are now part of logins. */
  | "passkey";

export type FieldKind = "text" | "concealed" | "url" | "totp" | "date" | "boolean";

/** How a saved website takes part in autofill. */
export type AutofillMode = "anywhere" | "host" | "host_port" | "never";

export interface Website {
  url: string;
  autofill: AutofillMode;
}

export interface CustomField {
  id: string;
  label: string;
  value: string;
  kind: FieldKind;
  /** `value` holds one entry per line, in order. */
  isList?: boolean;
  /** Group of the item the field is shown in; absent for the general one. */
  group?: string;
}

/** A passkey of a login, as the app sends it (no private key). */
export interface PasskeyCredential {
  credentialId: string;
  /** The site the passkey signs in to; it never signs for any other. */
  rpId: string;
  userHandle?: string;
  userName?: string;
  userDisplayName?: string;
  algorithm?: number;
  signCount?: number;
  backupEligible?: boolean;
  createdAt?: number;
  lastUsedAt?: number;
}

/** Extra fields of a card; the app leaves out the empty ones. */
export interface CardDetails {
  cardType?: string;
  validFrom?: string;
  issuingBank?: string;
  phoneLocal?: string;
  phoneTollFree?: string;
  phoneIntl?: string;
  pin?: string;
  creditLimit?: string;
  cashWithdrawalLimit?: string;
}

/** Extra fields of an identity; the app leaves out the empty ones. */
export interface IdentityDetails {
  firstName?: string;
  initial?: string;
  lastName?: string;
  gender?: string;
  birthDate?: string;
  occupation?: string;
  company?: string;
  department?: string;
  jobTitle?: string;
  street?: string;
  district?: string;
  city?: string;
  state?: string;
  postalCode?: string;
  country?: string;
  phoneDefault?: string;
  phoneHome?: string;
  phoneCell?: string;
  phoneBusiness?: string;
  internetUsername?: string;
  email?: string;
}

/** Extra fields of a server; the app leaves out the empty ones. */
export interface ServerDetails {
  consoleUrl?: string;
  consoleUsername?: string;
  consolePassword?: string;
  providerName?: string;
  providerWebsite?: string;
  supportUrl?: string;
  supportPhone?: string;
}

/** Extra fields of a Wi-Fi network; the app leaves out the empty ones. */
export interface WifiDetails {
  baseStationName?: string;
  baseStationPassword?: string;
  serverAddress?: string;
  airportId?: string;
  attachedStoragePassword?: string;
}

/** Fields of a bank account; the app leaves out the empty ones. */
export interface BankAccountDetails {
  bankName?: string;
  accountType?: string;
  accountNumber?: string;
  routingNumber?: string;
  swift?: string;
  iban?: string;
  pin?: string;
  branchName?: string;
  branchPhone?: string;
  branchAddress?: string;
}

/** Fields of a crypto wallet; the app leaves out the empty ones. */
export interface CryptoWalletDetails {
  walletApp?: string;
  walletType?: string;
  recoveryPhrase?: string;
  passphrase?: string;
  pin?: string;
  network?: string;
  address?: string;
  privateKey?: string;
  derivationPath?: string;
}

export interface VaultItem {
  id: string;
  vaultId: string;
  title: string;
  category: Category;
  username: string;
  password: string;
  websiteUrl: string;
  /** Autofill rule of `websiteUrl`; absent means `anywhere`. */
  websiteAutofill?: AutofillMode;
  additionalWebsites?: Website[];
  notes: string;
  favorite: boolean;
  trashed: boolean;
  hasTotp: boolean;
  totpSecret: string;
  /** Whether the login holds a passkey; set by the app on every item. */
  hasPasskey?: boolean;
  /** The login's passkeys. The app never sends their private keys. */
  passkeys?: PasskeyCredential[];
  cardNumber?: string;
  cardExpiry?: string;
  cardCvv?: string;
  cardDetails?: CardDetails;
  identityDetails?: IdentityDetails;
  serverDetails?: ServerDetails;
  wifiDetails?: WifiDetails;
  bankAccountDetails?: BankAccountDetails;
  cryptoWalletDetails?: CryptoWalletDetails;
  customFields: CustomField[];
  tags: string[];
  passwordStrengthScore: number;
  createdAt: number;
  updatedAt: number;
}

export interface ScannedOtpAuth {
  uri: string;
  issuer: string;
  account: string;
}

/**
 * Phân tích nhanh thông tin hiển thị từ chuỗi `otpauth://`.
 */
export function parseOtpAuthSummary(uri: string): ScannedOtpAuth | null {
  if (!uri.startsWith("otpauth://")) {
    return null;
  }
  try {
    const url = new URL(uri);
    const label = decodeURIComponent(url.pathname.replace(/^\/+/, ""));
    const parts = label.split(":");
    const issuer =
      url.searchParams.get("issuer") || (parts.length > 1 ? parts[0].trim() : "Account");
    const account = parts.length > 1 ? parts.slice(1).join(":").trim() : label;
    return { uri, issuer, account };
  } catch {
    return null;
  }
}

const MULTI_LABEL_PUBLIC_SUFFIXES = new Set([
  "co.uk",
  "org.uk",
  "ac.uk",
  "gov.uk",
  "com.vn",
  "net.vn",
  "org.vn",
  "edu.vn",
  "gov.vn",
  "com.au",
  "net.au",
  "org.au",
  "co.jp",
  "ne.jp",
  "or.jp",
  "com.br",
  "com.cn",
  "com.sg",
  "com.tw",
  "com.hk",
  "co.kr",
  "co.in",
  "co.nz",
  "co.za",
  "github.io",
  "gitlab.io",
  "pages.dev",
  "vercel.app",
  "netlify.app",
  "web.app",
  "firebaseapp.com",
]);

/**
 * Trích xuất hostname đã chuẩn hóa (chữ thường, bỏ cổng/đường dẫn và dấu chấm cuối) từ URL hoặc host.
 */
export function extractNormalizedHostname(urlOrHost: string): string {
  const raw = urlOrHost.trim().toLowerCase();
  if (!raw) return "";
  try {
    const withScheme = raw.includes("://") ? raw : `https://${raw}`;
    return new URL(withScheme).hostname.toLowerCase().replace(/\.+$/, "");
  } catch {
    const noScheme = raw.split("://").pop() || raw;
    const hostPort = noScheme.split(/[/?#]/)[0] || "";
    return (hostPort.split(":")[0] || "").replace(/\.+$/, "");
  }
}

/**
 * Kiểm tra xem URL/host lưu trong Vault có khớp an toàn với hostname hiện tại hay không.
 */
export function isDomainMatch(savedUrlOrHost: string, currentHost: string): boolean {
  const sh = extractNormalizedHostname(savedUrlOrHost).replace(/^www\./, "");
  const th = extractNormalizedHostname(currentHost).replace(/^www\./, "");
  if (!sh || !th) return false;
  if (sh === th) return true;
  if (sh.includes(".") && !sh.startsWith(".") && th.endsWith(`.${sh}`)) {
    return true;
  }
  if (th.includes(".") && !th.startsWith(".") && sh.endsWith(`.${th}`)) {
    return true;
  }
  return false;
}

function isLoopbackHost(host: string): boolean {
  return (
    host === "localhost" ||
    host.endsWith(".localhost") ||
    host === "[::1]" ||
    /^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host)
  );
}

/**
 * Trang web dùng để kiểm tra khi điền một mục: trang đã khớp với trang hiện tại
 * (`fillUrl`, do ứng dụng Desktop tính theo quy tắc tự điền), hoặc trang chính.
 */
export function fillUrlOf(item: { fillUrl?: string; websiteUrl?: string }): string {
  return (item.fillUrl || item.websiteUrl || "").trim();
}

/**
 * Điền mục này vào trang `pageOrigin` có làm lộ mật khẩu HTTPS qua kết nối HTTP hay không.
 * Phải khớp với `is_insecure_fill` trong `svm-webauthn`.
 */
export function isInsecureFill(savedUrl: string, pageOrigin: string): boolean {
  const page = pageOrigin.trim().toLowerCase();
  if (!page.startsWith("http://")) return false;
  if (isLoopbackHost(extractNormalizedHostname(page))) return false;
  const saved = savedUrl.trim().toLowerCase();
  if (saved.startsWith("http://")) return false;
  if (saved.includes("://")) return true;
  const host = extractNormalizedHostname(saved);
  const isIp = /^\d{1,3}(\.\d{1,3}){3}$/.test(host) || host.startsWith("[");
  return !(isIp || isLoopbackHost(host));
}

/**
 * Khung (frame) hiện tại có được phép nhận dữ liệu điền từ popup hay không.
 * Khung con chỉ được nhận khi tên miền của chính nó khớp với mục đã lưu.
 */
export function canFrameReceiveFill(
  savedUrl: string,
  frame: { origin: string; hostname: string; isTop: boolean },
): boolean {
  if (isInsecureFill(savedUrl, frame.origin)) return false;
  return frame.isTop || isDomainMatch(savedUrl, frame.hostname);
}

/**
 * Xác thực Relying Party ID WebAuthn hợp lệ cho hostname hiện tại (hỗ trợ localhost và chặn Public Suffix).
 */
export function isValidWebAuthnRpId(currentHostname: string, requestedRpId: string): boolean {
  const host = extractNormalizedHostname(currentHostname);
  const rp = extractNormalizedHostname(requestedRpId);
  if (!host || !rp) return false;
  if (rp === "localhost") {
    return host === "localhost";
  }
  if (!rp.includes(".") || rp.startsWith(".")) {
    return false;
  }
  if (host !== rp && MULTI_LABEL_PUBLIC_SUFFIXES.has(rp)) {
    return false;
  }
  return host === rp || host.endsWith(`.${rp}`);
}

/**
 * Splits a site's passkeys by the logins listed for it. A passkey belongs to a
 * login: that login's row is marked (`withPasskey`), and only a passkey whose
 * login is not listed (e.g. one with no password) needs a row of its own.
 */
export function splitPasskeysByLogin<P extends { id: string; itemId?: string }>(
  loginIds: string[],
  passkeys: P[],
): { withPasskey: Set<string>; unlisted: P[] } {
  const listed = new Set(loginIds);
  return {
    withPasskey: new Set(passkeys.map((pk) => pk.itemId || pk.id)),
    unlisted: passkeys.filter((pk) => !listed.has(pk.itemId || pk.id)),
  };
}
