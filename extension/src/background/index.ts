/**
 * @file extension/src/background/index.ts
 * @brief Điểm nhập Background Service Worker (Manifest V3) điều phối Autofill, TOTP và Passkey.
 */

import { fillUrlOf, isDomainMatch, isInsecureFill, isValidWebAuthnRpId } from "../services/domain";
import {
  BridgeRequest,
  createBridgeRequest,
  detectCurrentBrowserName,
  extensionVersion,
  getChromeApi,
} from "../services/protocol";
import { loadPrefs } from "../services/prefs";
import { PasskeyRouter } from "./passkey_router";
import { clearCropSession, handleQrCropSelected, handleStartQrCrop } from "./qr_crop_handler";
import { BridgeTransport } from "./transport";

// Known preferences first, so the first status reply only writes on a change.
void loadPrefs();
const transport = new BridgeTransport();
const passkeyRouter = new PasskeyRouter(transport);

const chromeApi = getChromeApi();

// Quản lý dữ liệu đăng nhập đang chờ lưu: lưu thuần trong bộ nhớ RAM của Background Worker theo tabId
interface PendingLoginEntry {
  domain: string;
  origin: string;
  username: string;
  password: string;
  timestamp: number;
  submittedUrl: string;
  tabId?: number;
}
const pendingLogins = new Map<number, PendingLoginEntry>();
const PENDING_LOGINS_STORAGE_KEY = "svm_pending_logins";
const PENDING_LOGIN_TTL_MS = 60_000;

async function persistPendingLoginMap(): Promise<void> {
  if (!chromeApi?.storage?.session) return;
  try {
    const now = Date.now();
    const obj: Record<string, PendingLoginEntry> = {};
    for (const [tabId, entry] of pendingLogins.entries()) {
      if (now - entry.timestamp < PENDING_LOGIN_TTL_MS) {
        obj[String(tabId)] = entry;
      } else {
        pendingLogins.delete(tabId);
      }
    }
    await chromeApi.storage.session.set({ [PENDING_LOGINS_STORAGE_KEY]: obj });
  } catch {
    // Bỏ qua nếu browser không hỗ trợ storage.session
  }
}

async function getPendingLoginForTab(tabId: number): Promise<PendingLoginEntry | null> {
  const now = Date.now();
  const mem = pendingLogins.get(tabId);
  if (mem) {
    if (now - mem.timestamp < PENDING_LOGIN_TTL_MS) {
      return mem;
    }
    pendingLogins.delete(tabId);
    void persistPendingLoginMap();
    return null;
  }
  if (!chromeApi?.storage?.session) return null;
  try {
    const res = await chromeApi.storage.session.get(PENDING_LOGINS_STORAGE_KEY);
    const mapObj = res?.[PENDING_LOGINS_STORAGE_KEY] as
      Record<string, PendingLoginEntry> | undefined;
    const entry = mapObj?.[String(tabId)];
    if (entry && now - entry.timestamp < PENDING_LOGIN_TTL_MS) {
      pendingLogins.set(tabId, entry);
      return entry;
    }
  } catch {
    // ignore
  }
  return null;
}

async function clearPendingLoginForTab(tabId: number): Promise<void> {
  pendingLogins.delete(tabId);
  await persistPendingLoginMap();
}

// Danh sách các itemId đã được truy vấn và cấp phép cho từng tab cụ thể
// Ngăn chặn việc một trang web gọi fill_credential với itemId của trang web khác
const authorizedTabItems = new Map<number, Set<string>>();
const AUTHORIZED_ITEMS_KEY_PREFIX = "svm_authorized_items_";

// The browser may stop this service worker between showing a page its logins
// and the user picking one; each tab's set is mirrored to `storage.session`
// (memory only, never written to disk, not readable by content scripts) under
// its own key, so a legitimate fill is not refused after a restart and saving
// one tab never touches another's.
const authorizedItemsKey = (tabId: number) => `${AUTHORIZED_ITEMS_KEY_PREFIX}${tabId}`;

async function saveAuthorizedItems(tabId: number, ids: Set<string>): Promise<void> {
  try {
    await chromeApi?.storage?.session?.set({ [authorizedItemsKey(tabId)]: [...ids] });
  } catch {
    // storage.session is unavailable: keep the in-memory map only.
  }
}

async function authorizedItemsForTab(tabId: number): Promise<Set<string> | undefined> {
  const mem = authorizedTabItems.get(tabId);
  if (mem || !chromeApi?.storage?.session) return mem;
  try {
    const key = authorizedItemsKey(tabId);
    const ids = (await chromeApi.storage.session.get(key))?.[key];
    if (Array.isArray(ids)) {
      const set = new Set<string>(ids.map(String));
      authorizedTabItems.set(tabId, set);
      return set;
    }
  } catch {
    // ignore
  }
  return undefined;
}

function forgetAuthorizedItems(tabId: number): void {
  authorizedTabItems.delete(tabId);
  void chromeApi?.storage?.session?.remove?.(authorizedItemsKey(tabId))?.catch?.(() => {});
}

// Theo dõi điều hướng Tab để nhắc lưu mật khẩu khi tải trang mới và xóa cấp phép cũ
if (chromeApi?.tabs?.onUpdated) {
  chromeApi.tabs.onUpdated.addListener(
    (tabId: number, changeInfo: { status?: string; url?: string }) => {
      if (changeInfo.url) {
        // Tab điều hướng sang URL mới -> xóa danh sách item cũ đã cấp phép
        forgetAuthorizedItems(tabId);
      }
      if (changeInfo.status === "complete") {
        void getPendingLoginForTab(tabId).then((entry) => {
          if (entry && Date.now() - entry.timestamp < PENDING_LOGIN_TTL_MS) {
            chromeApi.tabs.sendMessage(tabId, { type: "SVM_CHECK_PENDING_LOGIN" }, () => {
              if (chromeApi.runtime.lastError) {
                // Tab chưa sẵn sàng nhận message
              }
            });
          }
        });
      }
    },
  );
}

// Xóa pending login và cấp phép khi đóng tab
if (chromeApi?.tabs?.onRemoved) {
  chromeApi.tabs.onRemoved.addListener((tabId: number) => {
    void clearPendingLoginForTab(tabId);
    forgetAuthorizedItems(tabId);
  });
}

if (chromeApi?.runtime?.onMessage) {
  chromeApi.runtime.onMessage.addListener(
    (message: BridgeRequest<any>, _sender: unknown, sendResponse: (response: unknown) => void) => {
      if (!message || typeof message.action !== "string") {
        return false;
      }

      void (async () => {
        const senderTab = (_sender as { tab?: { id?: number; url?: string }; url?: string })?.tab;
        const senderTabId = senderTab?.id;
        // Ưu tiên sender.url (URL thực tế của frame gửi yêu cầu, ví dụ iframe accounts.meta.com) trước sender.tab.url
        const senderTabUrl = (_sender as { url?: string })?.url || senderTab?.url || "";
        const isContentScript = Boolean(senderTabId);

        let senderHostname = "";
        let senderOrigin = "";
        if (senderTabUrl) {
          try {
            const parsed = new URL(senderTabUrl);
            senderHostname = parsed.hostname.toLowerCase();
            senderOrigin = parsed.origin;
          } catch {
            // URL không hợp lệ
          }
        }

        if (message.action === "record_pending_login") {
          const entry: PendingLoginEntry = {
            domain:
              isContentScript && senderHostname
                ? senderHostname
                : String(message.payload?.domain || ""),
            origin:
              isContentScript && senderOrigin
                ? senderOrigin
                : String(message.payload?.origin || ""),
            username: String(message.payload?.username || ""),
            password: String(message.payload?.password || ""),
            timestamp: Number(message.payload?.timestamp || Date.now()),
            submittedUrl:
              isContentScript && senderTabUrl
                ? senderTabUrl
                : String(message.payload?.submittedUrl || ""),
            tabId: senderTabId,
          };
          if (senderTabId) {
            pendingLogins.set(senderTabId, entry);
            await persistPendingLoginMap();
          }
          sendResponse({ ok: true, type: "pending_login_recorded" });
          return;
        }

        if (message.action === "get_pending_login") {
          const entry = senderTabId ? await getPendingLoginForTab(senderTabId) : null;
          if (entry && Date.now() - entry.timestamp < PENDING_LOGIN_TTL_MS) {
            sendResponse({ ok: true, type: "pending_login_data", payload: entry });
          } else {
            sendResponse({ ok: false, type: "pending_login_data", payload: null });
          }
          return;
        }

        if (message.action === "clear_pending_login") {
          if (senderTabId) {
            await clearPendingLoginForTab(senderTabId);
          }
          sendResponse({ ok: true, type: "pending_login_cleared" });
          return;
        }

        if (message.action === "show_passkey_modal_top") {
          if (senderTabId && chromeApi?.tabs?.sendMessage) {
            try {
              const topResp = await chromeApi.tabs.sendMessage(
                senderTabId,
                {
                  type: "SVM_SHOW_PASSKEY_MODAL",
                  params: message.payload,
                },
                { frameId: 0 },
              );
              if (topResp?.result) {
                sendResponse({
                  requestId: message.requestId,
                  type: "passkey_modal_result",
                  ok: true,
                  payload: topResp.result,
                });
                return;
              }
            } catch {
              // Fallback về sub-frame nếu top frame không phản hồi
            }
          }
          sendResponse({
            requestId: message.requestId,
            type: "passkey_modal_result",
            ok: false,
          });
          return;
        }

        if (message.action === "dismiss_passkey_modal_top") {
          if (senderTabId && chromeApi?.tabs?.sendMessage) {
            try {
              await chromeApi.tabs.sendMessage(
                senderTabId,
                { type: "SVM_DISMISS_PASSKEY_MODAL" },
                { frameId: 0 },
              );
            } catch {
              // ignore
            }
          }
          sendResponse({ ok: true, type: "passkey_modal_dismissed" });
          return;
        }
        if (message.action === "unlock_vault") {
          const password = String(message.payload?.password || "");
          const req = createBridgeRequest("unlock_vault", {
            password,
            browser: detectCurrentBrowserName(),
            version: extensionVersion(),
          });
          const resp = await transport.dispatch<any>(req);
          const unlocked = Boolean(resp.ok && resp.payload?.unlocked);
          sendResponse({
            requestId: message.requestId,
            type: "vault_unlocked",
            ok: unlocked,
            payload: { unlocked },
            error: unlocked
              ? undefined
              : resp.error || {
                  code: "DESKTOP_NOT_RUNNING",
                  message: "Desktop app is not running or incorrect password.",
                },
          });
          return;
        }

        if (message.action === "unlock_vault_biometric") {
          const req = createBridgeRequest("unlock_vault_biometric", {
            browser: detectCurrentBrowserName(),
            version: extensionVersion(),
          });
          const resp = await transport.dispatch<any>(req);
          const unlocked = Boolean(resp.ok && resp.payload?.unlocked);
          sendResponse({
            requestId: message.requestId,
            type: "vault_unlocked",
            ok: unlocked,
            payload: { unlocked },
            error: unlocked
              ? undefined
              : resp.error || {
                  code: "BIOMETRIC_FAILED",
                  message: "Biometric authentication failed or Desktop app is not running.",
                },
          });
          return;
        }

        if (message.action === "lock_vault") {
          const req = createBridgeRequest("lock_vault");
          const resp = await transport.dispatch<any>(req);
          const ok = Boolean(resp.ok);
          sendResponse({
            requestId: message.requestId,
            type: "vault_locked",
            ok,
            payload: { unlocked: !ok },
          });
          return;
        }

        if (message.action === "get_credentials") {
          let queryDomain = String(message.payload?.domain || "");
          if (isContentScript) {
            queryDomain = senderHostname;
          }
          const req = createBridgeRequest("get_credentials", {
            ...message.payload,
            domain: queryDomain,
            callerOrigin: isContentScript ? senderOrigin : "",
            fromPopup: !isContentScript,
          });
          const resp = await transport.dispatch<{
            credentials?: Array<{ id: string; websiteUrl?: string; fillUrl?: string }>;
          }>(req);
          // Lọc cả ở đây để vẫn an toàn khi Desktop App là bản cũ
          if (isContentScript && Array.isArray(resp.payload?.credentials)) {
            resp.payload.credentials = resp.payload.credentials.filter(
              (it) => !isInsecureFill(fillUrlOf(it), senderOrigin),
            );
          }
          if (resp.ok && Array.isArray(resp.payload?.credentials) && senderTabId) {
            let itemSet = await authorizedItemsForTab(senderTabId);
            if (!itemSet) {
              itemSet = new Set<string>();
              authorizedTabItems.set(senderTabId, itemSet);
            }
            for (const it of resp.payload.credentials) {
              if (it?.id) itemSet.add(it.id);
            }
            await saveAuthorizedItems(senderTabId, itemSet);
          }
          sendResponse(resp);
          return;
        }

        if (message.action === "fill_credential" || message.action === "get_totp") {
          const reqItemId = String(message.payload?.itemId || message.payload?.id || "");
          if (message.action === "fill_credential" && isContentScript && senderTabId) {
            const allowed = await authorizedItemsForTab(senderTabId);
            if (!allowed || !allowed.has(reqItemId)) {
              sendResponse({
                ok: false,
                type: "credential_secret",
                error: {
                  code: "UNAUTHORIZED_ITEM_ACCESS",
                  message:
                    "Password access denied because item is not authorized for current website.",
                },
              });
              return;
            }
          }
          message.payload = {
            ...message.payload,
            callerDomain: isContentScript ? senderHostname : "",
            callerOrigin: isContentScript ? senderOrigin : "",
            fromPopup: !isContentScript,
          };
          const resp = await transport.dispatch(message);
          sendResponse(resp);
          return;
        }

        if (message.action === "save_credential" || message.action === "update_totp") {
          if (isContentScript && senderHostname) {
            const targetUrl = String(
              message.payload?.websiteUrl || message.payload?.url || message.payload?.domain || "",
            ).trim();
            if (targetUrl && !isDomainMatch(targetUrl, senderHostname)) {
              sendResponse({
                ok: false,
                error: {
                  code: "SECURITY_ERROR",
                  message: `Target domain "${targetUrl}" does not match sender host "${senderHostname}"`,
                },
              });
              return;
            }
            if (!message.payload?.websiteUrl && senderTabUrl) {
              message.payload = { ...message.payload, websiteUrl: senderTabUrl };
            }
          }
          const resp = await transport.dispatch(message);
          sendResponse(resp);
          return;
        }

        if (message.action === "copy_to_clipboard") {
          // Popup only: a page's content script must never be able to put
          // vault secrets on the clipboard. The desktop app re-checks this.
          if (isContentScript) {
            sendResponse({
              ok: false,
              type: "error",
              error: { code: "FORBIDDEN", message: "Only the popup can copy to the clipboard" },
            });
            return;
          }
          message.payload = { ...message.payload, fromPopup: true };
          const resp = await transport.dispatch(message);
          sendResponse(resp);
          return;
        }

        if (message.action === "passkey_query") {
          if (isContentScript && senderHostname) {
            message.payload = { ...message.payload, rpId: senderHostname };
          }
          const resp = await passkeyRouter.handleQuery(message.payload);
          sendResponse(resp);
          return;
        }

        if (message.action === "passkey_create") {
          if (isContentScript && senderHostname) {
            const requestedRpId = String(message.payload?.rpId || senderHostname)
              .trim()
              .toLowerCase();
            if (!isValidWebAuthnRpId(senderHostname, requestedRpId)) {
              sendResponse({
                ok: false,
                error: {
                  code: "SECURITY_ERROR",
                  message: `Relying party ID "${requestedRpId}" is not permitted for host "${senderHostname}"`,
                },
              });
              return;
            }
            message.payload.origin = senderOrigin || `https://${requestedRpId}`;
          }
          const resp = await passkeyRouter.handleCreate(message.payload);
          sendResponse(resp);
          return;
        }

        if (message.action === "passkey_get") {
          if (isContentScript && senderHostname) {
            const requestedRpId = String(message.payload?.rpId || senderHostname)
              .trim()
              .toLowerCase();
            if (!isValidWebAuthnRpId(senderHostname, requestedRpId)) {
              sendResponse({
                ok: false,
                error: {
                  code: "SECURITY_ERROR",
                  message: `Relying party ID "${requestedRpId}" is not permitted for host "${senderHostname}"`,
                },
              });
              return;
            }
            message.payload.origin = senderOrigin || `https://${requestedRpId}`;
          }
          const resp = await passkeyRouter.handleGet(message.payload);
          sendResponse(resp);
          return;
        }

        if (message.action === "start_qr_crop") {
          const resp = await handleStartQrCrop(message);
          sendResponse(resp);
          return;
        }

        if (message.action === "qr_crop_selected") {
          const senderTab = (
            _sender as {
              tab?: { id?: number; windowId?: number; url?: string };
            }
          )?.tab;
          const resp = await handleQrCropSelected(senderTab, message, transport);
          sendResponse(resp);
          return;
        }

        if (message.action === "qr_crop_cancelled") {
          const senderTab = (_sender as { tab?: { id?: number } })?.tab;
          await clearCropSession(senderTab?.id);
          sendResponse({
            ok: true,
            type: "qr_crop_cancelled",
            payload: { cancelled: true },
          });
          return;
        }

        const resp = await transport.dispatch(message);
        sendResponse(resp);
      })();

      return true;
    },
  );
}
