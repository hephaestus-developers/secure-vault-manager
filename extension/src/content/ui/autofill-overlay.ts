/**
 * @file extension/src/content/ui/autofill-overlay.ts
 * @brief Hộp chọn tài khoản nhanh (Inline Autofill Popover) hiển thị trong Shadow DOM khi người dùng chạm vào ô nhập liệu.
 */

import {
  CredentialSecretPayload,
  CredentialSummary,
  CredentialsListPayload,
  sendExtensionBridgeMessage,
} from "../../services/protocol";
import { autofillCredentialsOnPage, fillTotpCode } from "../autofill";
import { classifyDocumentFields, isSearchOrFilterInput } from "../classifier";
import { markShown, refuseActivation } from "./clickjack-guard";
import { themedCss } from "../../services/prefs";
import { t } from "../../services/i18n";

let suppressedInput: HTMLInputElement | null = null;

export function setupInlineAutofillOverlay(): void {
  const handleInteraction = async (event: Event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) return;
    if (event.type === "click" && target === suppressedInput) {
      return;
    }

    const fields = classifyDocumentFields(document);
    const isTotp = target === fields.totpInput || fields.totpInputs.includes(target);
    let isUserOrPass = target === fields.usernameInput || target === fields.passwordInput;

    // Dự phòng bổ sung: nếu target là ô text/email hiển thị đứng trước passwordInput trong cùng biểu mẫu
    if (!isUserOrPass && !isTotp && fields.passwordInput && !isSearchOrFilterInput(target)) {
      const targetForm = target.closest("form");
      const passwordForm = fields.passwordInput.closest("form");
      const sameForm = targetForm === passwordForm;
      const p = target.compareDocumentPosition(fields.passwordInput);
      const isBeforePassword = (p & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
      const targetType = (target.type || "text").toLowerCase();
      if (
        sameForm &&
        isBeforePassword &&
        (targetType === "text" || targetType === "email" || targetType === "") &&
        !target.disabled &&
        !target.readOnly
      ) {
        isUserOrPass = true;
      }
    }

    if (!isUserOrPass && !isTotp) {
      return;
    }

    const resp = await sendExtensionBridgeMessage<CredentialsListPayload>("get_credentials", {
      domain: window.location.hostname,
    });
    if (!resp.ok || !resp.payload?.credentials?.length) {
      return;
    }

    if (document.activeElement !== target) {
      return;
    }

    renderInlinePopover(target, resp.payload.credentials, isTotp);
  };

  document.addEventListener("focusin", handleInteraction, true);
  document.addEventListener("click", handleInteraction, true);
  document.addEventListener(
    "focusout",
    (event) => {
      if (event.target === suppressedInput) {
        suppressedInput = null;
      }
    },
    true,
  );
}

function renderInlinePopover(
  anchor: HTMLInputElement,
  credentials: CredentialSummary[],
  isTotpField = false,
): void {
  const existing = document.getElementById("svm-inline-overlay-host");
  if (existing) {
    existing.remove();
  }

  const rect = anchor.getBoundingClientRect();
  const host = document.createElement("div");
  host.id = "svm-inline-overlay-host";
  const shadow = host.attachShadow({ mode: "closed" });

  const style = document.createElement("style");
  style.textContent = `
    .svm-menu {
      position: fixed;
      top: ${Math.round(rect.bottom + 6)}px;
      left: ${Math.round(rect.left)}px;
      width: ${Math.max(260, Math.round(rect.width))}px;
      z-index: 2147483646;
      background: #171e26;
      color: #e4eaf0;
      border: 1px solid #29333e;
      border-radius: 10px;
      padding: 6px;
      box-shadow: 0 10px 28px rgba(0, 0, 0, 0.45);
      font-family: -apple-system, BlinkMacSystemFont, 'Inter', 'Segoe UI', sans-serif;
      font-size: 12.5px;
    }
    .svm-header {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 8px 6px;
      margin-bottom: 4px;
      border-bottom: 1px solid #29333e;
      font-size: 11px;
      font-weight: 600;
      color: #5ec4cc;
    }
    .svm-row {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      width: 100%;
      padding: 7px 10px;
      background: transparent;
      border: none;
      border-radius: 6px;
      color: inherit;
      cursor: pointer;
      text-align: left;
    }
    .svm-row:hover, .svm-row[data-active="true"] {
      background: #29333e;
    }
    .svm-info {
      display: flex;
      flex-direction: column;
      min-width: 0;
      flex: 1;
    }
    .svm-title-row {
      display: flex;
      align-items: center;
      gap: 6px;
      min-width: 0;
    }
    .svm-title {
      flex: 0 1 auto;
      min-width: 2.5em;
      font-weight: 600;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .svm-user {
      color: #97a5b3;
      font-size: 11px;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }
    .svm-badge {
      padding: 2px 6px;
      border-radius: 4px;
      background: rgba(111, 207, 142, 0.14);
      color: #6fcf8e;
      font-size: 10px;
      font-weight: 700;
      font-family: monospace;
      flex-shrink: 0;
      white-space: nowrap;
    }
    .svm-vault-badge {
      flex: 0 1000 auto;
      min-width: 4.5em;
      max-width: 50%;
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
      padding: 1px 5px;
      border-radius: 4px;
      background: rgba(94, 196, 204, 0.15);
      color: #5ec4cc;
      font-size: 9.5px;
      font-weight: 600;
      vertical-align: middle;
    }
    @media (prefers-color-scheme: light) {
      .svm-menu {
        background: #ffffff;
        color: #17212b;
        border-color: #c9d1d9;
        box-shadow: 0 8px 24px rgba(23, 33, 43, 0.14);
      }
      .svm-header {
        border-bottom-color: #eef1f4;
        color: #0d7480;
      }
      .svm-row:hover, .svm-row[data-active="true"] {
        background: #eef1f4;
      }
      .svm-user {
        color: #526070;
      }
      .svm-badge {
        background: rgba(27, 122, 61, 0.12);
        color: #1b7a3d;
      }
    }
  `;
  style.textContent = themedCss(style.textContent);
  shadow.appendChild(style);

  const menu = document.createElement("div");
  menu.className = "svm-menu";

  const header = document.createElement("div");
  header.className = "svm-header";
  header.textContent = isTotpField ? t("Secure Vault 2FA") : t("Secure Vault Autofill");
  menu.appendChild(header);

  const visibleItems = credentials.slice(0, 4);
  const rows: HTMLButtonElement[] = [];
  let activeIndex = -1;

  const currentFields = classifyDocumentFields(document);
  const totpTargets = currentFields.totpInputs.length > 1 ? currentFields.totpInputs : [anchor];

  /** Fills `cred` if `event` on `control` is a genuine user action (see clickjack-guard). */
  const triggerFill = (cred: CredentialSummary, event: Event, control: Element) => {
    if (refuseActivation(event, host, control)) {
      return;
    }
    cleanup();
    void (async () => {
      let filledCode = "";
      if (isTotpField && cred.totpCode) {
        fillTotpCode(totpTargets, cred.totpCode);
        filledCode = cred.totpCode;
      }
      const secretResp = await sendExtensionBridgeMessage<CredentialSecretPayload>(
        "fill_credential",
        { itemId: cred.id },
      );
      const code = secretResp.payload?.totpCode || cred.totpCode;
      if (isTotpField && code) {
        if (code !== filledCode) {
          fillTotpCode(totpTargets, code);
        }
      } else {
        autofillCredentialsOnPage({
          username: secretResp.payload?.username || cred.username,
          password: secretResp.payload?.password || "",
          totpCode: code,
        });
      }
    })();
  };

  const updateActiveRow = () => {
    rows.forEach((r, idx) => {
      r.setAttribute("data-active", activeIndex >= 0 && idx === activeIndex ? "true" : "false");
    });
  };

  for (let i = 0; i < visibleItems.length; i++) {
    const cred = visibleItems[i];
    const row = document.createElement("button");
    row.type = "button";
    row.className = "svm-row";
    row.setAttribute("data-active", "false");

    const info = document.createElement("div");
    info.className = "svm-info";

    // Title and badges share one row: the title keeps priority, the badges
    // shrink (with an ellipsis) instead of being cut off with it.
    const titleSpan = document.createElement("span");
    titleSpan.className = "svm-title-row";
    const titleText = document.createElement("span");
    titleText.className = "svm-title";
    titleText.textContent = cred.title;
    titleSpan.appendChild(titleText);

    if (cred.category === "database" || cred.category === "server") {
      const catBadge = document.createElement("span");
      catBadge.className = "svm-vault-badge";
      catBadge.textContent = cred.category === "database" ? "DB" : t("Server");
      titleSpan.appendChild(catBadge);
    }

    const vName = cred.vaultName?.trim();
    if (vName && !vName.toLowerCase().startsWith("vault_")) {
      const vBadge = document.createElement("span");
      vBadge.className = "svm-vault-badge";
      vBadge.textContent = vName;
      titleSpan.appendChild(vBadge);
    }

    const userSpan = document.createElement("span");
    userSpan.className = "svm-user";
    userSpan.textContent = cred.username;

    info.appendChild(titleSpan);
    info.appendChild(userSpan);
    row.appendChild(info);

    if (cred.hasTotp && cred.totpCode) {
      const badge = document.createElement("span");
      badge.className = "svm-badge";
      badge.textContent = isTotpField ? t("Fill: {code}", { code: cred.totpCode }) : "2FA";
      row.appendChild(badge);
    }

    row.addEventListener("mousedown", (e) => {
      e.preventDefault();
      triggerFill(cred, e, row);
    });

    rows.push(row);
    menu.appendChild(row);
  }

  shadow.appendChild(menu);
  document.documentElement.appendChild(host);
  markShown(host);

  const updatePosition = () => {
    if (!anchor.isConnected) {
      cleanup();
      return;
    }
    const r = anchor.getBoundingClientRect();
    const menuWidth = Math.max(260, Math.round(r.width));
    const menuHeight = menu.offsetHeight || 180;
    const clampedLeft = Math.min(
      Math.max(8, Math.round(r.left)),
      Math.max(8, window.innerWidth - menuWidth - 8),
    );
    const shouldFlipUp =
      r.bottom + menuHeight + 8 > window.innerHeight && r.top - menuHeight - 6 >= 8;
    const topPos = shouldFlipUp ? Math.round(r.top - menuHeight - 6) : Math.round(r.bottom + 6);
    menu.style.top = `${topPos}px`;
    menu.style.left = `${clampedLeft}px`;
    menu.style.width = `${menuWidth}px`;
  };

  updatePosition();

  const onInput = () => {
    suppressedInput = anchor;
    cleanup();
  };

  const onKeyDown = (e: KeyboardEvent) => {
    // Page script can dispatch key events on its own input: ignore them, or it
    // could pick and fill a credential with ArrowDown + Enter, unseen.
    if (!e.isTrusted) {
      return;
    }
    if (e.key === "ArrowDown") {
      e.preventDefault();
      activeIndex = activeIndex < 0 ? 0 : (activeIndex + 1) % visibleItems.length;
      updateActiveRow();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      activeIndex = activeIndex <= 0 ? visibleItems.length - 1 : activeIndex - 1;
      updateActiveRow();
    } else if (e.key === "Enter") {
      if (activeIndex >= 0 && visibleItems[activeIndex]) {
        e.preventDefault();
        triggerFill(visibleItems[activeIndex], e, rows[activeIndex]);
      } else {
        cleanup();
      }
    } else if (e.key === "Escape") {
      suppressedInput = anchor;
      cleanup();
    }
  };

  function cleanup() {
    host.remove();
    anchor.removeEventListener("blur", cleanup);
    anchor.removeEventListener("keydown", onKeyDown);
    anchor.removeEventListener("input", onInput);
    window.removeEventListener("scroll", updatePosition, true);
    window.removeEventListener("resize", updatePosition);
  }
  anchor.addEventListener("blur", cleanup);
  anchor.addEventListener("keydown", onKeyDown);
  anchor.addEventListener("input", onInput);
  window.addEventListener("scroll", updatePosition, true);
  window.addEventListener("resize", updatePosition);
}
