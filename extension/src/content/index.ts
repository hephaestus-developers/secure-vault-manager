/**
 * @file extension/src/content/index.ts
 * @brief Điểm nhập Content Script của Browser Extension: khởi tạo Autofill, Form Capture và Passkey Bridge.
 */

import { canFrameReceiveFill } from "../services/domain";
import { autofillCredentialsOnPage } from "./autofill";
import { attachFormSubmitCapture, checkPendingLoginAfterNavigation } from "./form-capture";
import { setupPasskeyBridge } from "./passkey_bridge";
import { setupInlineAutofillOverlay } from "./ui/autofill-overlay";
import { QrCropResultToastParams, showQrResultToast, startQrCropOverlay } from "./ui/crop-overlay";
import {
  dismissPasskeyConsent,
  PasskeyModalParams,
  promptPasskeyConsent,
} from "./ui/passkey-modal";
import { loadPrefs, onPrefsChanged } from "../services/prefs";
import { getChromeApi } from "../services/protocol";

// The in-page UI follows the desktop app's language and theme; both are read
// before any of it can appear (it only shows after user interaction).
void loadPrefs();
onPrefsChanged(() => {});

setupInlineAutofillOverlay();
attachFormSubmitCapture();
setupPasskeyBridge();

const runtimeChrome = getChromeApi();
if (runtimeChrome?.runtime?.onMessage) {
  runtimeChrome.runtime.onMessage.addListener(
    (
      message: {
        type?: string;
        username?: string;
        password?: string;
        totpCode?: string;
        websiteUrl?: string;
        itemTitle?: string;
        toast?: QrCropResultToastParams;
        params?: PasskeyModalParams;
      },
      _sender: unknown,
      sendResponse: (resp: Record<string, unknown>) => void,
    ) => {
      if (message?.type === "SVM_FILL_ACTIVE_TAB") {
        // Thông điệp này tới mọi khung của tab, kể cả quảng cáo từ tên miền khác.
        const allowed = canFrameReceiveFill(String(message.websiteUrl || ""), {
          origin: window.location.origin,
          hostname: window.location.hostname,
          isTop: window === window.top,
        });
        if (!allowed) return false;
        const filled = autofillCredentialsOnPage({
          username: message.username,
          password: message.password,
          totpCode: message.totpCode,
        });
        sendResponse({ filled });
      } else if (message?.type === "SVM_START_QR_CROP") {
        startQrCropOverlay(message.itemTitle);
        sendResponse({ started: true });
      } else if (message?.type === "SVM_QR_RESULT_TOAST" && message.toast) {
        showQrResultToast(message.toast);
        sendResponse({ shown: true });
      } else if (message?.type === "SVM_CHECK_PENDING_LOGIN") {
        void checkPendingLoginAfterNavigation();
        sendResponse({ checked: true });
      } else if (
        message?.type === "SVM_SHOW_PASSKEY_MODAL" &&
        message.params &&
        window === window.top
      ) {
        void promptPasskeyConsent(message.params).then((result) => {
          sendResponse({ result });
        });
        return true;
      } else if (message?.type === "SVM_DISMISS_PASSKEY_MODAL" && window === window.top) {
        dismissPasskeyConsent();
        sendResponse({ dismissed: true });
      }
      return false;
    },
  );
}
