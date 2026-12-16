/**
 * @file extension/src/popup/index.ts
 * @brief Điểm nhập điều khiển giao diện Popup của Browser Extension (MV3).
 */

import { sendExtensionBridgeMessage, VaultStatusPayload } from "../services/protocol";
import { createHeaderBar, updateHeaderGeneratorActive } from "./components/HeaderBar";
import { createLockView } from "./components/LockView";
import { showToast, updateToastDom } from "./components/toast";
import { fetchCredentialsForState, getActiveTabInfo, loadInitialData, popupStore } from "./state";
import {
  launchQrCropForTab,
  renderCredentialList,
  renderOverwriteBanner,
  renderPendingTotpBanner,
  renderSearchBar,
  updateCredentialListMount,
} from "./views/credential-view";
import { buildGeneratorCardElement, generateNewPassword } from "./views/generator-view";
import { currentPrefs, loadPrefs, onPrefsChanged } from "../services/prefs";
import { t } from "../services/i18n";
import { renderVersionNotice } from "./components/version-notice";

let lastTotpEpochStep = Math.floor(Date.now() / 1000 / 30);

export function renderPopup(): void {
  const root = document.getElementById("svm-popup-root");
  if (!root) return;

  const state = popupStore.getState();
  document.documentElement.setAttribute("data-theme", state.theme);
  document.documentElement.lang = currentPrefs().language;
  root.replaceChildren();

  const shell = document.createElement("div");
  shell.id = "svm-popup-shell";
  shell.className = "popupShell";

  shell.appendChild(
    createHeaderBar({
      unlocked: state.unlocked,
      showGenerator: state.showGenerator,
      appVersion: state.appVersion,
      onToggleGenerator: () => {
        const nextShow = !state.showGenerator;
        popupStore.setState({ showGenerator: nextShow });
        renderPopup();
        if (nextShow && !state.generatedPassword) {
          void generateNewPassword();
        }
      },
      onScanQr: () => void launchQrCropForTab(),
      onLockVault: async () => {
        await sendExtensionBridgeMessage("lock_vault");
        popupStore.setState({ unlocked: false, showGenerator: false, searchQuery: "" });
        showToast(t("Vault has been locked"));
        renderPopup();
      },
    }),
  );

  const content = document.createElement("main");
  content.className = "contentArea";

  // Shown on every screen: a version mismatch is a common cause of failures.
  const versionNotice = renderVersionNotice(state.appVersion, renderPopup);
  if (versionNotice) {
    content.appendChild(versionNotice);
  }

  // When Vault is not configured or is locked: Display LockView
  if (!state.configured || !state.unlocked) {
    content.appendChild(
      createLockView({
        desktopRunning: state.desktopRunning,
        configured: state.configured,
        biometricAvailable: state.biometricAvailable,
        onUnlockPassword: async (password: string) => {
          // The background adds the browser name and extension version.
          const resp = await sendExtensionBridgeMessage<{ unlocked?: boolean }>("unlock_vault", {
            password,
          });
          if (resp.ok && resp.payload?.unlocked) {
            popupStore.setState({ unlocked: true });
            showToast(t("Vault unlocked successfully"));
            await loadInitialData();
            renderPopup();
            return true;
          }
          return false;
        },
        onUnlockBiometric: async () => {
          const resp = await sendExtensionBridgeMessage<{ unlocked?: boolean }>(
            "unlock_vault_biometric",
            {},
          );
          if (resp.ok && resp.payload?.unlocked) {
            popupStore.setState({ unlocked: true });
            showToast(t("Unlocked with biometrics"));
            await loadInitialData();
            renderPopup();
            return true;
          }
          return false;
        },
        onRefresh: () => {
          void loadInitialData().then(() => renderPopup());
        },
      }),
    );
    shell.appendChild(content);
    root.appendChild(shell);
    updateToastDom();
    return;
  }

  // Khi Vault ĐÃ MỞ KHÓA
  const genMount = document.createElement("div");
  genMount.id = "svm-generator-mount";
  if (state.showGenerator) {
    genMount.appendChild(
      buildGeneratorCardElement(() => {
        popupStore.setState({ showGenerator: false });
        updateHeaderGeneratorActive(false);
        renderPopup();
      }),
    );
  }
  content.appendChild(genMount);

  content.appendChild(renderSearchBar(() => updateCredentialListMount(renderPopup)));

  const overwriteBanner = renderOverwriteBanner(renderPopup);
  if (overwriteBanner) {
    content.appendChild(overwriteBanner);
  }

  const pendingBanner = renderPendingTotpBanner(renderPopup);
  if (pendingBanner) {
    content.appendChild(pendingBanner);
  }

  const credMount = document.createElement("div");
  credMount.id = "svm-cred-list-mount";
  credMount.appendChild(renderCredentialList(renderPopup));
  content.appendChild(credMount);

  shell.appendChild(content);
  root.appendChild(shell);
  updateToastDom();
}

async function syncStatusSilently(): Promise<void> {
  try {
    const { origin, domain } = await getActiveTabInfo();
    const state = popupStore.getState();
    const tabChanged = origin !== state.activeOrigin || domain !== state.activeDomain;

    const statusResp = await sendExtensionBridgeMessage<VaultStatusPayload>("get_vault_status");
    if (statusResp.ok && statusResp.payload) {
      const newConfigured = Boolean(statusResp.payload.configured);
      const newUnlocked = newConfigured && Boolean(statusResp.payload.unlocked);
      const newDesktop = Boolean(statusResp.payload.desktopRunning ?? false);
      const newBio = newConfigured && Boolean(statusResp.payload.biometricAvailable);
      if (
        newConfigured !== state.configured ||
        newUnlocked !== state.unlocked ||
        newDesktop !== state.desktopRunning ||
        newBio !== state.biometricAvailable ||
        String(statusResp.payload.version || "") !== state.appVersion ||
        tabChanged
      ) {
        await loadInitialData();
        renderPopup();
      }
    } else if (state.desktopRunning || state.unlocked || state.configured) {
      popupStore.setState({
        desktopRunning: false,
        configured: false,
        unlocked: false,
      });
      renderPopup();
    }
  } catch {
    // Bỏ qua lỗi kết nối ngầm
  }
}

/** While locked the user is often unlocking in the app: notice it quickly. */
const STATUS_SYNC_LOCKED_MS = 1500;
/** Once unlocked, only a lock or a tab change matters. */
const STATUS_SYNC_UNLOCKED_MS = 5000;

/**
 * Re-checks the vault status on a self-scheduling timer instead of a fixed
 * interval: one native round-trip at a time (a slow reply never stacks up
 * requests) and less often once the vault is open.
 */
function scheduleStatusSync(): void {
  const delay = popupStore.getState().unlocked ? STATUS_SYNC_UNLOCKED_MS : STATUS_SYNC_LOCKED_MS;
  setTimeout(() => {
    void syncStatusSilently().finally(scheduleStatusSync);
  }, delay);
}

async function initPopup(): Promise<void> {
  // Language and theme come from the desktop app (see services/prefs.ts);
  // read them before the first frame so the popup never flashes the wrong one.
  const prefs = await loadPrefs();
  popupStore.setState({ theme: prefs.theme }, true);
  onPrefsChanged((next) => {
    popupStore.setState({ theme: next.theme }, true);
    renderPopup();
  });

  renderPopup();
  void loadInitialData().then(() => {
    renderPopup();
  });

  scheduleStatusSync();

  setInterval(() => {
    const currentStep = Math.floor(Date.now() / 1000 / 30);
    if (currentStep !== lastTotpEpochStep) {
      lastTotpEpochStep = currentStep;
      const currentState = popupStore.getState();
      if (currentState.unlocked && currentState.credentials.some((c) => c.hasTotp)) {
        void fetchCredentialsForState().then(() => updateCredentialListMount(renderPopup));
      }
    }
  }, 1000);
}

if (typeof document !== "undefined") {
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", () => void initPopup());
  } else {
    void initPopup();
  }
}
