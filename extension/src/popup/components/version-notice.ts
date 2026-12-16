/**
 * @file extension/src/popup/components/version-notice.ts
 * @brief Banner cảnh báo khi phiên bản tiện ích và ứng dụng desktop không khớp.
 */

import { t } from "../../services/i18n";
import { extensionVersion } from "../../services/protocol";
import { versionMismatch } from "../../services/version";

// Dismissing hides the notice for this pair of versions only: it comes back
// after either side is updated and they still differ.
const DISMISSED_KEY = "svm_version_notice_dismissed";

function pairKey(ext: string, app: string): string {
  return `${ext}|${app}`;
}

function isDismissed(key: string): boolean {
  try {
    return globalThis.localStorage?.getItem(DISMISSED_KEY) === key;
  } catch {
    return false;
  }
}

export function renderVersionNotice(appVersion: string, rerender: () => void): HTMLElement | null {
  const ext = extensionVersion();
  const mismatch = versionMismatch(ext, appVersion);
  if (!mismatch || isDismissed(pairKey(ext, appVersion))) return null;

  const banner = document.createElement("div");
  banner.className = "bannerCard bannerWarn";
  banner.setAttribute("role", "status");

  const title = document.createElement("div");
  title.className = "bannerTitle";
  title.textContent = t("Versions do not match");

  const desc = document.createElement("div");
  desc.className = "bannerDesc";
  desc.textContent =
    mismatch === "extension-older"
      ? t(
          "The extension ({ext}) is older than the desktop app ({app}). Update the extension so autofill and passkeys keep working.",
          { ext, app: appVersion },
        )
      : t(
          "The desktop app ({app}) is older than the extension ({ext}). Update the app so autofill and passkeys keep working.",
          { ext, app: appVersion },
        );

  const actions = document.createElement("div");
  actions.className = "bannerActions";
  const dismiss = document.createElement("button");
  dismiss.type = "button";
  dismiss.className = "secondaryBtn";
  dismiss.textContent = t("Dismiss");
  dismiss.addEventListener("click", () => {
    try {
      globalThis.localStorage?.setItem(DISMISSED_KEY, pairKey(ext, appVersion));
    } catch {
      // ignore: the notice simply shows again next time
    }
    rerender();
  });
  actions.appendChild(dismiss);

  banner.append(title, desc, actions);
  return banner;
}
