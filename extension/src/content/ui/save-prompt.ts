/**
 * @file extension/src/content/ui/save-prompt.ts
 * @brief Thanh thông báo gợi ý lưu thông tin đăng nhập với luồng mở khóa tại chỗ (Inline Unlock-to-Save).
 */

import { sendExtensionBridgeMessage, VaultStatusPayload } from "../../services/protocol";
import {
  createCheckIcon,
  createCloseIcon,
  createDesktopIcon,
  createEyeIcon,
  createEyeOffIcon,
  createFingerprintIcon,
  createLockIcon,
  createShieldIcon,
} from "./icons";
import { createShadowContainer } from "./shadow-container";
import { t } from "../../services/i18n";

const IGNORED_DOMAINS_KEY = "svm_ignored_domains";

export async function isDomainIgnored(domain: string): Promise<boolean> {
  const host = domain.trim().toLowerCase();
  if (!host) return false;
  try {
    const chromeApi = (globalThis as Record<string, any>).chrome;
    if (chromeApi?.storage?.local) {
      const res = await chromeApi.storage.local.get(IGNORED_DOMAINS_KEY);
      const list = Array.isArray(res?.[IGNORED_DOMAINS_KEY]) ? res[IGNORED_DOMAINS_KEY] : [];
      return list.includes(host);
    }
  } catch {
    // ignore
  }
  return false;
}

export async function ignoreDomain(domain: string): Promise<void> {
  const host = domain.trim().toLowerCase();
  if (!host) return;
  try {
    const chromeApi = (globalThis as Record<string, any>).chrome;
    if (chromeApi?.storage?.local) {
      const res = await chromeApi.storage.local.get(IGNORED_DOMAINS_KEY);
      const list: string[] = Array.isArray(res?.[IGNORED_DOMAINS_KEY])
        ? res[IGNORED_DOMAINS_KEY]
        : [];
      if (!list.includes(host)) {
        list.push(host);
        await chromeApi.storage.local.set({ [IGNORED_DOMAINS_KEY]: list });
      }
    }
  } catch {
    // ignore
  }
}

export interface CompactSaveToastOptions {
  domain: string;
  username: string;
  desktopRunning: boolean;
  biometricAvailable: boolean;
  onResolvedUnlocked: () => Promise<void>;
  onManualUnlockRequested: () => void;
}

export interface SavePromptOptions {
  itemId?: string;
  title: string;
  username: string;
  password: string;
  websiteUrl: string;
  isUpdate?: boolean;
  vaultId?: string;
}

const SAVE_PROMPT_HOST_ID = "svm-save-prompt-host";

const SAVE_PROMPT_CSS = `
  .svm-prompt {
    position: fixed;
    top: 16px;
    right: 16px;
    z-index: 2147483647;
    width: 360px;
    background: #171e26;
    color: #e4eaf0;
    border: 1px solid #29333e;
    border-radius: 14px;
    padding: 16px 18px;
    box-shadow: 0 16px 40px rgba(0, 0, 0, 0.55), 0 0 0 1px rgba(255, 255, 255, 0.05);
    animation: svmSlideIn 0.22s cubic-bezier(0.16, 1, 0.3, 1);
  }
  .svm-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    font-weight: 700;
    font-size: 14px;
    margin-bottom: 12px;
    color: #5ec4cc;
  }
  .svm-header-brand {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .svm-form-rows {
    display: flex;
    flex-direction: column;
    gap: 10px;
    margin-bottom: 12px;
  }
  .svm-row {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .svm-label {
    font-size: 11.5px;
    font-weight: 600;
    color: #97a5b3;
  }
  .svm-input-wrapper {
    position: relative;
    display: flex;
    align-items: center;
  }
  .svm-pwd-input {
    padding-right: 36px;
  }
  .svm-toggle-eye {
    position: absolute;
    right: 8px;
    background: transparent;
    border: none;
    color: #8593a1;
    cursor: pointer;
    padding: 4px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .svm-toggle-eye:hover {
    color: #e4eaf0;
  }
  .svm-sub {
    color: #8593a1;
    font-size: 11px;
    margin-top: 2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .svm-unlock-box {
    background: rgba(27, 35, 44, 0.9);
    border: 1px solid #374553;
    border-radius: 9px;
    padding: 10px 12px;
    margin-top: 4px;
    margin-bottom: 12px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .svm-unlock-header {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    font-weight: 600;
    color: #f0b35a;
  }
  .svm-unlock-desc {
    font-size: 11.5px;
    color: #97a5b3;
    line-height: 1.4;
  }
  .svm-toggle-pwd-link {
    background: transparent;
    border: none;
    color: #5ec4cc;
    font-size: 11.5px;
    cursor: pointer;
    padding: 0;
    text-align: left;
    text-decoration: underline;
  }
  .svm-toggle-pwd-link:hover {
    color: #82d6dc;
  }
  .svm-error-text {
    color: #ff8a8f;
    font-size: 11.5px;
    margin-top: 2px;
    display: none;
  }
  .svm-actions {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-top: 4px;
  }
  /* Side by side when both labels fit, otherwise one full-width row each. */
  .svm-actions-main {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }
  .svm-actions-main > .svm-btn {
    flex: 1 1 auto;
    min-height: 34px;
    max-width: 100%;
  }
  .svm-actions-sub {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .svm-actions-sub .svm-dismiss {
    flex-shrink: 0;
    padding: 5px 10px;
    background: transparent;
    border-color: transparent;
    color: #97a5b3;
  }
  .svm-actions-sub .svm-dismiss:hover {
    background: rgba(255, 255, 255, 0.06);
    color: #e4eaf0;
  }
  .svm-dismiss {
    background: #29333e;
    color: #e4eaf0;
    border: 1px solid #374553;
  }
  .svm-dismiss:hover {
    background: #374553;
  }
  .svm-save {
    background: #5ec4cc;
    color: #06181a;
    transition: opacity 0.15s ease, background 0.15s ease, filter 0.15s ease;
  }
  .svm-save:hover:not(:disabled) {
    background: #82d6dc;
  }
  .svm-save:disabled {
    opacity: 0.45;
    filter: grayscale(0.5);
    cursor: not-allowed;
  }
  .svm-badge-offline {
    background: rgba(151, 165, 179, 0.15);
    color: #97a5b3;
    border: 1px solid rgba(151, 165, 179, 0.30);
  }
  .svm-never-btn {
    background: transparent;
    border: none;
    color: #97a5b3;
    font-size: 11px;
    font-weight: 500;
    cursor: pointer;
    padding: 4px 2px;
    min-width: 0;
    text-align: left;
    line-height: 1.3;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .svm-never-btn:hover {
    color: #e4eaf0;
  }
  .svm-toast {
    position: fixed;
    top: 16px;
    right: 16px;
    z-index: 2147483647;
    width: 340px;
    background: #171e26;
    color: #e4eaf0;
    border: 1px solid rgba(151, 165, 179, 0.18);
    border-radius: 12px;
    padding: 12px 14px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    display: flex;
    flex-direction: column;
    gap: 10px;
    animation: svmSlideIn 0.2s cubic-bezier(0.16, 1, 0.3, 1);
  }
  .svm-toast-top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }
  .svm-toast-info {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    min-width: 0;
  }
  .svm-toast-icon {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: rgba(94, 196, 204, 0.14);
    color: #5ec4cc;
    display: flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
  }
  .svm-toast-info > div:last-child {
    min-width: 0;
  }
  .svm-toast-title {
    font-size: 12.5px;
    font-weight: 700;
    color: #e4eaf0;
    line-height: 1.3;
  }
  .svm-toast-sub {
    font-size: 11.5px;
    color: #97a5b3;
    line-height: 1.35;
    margin-top: 2px;
    overflow-wrap: anywhere;
  }
  .svm-toast-actions {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  .svm-toast-btns {
    display: flex;
    gap: 6px;
    width: 100%;
  }
  .svm-toast-btns > .svm-toast-btn {
    flex: 1 1 0;
    min-width: 0;
    justify-content: center;
  }
  .svm-toast-btn {
    min-height: 30px;
    padding: 4px 11px;
    white-space: nowrap;
    border-radius: 7px;
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    border: 1px solid rgba(151, 165, 179, 0.16);
    background: rgba(255, 255, 255, 0.06);
    color: #e4eaf0;
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .svm-toast-btn:hover {
    background: rgba(255, 255, 255, 0.11);
  }
  .svm-toast-btn-primary {
    background: #5ec4cc;
    color: #06181a;
    border-color: #5ec4cc;
  }
  .svm-toast-btn-primary:hover {
    background: #82d6dc;
  }
  .svm-success-view {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    padding: 16px 8px;
    text-align: center;
    gap: 8px;
  }
  .svm-success-icon {
    width: 42px;
    height: 42px;
    border-radius: 50%;
    background: rgba(111, 207, 142, 0.18);
    color: #6fcf8e;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .svm-success-title {
    font-size: 14.5px;
    font-weight: 700;
    color: #e4eaf0;
  }
  .svm-success-desc {
    font-size: 12px;
    color: #97a5b3;
  }
  @media (prefers-color-scheme: light) {
    .svm-prompt {
      background: #ffffff;
      color: #17212b;
      border-color: #c9d1d9;
      box-shadow: 0 16px 40px rgba(23, 33, 43, 0.18), 0 0 0 1px rgba(0, 0, 0, 0.05);
    }
    .svm-header { color: #0d7480; }
    .svm-label { color: #526070; }
    .svm-unlock-box {
      background: #f5f7f9;
      border-color: #c9d1d9;
    }
    .svm-unlock-header { color: #8f5400; }
    .svm-unlock-desc { color: #526070; }
    .svm-dismiss {
      background: #eef1f4;
      color: #17212b;
      border-color: #c9d1d9;
    }
    .svm-success-title { color: #17212b; }
    .svm-success-desc { color: #526070; }
    .svm-actions-sub .svm-dismiss {
      background: transparent;
      border-color: transparent;
      color: #526070;
    }
    .svm-actions-sub .svm-dismiss:hover {
      background: #eef1f4;
      color: #17212b;
    }
    .svm-never-btn { color: #526070; }
    .svm-never-btn:hover { color: #17212b; }
    .svm-toast {
      background: #ffffff;
      color: #17212b;
      border-color: #c9d1d9;
      box-shadow: 0 12px 32px rgba(23, 33, 43, 0.18);
    }
    .svm-toast-icon { background: #e3f1f2; color: #0d7480; }
    .svm-toast-title { color: #17212b; }
    .svm-toast-sub { color: #526070; }
    .svm-toast-btn {
      background: #eef1f4;
      border-color: #c9d1d9;
      color: #17212b;
    }
    .svm-toast-btn:hover { background: #e1e6eb; }
    .svm-toast-btn-primary {
      background: #0d7480;
      border-color: #0d7480;
      color: #ffffff;
    }
    .svm-toast-btn-primary:hover { background: #0b646e; }
    .svm-save { background: #0d7480; color: #ffffff; }
    .svm-save:hover:not(:disabled) { background: #0b646e; }
  }
`;

export function showCompactSaveStateToast(options: CompactSaveToastOptions): void {
  if (typeof window !== "undefined" && window.self !== window.top) {
    return;
  }
  if (document.getElementById(SAVE_PROMPT_HOST_ID)) {
    return;
  }

  const { host, shadow, cleanup } = createShadowContainer(SAVE_PROMPT_HOST_ID, SAVE_PROMPT_CSS);
  const toast = document.createElement("div");
  toast.className = "svm-toast";

  let autoDismissTimer: ReturnType<typeof setTimeout> | null = null;
  let pollTimer: ReturnType<typeof setInterval> | null = null;
  let desktopRunning = options.desktopRunning;

  const cleanupToast = () => {
    if (autoDismissTimer) {
      clearTimeout(autoDismissTimer);
      autoDismissTimer = null;
    }
    if (pollTimer) {
      clearInterval(pollTimer);
      pollTimer = null;
    }
    cleanup();
  };

  const scheduleDismiss = (ms: number) => {
    if (autoDismissTimer) clearTimeout(autoDismissTimer);
    autoDismissTimer = setTimeout(cleanupToast, ms);
  };

  const top = document.createElement("div");
  top.className = "svm-toast-top";

  const info = document.createElement("div");
  info.className = "svm-toast-info";

  const iconBox = document.createElement("div");
  iconBox.className = "svm-toast-icon";
  iconBox.appendChild(desktopRunning ? createLockIcon(15) : createDesktopIcon(15));

  const textWrap = document.createElement("div");
  const titleEl = document.createElement("div");
  titleEl.className = "svm-toast-title";
  titleEl.textContent = desktopRunning
    ? t("Vault is Locked")
    : t("Secure Vault App is not running");

  const subEl = document.createElement("div");
  subEl.className = "svm-toast-sub";
  subEl.textContent = desktopRunning
    ? t("Unlock to check & save login for {name}", { name: options.username })
    : t("Open app to check & save login for {name}", { name: options.domain });

  textWrap.appendChild(titleEl);
  textWrap.appendChild(subEl);
  info.appendChild(iconBox);
  info.appendChild(textWrap);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "svm-close-btn";
  closeBtn.title = t("Dismiss");
  closeBtn.appendChild(createCloseIcon(12));
  closeBtn.addEventListener("click", cleanupToast);

  top.appendChild(info);
  top.appendChild(closeBtn);

  const actions = document.createElement("div");
  actions.className = "svm-toast-actions";

  const neverBtn = document.createElement("button");
  neverBtn.type = "button";
  neverBtn.className = "svm-never-btn";
  neverBtn.textContent = t("Never for this site");
  neverBtn.addEventListener("click", async () => {
    await ignoreDomain(options.domain);
    cleanupToast();
  });
  const btnRow = document.createElement("div");
  btnRow.className = "svm-toast-btns";

  const primaryBtn = document.createElement("button");
  primaryBtn.type = "button";
  primaryBtn.className = "svm-toast-btn svm-toast-btn-primary";

  const startPollingStatus = () => {
    if (pollTimer) return;
    pollTimer = setInterval(async () => {
      try {
        const resp = await sendExtensionBridgeMessage<VaultStatusPayload>("get_vault_status");
        if (resp.ok && resp.payload) {
          if (resp.payload.desktopRunning && !desktopRunning) {
            desktopRunning = true;
            iconBox.replaceChildren(createLockIcon(15));
            titleEl.textContent = t("Vault is Locked");
            subEl.textContent = t("Unlock to check & save login for {name}", {
              name: options.username,
            });
            primaryBtn.disabled = false;
            primaryBtn.textContent = t("Unlock");
          }
          if (resp.payload.desktopRunning && resp.payload.configured && resp.payload.unlocked) {
            cleanupToast();
            await options.onResolvedUnlocked();
          }
        }
      } catch {
        // ignore
      }
    }, 1200);
  };

  if (!desktopRunning) {
    primaryBtn.appendChild(createDesktopIcon(13));
    primaryBtn.appendChild(document.createTextNode(t("Open App")));
    primaryBtn.addEventListener("click", async () => {
      primaryBtn.disabled = true;
      primaryBtn.textContent = t("Opening...");
      if (autoDismissTimer) {
        clearTimeout(autoDismissTimer);
        autoDismissTimer = null;
      }
      try {
        await sendExtensionBridgeMessage("launch_desktop");
      } catch {
        // ignore
      }
      startPollingStatus();
      scheduleDismiss(30000);
    });
  } else {
    if (options.biometricAvailable) {
      const bioBtn = document.createElement("button");
      bioBtn.type = "button";
      bioBtn.className = "svm-toast-btn";
      bioBtn.appendChild(createFingerprintIcon(13));
      bioBtn.appendChild(document.createTextNode(t("Biometrics")));
      bioBtn.addEventListener("click", async () => {
        bioBtn.disabled = true;
        bioBtn.textContent = t("Authenticating...");
        const bioResp = await sendExtensionBridgeMessage<{ unlocked?: boolean }>(
          "unlock_vault_biometric",
        );
        if (bioResp.ok && bioResp.payload?.unlocked) {
          cleanupToast();
          await options.onResolvedUnlocked();
        } else {
          bioBtn.disabled = false;
          bioBtn.replaceChildren(
            createFingerprintIcon(13),
            document.createTextNode(t("Biometrics")),
          );
        }
      });
      btnRow.appendChild(bioBtn);
    }

    primaryBtn.textContent = t("Unlock");
    primaryBtn.addEventListener("click", () => {
      cleanupToast();
      options.onManualUnlockRequested();
    });
  }

  btnRow.appendChild(primaryBtn);
  actions.appendChild(btnRow);
  actions.appendChild(neverBtn);
  toast.appendChild(top);
  toast.appendChild(actions);

  toast.addEventListener("mouseenter", () => {
    if (autoDismissTimer) {
      clearTimeout(autoDismissTimer);
      autoDismissTimer = null;
    }
  });
  toast.addEventListener("mouseleave", () => {
    scheduleDismiss(8000);
  });

  shadow.appendChild(toast);
  document.documentElement.appendChild(host);
  startPollingStatus();
  scheduleDismiss(desktopRunning ? 12000 : 9000);
}

export async function showSaveCredentialPrompt(data: SavePromptOptions): Promise<void> {
  // Chỉ hiển thị Save Prompt ở cửa sổ cấp cao nhất (window.top)
  if (typeof window !== "undefined" && window.self !== window.top) {
    return;
  }

  const existing = document.getElementById(SAVE_PROMPT_HOST_ID);
  if (existing) {
    return;
  }

  // Truy vấn trạng thái Vault và danh sách kho
  let desktopRunning = false;
  let isUnlocked = false;
  let biometricAvailable = false;
  let availableVaults: Array<{ id: string; name: string; isDefault?: boolean }> = [];

  try {
    const [statusResp, vaultsResp] = await Promise.all([
      sendExtensionBridgeMessage<VaultStatusPayload>("get_vault_status"),
      sendExtensionBridgeMessage<{
        vaults?: Array<{ id: string; name: string; isDefault?: boolean }>;
      }>("get_vaults"),
    ]);

    if (statusResp.ok && statusResp.payload) {
      desktopRunning = Boolean(statusResp.payload.desktopRunning);
      const configured = Boolean(statusResp.payload.configured);
      isUnlocked = desktopRunning && configured && Boolean(statusResp.payload.unlocked);
      biometricAvailable = Boolean(statusResp.payload.biometricAvailable);
    }
    if (vaultsResp.ok && Array.isArray(vaultsResp.payload?.vaults)) {
      availableVaults = vaultsResp.payload.vaults;
    }
  } catch {
    // Dự phòng khi background chưa sẵn sàng
  }

  const { host, shadow, cleanup } = createShadowContainer(SAVE_PROMPT_HOST_ID, SAVE_PROMPT_CSS);
  const container = document.createElement("div");
  container.className = "svm-prompt";

  let autoDismissTimer: ReturnType<typeof setTimeout> | null = null;
  let lockPollTimer: ReturnType<typeof setInterval> | null = null;

  const cleanupPrompt = () => {
    if (autoDismissTimer) {
      clearTimeout(autoDismissTimer);
      autoDismissTimer = null;
    }
    if (lockPollTimer) {
      clearInterval(lockPollTimer);
      lockPollTimer = null;
    }
    window.removeEventListener("keydown", onPromptKeyDown, true);
    cleanup();
  };

  const scheduleAutoDismiss = (ms = isUnlocked ? 25000 : 60000) => {
    if (autoDismissTimer) {
      clearTimeout(autoDismissTimer);
    }
    autoDismissTimer = setTimeout(() => {
      cleanupPrompt();
    }, ms);
  };

  function onPromptKeyDown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      cleanupPrompt();
    }
  }

  window.addEventListener("keydown", onPromptKeyDown, true);

  // Header & Brand
  const header = document.createElement("div");
  header.className = "svm-header";

  const brand = document.createElement("div");
  brand.className = "svm-header-brand";

  const shieldIcon = createShieldIcon(18);

  const titleSpan = document.createElement("span");
  titleSpan.textContent = data.isUpdate ? t("Update Password") : t("Save to Secure Vault?");

  const statusBadge = document.createElement("span");
  statusBadge.className = `svm-status-badge ${
    isUnlocked ? "svm-badge-unlocked" : desktopRunning ? "svm-badge-locked" : "svm-badge-offline"
  }`;
  statusBadge.textContent = isUnlocked
    ? t("Unlocked")
    : desktopRunning
      ? t("Locked")
      : t("Offline");

  brand.appendChild(shieldIcon);
  brand.appendChild(titleSpan);
  brand.appendChild(statusBadge);

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "svm-close-btn";
  closeBtn.title = t("Close");
  closeBtn.appendChild(createCloseIcon(12));
  closeBtn.addEventListener("click", cleanupPrompt);

  header.appendChild(brand);
  header.appendChild(closeBtn);

  // Form Fields
  const formRows = document.createElement("div");
  formRows.className = "svm-form-rows";

  // Title Row
  const titleRow = document.createElement("div");
  titleRow.className = "svm-row";
  const titleLabel = document.createElement("label");
  titleLabel.className = "svm-label";
  titleLabel.textContent = t("Title");
  const titleWrapper = document.createElement("div");
  titleWrapper.className = "svm-input-wrapper";
  const titleInput = document.createElement("input");
  titleInput.type = "text";
  titleInput.className = "svm-input";
  titleInput.id = "svm-save-title";
  titleInput.value = data.title;
  titleWrapper.appendChild(titleInput);
  titleRow.appendChild(titleLabel);
  titleRow.appendChild(titleWrapper);
  formRows.appendChild(titleRow);

  // Username Row
  const userRow = document.createElement("div");
  userRow.className = "svm-row";
  const userLabel = document.createElement("label");
  userLabel.className = "svm-label";
  userLabel.textContent = t("Username / Email");
  const userWrapper = document.createElement("div");
  userWrapper.className = "svm-input-wrapper";
  const userInput = document.createElement("input");
  userInput.type = "text";
  userInput.className = "svm-input";
  userInput.id = "svm-save-username";
  userInput.value = data.username;
  userWrapper.appendChild(userInput);
  userRow.appendChild(userLabel);
  userRow.appendChild(userWrapper);
  formRows.appendChild(userRow);

  // Password Row
  const pwdRow = document.createElement("div");
  pwdRow.className = "svm-row";
  const pwdLabel = document.createElement("label");
  pwdLabel.className = "svm-label";
  pwdLabel.textContent = t("Password");
  const pwdWrapper = document.createElement("div");
  pwdWrapper.className = "svm-input-wrapper";
  const pwdInput = document.createElement("input");
  pwdInput.type = "password";
  pwdInput.className = "svm-input svm-pwd-input";
  pwdInput.id = "svm-save-password";
  pwdInput.value = data.password;

  const toggleEyeBtn = document.createElement("button");
  toggleEyeBtn.type = "button";
  toggleEyeBtn.className = "svm-toggle-eye";
  toggleEyeBtn.title = t("Show password");
  let isPwdRevealed = false;
  let eyeIcon = createEyeIcon(16);
  toggleEyeBtn.appendChild(eyeIcon);

  toggleEyeBtn.addEventListener("click", () => {
    isPwdRevealed = !isPwdRevealed;
    pwdInput.type = isPwdRevealed ? "text" : "password";
    toggleEyeBtn.innerHTML = "";
    eyeIcon = isPwdRevealed ? createEyeOffIcon(16) : createEyeIcon(16);
    toggleEyeBtn.appendChild(eyeIcon);
    toggleEyeBtn.title = isPwdRevealed ? t("Hide password") : t("Show password");
  });

  pwdWrapper.appendChild(pwdInput);
  pwdWrapper.appendChild(toggleEyeBtn);

  const subInfo = document.createElement("div");
  subInfo.className = "svm-sub";
  subInfo.title = data.websiteUrl;
  subInfo.textContent = data.title;

  pwdRow.appendChild(pwdLabel);
  pwdRow.appendChild(pwdWrapper);
  pwdRow.appendChild(subInfo);
  formRows.appendChild(pwdRow);

  // Vault selector if more than 1 vault exists
  if (availableVaults.length > 1) {
    const vaultRow = document.createElement("div");
    vaultRow.className = "svm-row";
    const vaultLabel = document.createElement("label");
    vaultLabel.className = "svm-label";
    vaultLabel.textContent = t("Save to vault");
    const vaultSelect = document.createElement("select");
    vaultSelect.className = "svm-input";
    vaultSelect.id = "svm-save-vault";
    for (const v of availableVaults) {
      const opt = document.createElement("option");
      opt.value = v.id;
      opt.textContent = v.name + (v.isDefault ? ` ${t("(Default)")}` : "");
      if (v.id === data.vaultId || (!data.vaultId && v.isDefault)) {
        opt.selected = true;
      }
      vaultSelect.appendChild(opt);
    }
    vaultRow.appendChild(vaultLabel);
    vaultRow.appendChild(vaultSelect);
    formRows.appendChild(vaultRow);
  }

  // Inline Unlock-to-Save box (chỉ hiển thị khi Desktop App đang chạy nhưng Vault đang khóa)
  const unlockBox = document.createElement("div");
  unlockBox.className = "svm-unlock-box";
  unlockBox.style.display = desktopRunning && !isUnlocked ? "flex" : "none";

  const unlockHeader = document.createElement("div");
  unlockHeader.className = "svm-unlock-header";
  const lockIcon = createLockIcon(14);
  const unlockHeaderText = document.createElement("span");
  unlockHeaderText.textContent = desktopRunning
    ? t("Vault is Locked")
    : t("Desktop App is not running");
  unlockHeader.appendChild(desktopRunning ? lockIcon : createDesktopIcon(14));
  unlockHeader.appendChild(unlockHeaderText);

  const unlockDesc = document.createElement("div");
  unlockDesc.className = "svm-unlock-desc";
  unlockDesc.textContent = !desktopRunning
    ? t("Launch Secure Vault Manager to connect and save this login.")
    : biometricAvailable
      ? t("Authenticate with biometrics below or enter Master Password to unlock and save:")
      : t("Enter Master Password to unlock vault and save credentials:");

  if (!desktopRunning && !isUnlocked) {
    unlockBox.style.display = "flex";
  }

  const masterPwdRow = document.createElement("div");
  masterPwdRow.className = "svm-row";
  masterPwdRow.style.display = desktopRunning && !biometricAvailable ? "flex" : "none";

  const masterPwdInput = document.createElement("input");
  masterPwdInput.type = "password";
  masterPwdInput.className = "svm-input";
  masterPwdInput.placeholder = t("Enter Master Password...");
  masterPwdRow.appendChild(masterPwdInput);

  let togglePwdLink: HTMLButtonElement | null = null;
  if (biometricAvailable) {
    togglePwdLink = document.createElement("button");
    togglePwdLink.type = "button";
    togglePwdLink.className = "svm-toggle-pwd-link";
    togglePwdLink.textContent = t("Use Master Password");
    togglePwdLink.addEventListener("click", () => {
      const isHidden = masterPwdRow.style.display === "none";
      masterPwdRow.style.display = isHidden ? "flex" : "none";
      togglePwdLink!.textContent = isHidden ? t("Hide Master Password") : t("Use Master Password");
      if (isHidden) {
        masterPwdInput.focus();
      }
    });
  }

  const errorText = document.createElement("div");
  errorText.className = "svm-error-text";

  unlockBox.appendChild(unlockHeader);
  unlockBox.appendChild(unlockDesc);
  if (togglePwdLink) {
    unlockBox.appendChild(togglePwdLink);
  }
  unlockBox.appendChild(masterPwdRow);
  unlockBox.appendChild(errorText);

  // Actions
  const actions = document.createElement("div");
  actions.className = "svm-actions";

  const dismissBtn = document.createElement("button");
  dismissBtn.type = "button";
  dismissBtn.className = "svm-btn svm-dismiss";
  dismissBtn.textContent = t("Not Now");
  dismissBtn.addEventListener("click", cleanupPrompt);

  let bioBtn: HTMLButtonElement | null = null;
  if (biometricAvailable) {
    bioBtn = document.createElement("button");
    bioBtn.type = "button";
    bioBtn.className = "svm-btn svm-btn-bio";
    bioBtn.appendChild(createFingerprintIcon(14));
    bioBtn.appendChild(document.createTextNode(t("Biometrics & Save")));
    bioBtn.style.display = isUnlocked ? "none" : "inline-flex";
  }

  const saveBtn = document.createElement("button");
  saveBtn.type = "button";
  saveBtn.className = "svm-btn svm-save";
  saveBtn.textContent = isUnlocked
    ? data.isUpdate
      ? t("Update")
      : t("Save Password")
    : desktopRunning
      ? t("Unlock & Save")
      : t("Open App & Save");
  if (desktopRunning && !isUnlocked) {
    saveBtn.disabled = !masterPwdInput.value.trim();
  }

  masterPwdInput.addEventListener("input", () => {
    if (!isUnlocked) {
      saveBtn.disabled = !masterPwdInput.value.trim();
      errorText.style.display = "none";
    }
  });

  function updateUiToUnlocked(): void {
    isUnlocked = true;
    statusBadge.className = "svm-status-badge svm-badge-unlocked";
    statusBadge.textContent = t("Unlocked");
    unlockBox.style.display = "none";
    if (bioBtn) {
      bioBtn.style.display = "none";
    }
    saveBtn.textContent = data.isUpdate ? t("Update") : t("Save Password");
    saveBtn.disabled = false;
    errorText.style.display = "none";
  }

  function showSuccessView(): void {
    if (lockPollTimer) {
      clearInterval(lockPollTimer);
      lockPollTimer = null;
    }
    container.innerHTML = "";

    const successWrap = document.createElement("div");
    successWrap.className = "svm-success-view";

    const successIcon = document.createElement("div");
    successIcon.className = "svm-success-icon";
    const checkSvg = createCheckIcon(24, 3);
    successIcon.appendChild(checkSvg);

    const successTitle = document.createElement("div");
    successTitle.className = "svm-success-title";
    successTitle.textContent = data.isUpdate
      ? t("Password updated securely!")
      : t("Saved to vault securely!");

    const successDesc = document.createElement("div");
    successDesc.className = "svm-success-desc";
    const finalUser =
      formRows.querySelector<HTMLInputElement>("#svm-save-username")?.value.trim() || data.username;
    successDesc.textContent = `${finalUser} • ${data.websiteUrl || data.title}`;

    successWrap.appendChild(successIcon);
    successWrap.appendChild(successTitle);
    successWrap.appendChild(successDesc);
    container.appendChild(successWrap);

    setTimeout(() => {
      cleanupPrompt();
    }, 1400);
  }

  async function executeSave(): Promise<boolean> {
    const finalTitle =
      formRows.querySelector<HTMLInputElement>("#svm-save-title")?.value.trim() || data.title;
    const finalUsername =
      formRows.querySelector<HTMLInputElement>("#svm-save-username")?.value.trim() || data.username;
    const finalPassword =
      formRows.querySelector<HTMLInputElement>("#svm-save-password")?.value || data.password;
    const chosenVaultId =
      formRows.querySelector<HTMLSelectElement>("#svm-save-vault")?.value || data.vaultId;

    const resp = await sendExtensionBridgeMessage<Record<string, unknown>>("save_credential", {
      ...data,
      title: finalTitle,
      username: finalUsername,
      password: finalPassword,
      vaultId: chosenVaultId,
    });

    if (resp.ok) {
      showSuccessView();
      return true;
    }

    if (resp.error?.code === "VAULT_LOCKED") {
      isUnlocked = false;
      statusBadge.className = "svm-status-badge svm-badge-locked";
      statusBadge.textContent = t("Locked");
      unlockBox.style.display = "flex";
      if (bioBtn) {
        bioBtn.style.display = "inline-flex";
      }
      saveBtn.textContent = t("Unlock & Save");
      saveBtn.disabled = !masterPwdInput.value.trim();
      errorText.textContent = t("Vault is locked. Please authenticate to save.");
      errorText.style.display = "block";
      startLockPolling();
      return false;
    }

    errorText.textContent = resp.error?.message || t("Failed to save password. Please try again.");
    errorText.style.display = "block";
    return false;
  }

  if (bioBtn) {
    bioBtn.addEventListener("click", async () => {
      bioBtn!.disabled = true;
      bioBtn!.textContent = t("Authenticating...");
      saveBtn.disabled = true;
      errorText.style.display = "none";

      const bioResp = await sendExtensionBridgeMessage<{ unlocked?: boolean }>(
        "unlock_vault_biometric",
      );
      if (bioResp.ok && bioResp.payload?.unlocked) {
        updateUiToUnlocked();
        bioBtn!.textContent = t("Saving...");
        await executeSave();
      } else {
        bioBtn!.disabled = false;
        bioBtn!.replaceChildren(
          createFingerprintIcon(14),
          document.createTextNode(t("Biometrics & Save")),
        );
        saveBtn.disabled = !masterPwdInput.value.trim();
        errorText.textContent =
          bioResp.error?.message ||
          t("Biometric authentication failed. Please try Master Password.");
        errorText.style.display = "block";
        masterPwdRow.style.display = "flex";
        if (togglePwdLink) {
          togglePwdLink.textContent = t("Hide Master Password");
        }
        masterPwdInput.focus();
      }
    });
  }

  saveBtn.addEventListener("click", async () => {
    errorText.style.display = "none";

    if (!desktopRunning) {
      saveBtn.disabled = true;
      saveBtn.textContent = t("Opening App...");
      try {
        await sendExtensionBridgeMessage("launch_desktop");
      } catch {
        // ignore
      }
      startLockPolling();
      return;
    }

    if (!isUnlocked) {
      const masterPwd = masterPwdInput.value;
      if (!masterPwd) {
        masterPwdRow.style.display = "flex";
        if (togglePwdLink) {
          togglePwdLink.textContent = t("Hide Master Password");
        }
        errorText.textContent = t("Please enter Master Password to unlock vault.");
        errorText.style.display = "block";
        masterPwdInput.focus();
        return;
      }

      saveBtn.disabled = true;
      if (bioBtn) {
        bioBtn.disabled = true;
      }
      saveBtn.textContent = t("Unlocking...");

      const unlockResp = await sendExtensionBridgeMessage<{ unlocked?: boolean }>("unlock_vault", {
        password: masterPwd,
      });

      if (unlockResp.ok && unlockResp.payload?.unlocked) {
        updateUiToUnlocked();
        saveBtn.textContent = data.isUpdate ? t("Updating...") : t("Saving...");
        await executeSave();
      } else {
        saveBtn.disabled = !masterPwdInput.value.trim();
        if (bioBtn) {
          bioBtn.disabled = false;
        }
        saveBtn.textContent = t("Unlock & Save");
        errorText.textContent =
          unlockResp.error?.message || t("Incorrect Master Password. Please try again.");
        errorText.style.display = "block";
        masterPwdInput.focus();
        masterPwdInput.select();
      }
      return;
    }

    saveBtn.disabled = true;
    saveBtn.textContent = data.isUpdate ? t("Updating...") : t("Saving...");
    const success = await executeSave();
    if (!success) {
      saveBtn.disabled = false;
      saveBtn.textContent = data.isUpdate ? t("Update") : t("Save Password");
    }
  });

  masterPwdInput.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      e.preventDefault();
      if (!saveBtn.disabled) {
        saveBtn.click();
      }
    }
  });

  function startLockPolling(): void {
    if (lockPollTimer || isUnlocked) return;
    lockPollTimer = setInterval(async () => {
      try {
        const resp = await sendExtensionBridgeMessage<VaultStatusPayload>("get_vault_status");
        if (resp.ok && resp.payload) {
          if (resp.payload.desktopRunning && !desktopRunning) {
            desktopRunning = true;
            statusBadge.className = "svm-status-badge svm-badge-locked";
            statusBadge.textContent = t("Locked");
            unlockHeader.replaceChildren(createLockIcon(14), unlockHeaderText);
            unlockHeaderText.textContent = t("Vault is Locked");
            unlockDesc.textContent = biometricAvailable
              ? t("Authenticate with biometrics below or enter Master Password to unlock and save:")
              : t("Enter Master Password to unlock vault and save credentials:");
            masterPwdRow.style.display = biometricAvailable ? "none" : "flex";
            saveBtn.textContent = t("Unlock & Save");
            saveBtn.disabled = !masterPwdInput.value.trim();
          }
          if (resp.payload.desktopRunning && resp.payload.configured && resp.payload.unlocked) {
            if (lockPollTimer) {
              clearInterval(lockPollTimer);
              lockPollTimer = null;
            }
            updateUiToUnlocked();
          }
        }
      } catch {
        // Dự phòng
      }
    }, 1500);
  }

  if (!isUnlocked) {
    startLockPolling();
  }

  const neverSiteBtn = document.createElement("button");
  neverSiteBtn.type = "button";
  neverSiteBtn.className = "svm-never-btn";
  neverSiteBtn.textContent = t("Never for this site");
  neverSiteBtn.addEventListener("click", async () => {
    const targetDomain = data.websiteUrl
      ? new URL(data.websiteUrl).hostname
      : window.location.hostname;
    await ignoreDomain(targetDomain);
    cleanupPrompt();
  });
  // Two tiers, so long labels (Vietnamese is ~30% longer) never overflow:
  // the main actions share the full width, and below them the quiet
  // "never for this site" link and "not now".
  const mainRow = document.createElement("div");
  mainRow.className = "svm-actions-main";
  if (bioBtn) {
    mainRow.appendChild(bioBtn);
  }
  mainRow.appendChild(saveBtn);

  const subRow = document.createElement("div");
  subRow.className = "svm-actions-sub";
  subRow.appendChild(neverSiteBtn);
  subRow.appendChild(dismissBtn);

  actions.appendChild(mainRow);
  actions.appendChild(subRow);

  container.appendChild(header);
  container.appendChild(formRows);
  container.appendChild(unlockBox);
  container.appendChild(actions);
  shadow.appendChild(container);
  document.documentElement.appendChild(host);

  container.addEventListener("mouseenter", () => {
    if (autoDismissTimer) {
      clearTimeout(autoDismissTimer);
      autoDismissTimer = null;
    }
  });
  container.addEventListener("focusin", () => {
    if (autoDismissTimer) {
      clearTimeout(autoDismissTimer);
      autoDismissTimer = null;
    }
  });
  container.addEventListener("mouseleave", () => {
    scheduleAutoDismiss(isUnlocked ? 20000 : 45000);
  });

  scheduleAutoDismiss();
}
