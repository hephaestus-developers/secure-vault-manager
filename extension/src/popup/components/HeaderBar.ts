/**
 * @file extension/src/popup/components/HeaderBar.ts
 * @brief Thanh tiêu đề của Extension Popup chứa logo và các nút thao tác nhanh (tạo mật khẩu, quét QR, khóa kho).
 */

import { createGeneratorIcon, createLockIcon, createQrCodeIconSvg } from "./icons";
import { t } from "../../services/i18n";
import { extensionVersion } from "../../services/protocol";

export interface HeaderBarProps {
  unlocked: boolean;
  showGenerator?: boolean;
  appVersion?: string;
  onToggleGenerator?: () => void;
  onScanQr?: () => void;
  onLockVault?: () => void;
}

export function updateHeaderGeneratorActive(active: boolean): void {
  const genBtn = document.getElementById("svm-header-gen-btn");
  if (genBtn) {
    genBtn.className = active ? "iconBtn iconBtnActive" : "iconBtn";
  }
}

export function createHeaderBar(props: HeaderBarProps): HTMLElement {
  const header = document.createElement("header");
  header.className = "headerBar";

  const brand = document.createElement("div");
  brand.className = "brandGroup";

  const logoImg = document.createElement("img");
  logoImg.src = "./app_logo.svg";
  logoImg.width = 20;
  logoImg.height = 20;
  logoImg.alt = t("Secure Vault");
  logoImg.style.cssText = "display: block; flex-shrink: 0;";

  const title = document.createElement("span");
  title.className = "brandTitle";
  title.textContent = t("Secure Vault");

  // Version on hover, for support requests (no footer: the popup is small).
  brand.title = [
    "Secure Vault Manager",
    t("Extension: {version}", { version: extensionVersion() }),
    props.appVersion ? t("Desktop app: {version}", { version: props.appVersion }) : "",
  ]
    .filter(Boolean)
    .join("\n");

  brand.appendChild(logoImg);
  brand.appendChild(title);

  header.appendChild(brand);

  if (props.unlocked && (props.onToggleGenerator || props.onLockVault || props.onScanQr)) {
    const actions = document.createElement("div");
    actions.className = "headerActions";

    if (props.onToggleGenerator) {
      const genBtn = document.createElement("button");
      genBtn.id = "svm-header-gen-btn";
      genBtn.type = "button";
      genBtn.className = props.showGenerator ? "iconBtn iconBtnActive" : "iconBtn";
      genBtn.title = t("Password Generator");
      genBtn.appendChild(createGeneratorIcon(14));
      genBtn.addEventListener("click", props.onToggleGenerator);
      actions.appendChild(genBtn);
    }

    if (props.onScanQr) {
      const qrBtn = document.createElement("button");
      qrBtn.type = "button";
      qrBtn.className = "iconBtn";
      qrBtn.title = t("Scan / Crop 2FA QR Code");
      qrBtn.appendChild(createQrCodeIconSvg(14));
      qrBtn.addEventListener("click", props.onScanQr);
      actions.appendChild(qrBtn);
    }

    if (props.onLockVault) {
      const lockBtn = document.createElement("button");
      lockBtn.type = "button";
      lockBtn.className = "iconBtn";
      lockBtn.title = t("Lock Vault");
      lockBtn.appendChild(createLockIcon(14));
      lockBtn.addEventListener("click", props.onLockVault);
      actions.appendChild(lockBtn);
    }

    header.appendChild(actions);
  }

  return header;
}
