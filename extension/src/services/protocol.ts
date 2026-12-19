/**
 * @file extension/src/services/protocol.ts
 * @brief Giao thức cầu nối IPC giữa Browser Extension (Popup, Content Script, Background Service Worker) và Native Messaging Host / Desktop App.
 */

export type BridgeAction =
  | "ping"
  | "launch_desktop"
  | "get_vault_status"
  | "unlock_vault"
  | "unlock_vault_biometric"
  | "lock_vault"
  | "get_credentials"
  | "fill_credential"
  | "save_credential"
  | "get_totp"
  | "update_totp"
  | "decode_qr"
  | "start_qr_crop"
  | "qr_crop_selected"
  | "qr_crop_cancelled"
  | "generate_password"
  | "copy_to_clipboard"
  | "passkey_query"
  | "passkey_create"
  | "passkey_get"
  | "get_vaults"
  | "record_pending_login"
  | "get_pending_login"
  | "clear_pending_login"
  | "show_passkey_modal_top"
  | "dismiss_passkey_modal_top";

export interface BridgeRequest<TPayload = any> {
  requestId: string;
  action: BridgeAction;
  payload?: TPayload;
}

export interface BridgeErrorDetail {
  code: string;
  message: string;
}

export interface BridgeResponse<TPayload = any> {
  requestId: string;
  type: string;
  ok: boolean;
  payload?: TPayload;
  error?: BridgeErrorDetail;
}

export interface VaultStatusPayload {
  unlocked: boolean;
  configured: boolean;
  version: string;
  bridgeListening: boolean;
  desktopRunning?: boolean;
  biometricAvailable?: boolean;
}

export interface CredentialSummary {
  id: string;
  title: string;
  category?: string;
  username: string;
  password?: string;
  websiteUrl: string;
  /** The website that let the current page fill this item (set by the app on a domain match). */
  fillUrl?: string;
  hasTotp: boolean;
  totpCode?: string;
  totpRemaining?: number;
  vaultId?: string;
  vaultName?: string;
}

export interface CredentialsListPayload {
  credentials: CredentialSummary[];
}

export interface CredentialSecretPayload {
  id: string;
  title: string;
  category?: string;
  username: string;
  password: string;
  totpCode?: string;
  totpRemaining?: number;
}

export interface GeneratedPasswordPayload {
  password: string;
  score: number;
  percent: number;
  feedback: string;
}

export interface DecodeQrResponsePayload {
  text: string;
  isOtpAuth: boolean;
  isPasskeyQr?: boolean;
  otpauth?: {
    kind: string;
    issuer: string;
    account: string;
    digits: number;
    period: number;
  } | null;
}

export interface UpdateTotpResponsePayload {
  [key: string]: unknown;
  itemId: string;
  code: string;
  remaining: number;
  issuer: string;
  account: string;
}

export interface PendingTotpSetup {
  uri: string;
  issuer: string;
  account: string;
  origin: string;
  domain: string;
  createdAt: number;
}

/** One passkey matching a site; `id` and `itemId` name the login holding it. */
export interface PasskeySummaryItem {
  id: string;
  itemId?: string;
  title: string;
  category?: string;
  username: string;
  credentialId: string;
}

/** A login a new passkey can join (`passkey_query` with `forCreate`). */
export interface PasskeyTarget {
  id: string;
  title: string;
  username: string;
  vaultId?: string;
  hasPasskey?: boolean;
}

export interface PasskeyQueryResponsePayload {
  unlocked: boolean;
  passkeys: PasskeySummaryItem[];
  /** With `forCreate`: the logins of the site, and the one to preselect. */
  targets?: PasskeyTarget[];
  defaultTargetId?: string;
}

export const PENDING_TOTP_STORAGE_KEY = "svm_pending_totp_setup";
export const PENDING_TOTP_TTL_MS = 5 * 60 * 1000;

let requestSequence = 0;

/**
 * Tự động phát hiện tên trình duyệt đang chạy WebExtension từ navigator.
 */
export function detectCurrentBrowserName(): string {
  if (typeof navigator === "undefined" || !navigator.userAgent) {
    return "Google Chrome";
  }
  const ua = navigator.userAgent;
  if (ua.includes("Firefox/") || ua.includes("FxiOS/")) {
    return "Mozilla Firefox";
  }
  if (ua.includes("Edg/")) {
    return "Microsoft Edge";
  }
  if (ua.includes("Brave") || (navigator as any).brave) {
    return "Brave Browser";
  }
  if (ua.includes("OPR/") || ua.includes("Opera/")) {
    return "Opera";
  }
  if (ua.includes("Chrome/")) {
    return "Google Chrome";
  }
  return "Google Chrome";
}

/**
 * The extension's version, from its manifest (the one place it is set; the
 * build copies it from package.json). "0.0.0" outside an extension context,
 * e.g. in unit tests.
 */
export function extensionVersion(): string {
  try {
    return getChromeApi()?.runtime?.getManifest?.()?.version || "0.0.0";
  } catch {
    return "0.0.0";
  }
}

/**
 * Tạo một phong bì yêu cầu Bridge chuẩn kèm định danh `requestId` duy nhất.
 */
export function createBridgeRequest<TPayload = Record<string, unknown>>(
  action: BridgeAction,
  payload?: TPayload,
): BridgeRequest<TPayload> {
  requestSequence = (requestSequence + 1) % 1_000_000;
  const currentBrowser = detectCurrentBrowserName();
  const basePayload =
    typeof payload === "object" && payload !== null
      ? { browser: currentBrowser, version: extensionVersion(), ...payload }
      : ({ browser: currentBrowser, version: extensionVersion() } as unknown as TPayload);

  return {
    requestId: `req-${Date.now()}-${requestSequence}`,
    action,
    payload: basePayload,
  };
}

export function getChromeApi(): any {
  return (globalThis as Record<string, any>).chrome;
}

/**
 * Gửi yêu cầu từ Popup hoặc Content Script tới Background Service Worker.
 */
export async function sendExtensionBridgeMessage<TPayload = any>(
  action: BridgeAction,
  payload?: Record<string, unknown>,
): Promise<BridgeResponse<TPayload>> {
  const req = createBridgeRequest(action, payload);
  const chromeApi = getChromeApi();
  if (chromeApi?.runtime?.sendMessage) {
    return new Promise((resolve) => {
      chromeApi.runtime.sendMessage(req, (resp: BridgeResponse<TPayload>) => {
        if (chromeApi.runtime.lastError || !resp) {
          resolve({
            requestId: req.requestId,
            type: "error",
            ok: false,
            error: {
              code: "RUNTIME_ERROR",
              message: chromeApi.runtime.lastError?.message || "No response from background worker",
            },
          });
        } else {
          resolve(resp);
        }
      });
    });
  }
  return {
    requestId: req.requestId,
    type: "error",
    ok: false,
    error: { code: "UNAVAILABLE", message: "Extension runtime API is not available" },
  };
}
