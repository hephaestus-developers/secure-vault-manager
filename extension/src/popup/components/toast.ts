/**
 * @file extension/src/popup/components/toast.ts
 * @brief Thông báo nhanh (Toast notification banner) và tiện ích sao chép vào Clipboard trong Popup.
 */

import { sendExtensionBridgeMessage } from "../../services/protocol";
import { t } from "../../services/i18n";

let activeToastMessage = "";
let toastClearTimer: ReturnType<typeof setTimeout> | null = null;

export function updateToastDom(): void {
  const shell = document.getElementById("svm-popup-shell");
  if (!shell) return;

  let toast = document.getElementById("svm-popup-toast");
  if (!activeToastMessage) {
    toast?.remove();
    return;
  }

  if (!toast) {
    toast = document.createElement("div");
    toast.id = "svm-popup-toast";
    toast.className = "toastBanner";
    shell.appendChild(toast);
  }
  toast.textContent = activeToastMessage;
}

export function showToast(msg: string): void {
  activeToastMessage = msg;
  updateToastDom();

  if (toastClearTimer) {
    clearTimeout(toastClearTimer);
  }
  toastClearTimer = setTimeout(() => {
    if (activeToastMessage === msg) {
      activeToastMessage = "";
      updateToastDom();
    }
  }, 2200);
}

/**
 * What to put on the clipboard through the desktop app: an item's secret
 * (looked up by the app, so it never passes through the extension) or a value
 * the popup already has, such as a generated password.
 */
export type SecretCopy =
  { itemId: string; field: "password" | "totp" } | { text: string; sensitive?: boolean };

/**
 * Copies a secret via the desktop app instead of `navigator.clipboard`.
 *
 * The popup closes as soon as the user copies, so it can never clear the
 * clipboard again; the app copies the value itself and wipes it after the
 * user's t("Clear clipboard") delay, like secrets copied in the app.
 */
export async function copySecret(request: SecretCopy, label: string): Promise<void> {
  const resp = await sendExtensionBridgeMessage<{ copied?: boolean }>("copy_to_clipboard", {
    ...request,
  });
  showToast(
    resp.ok && resp.payload?.copied
      ? t("Copied {label}", { label: label.toLowerCase() })
      : t("Failed to copy {label}", { label: label.toLowerCase() }),
  );
}

/** Copies a non-secret value (a username) straight from the popup. */
export async function copyText(text: string, label: string): Promise<void> {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    showToast(t("Copied {label}", { label: label.toLowerCase() }));
  } catch {
    showToast(t("Failed to copy {label}", { label: label.toLowerCase() }));
  }
}
