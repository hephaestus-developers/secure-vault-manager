/**
 * @file extension/src/content/ui/crop-overlay.ts
 * @brief Lớp phủ chọn vùng (Crop Overlay) và Toast thông báo kết quả quét QR 2FA trên trang web.
 */

import { autofillCredentialsOnPage } from "../autofill";
import { themedCss } from "../../services/prefs";
import { t } from "../../services/i18n";

const CROP_HOST_ID = "svm-qr-crop-host";
const QR_TOAST_HOST_ID = "svm-qr-toast-host";

export interface QrCropResultToastParams {
  ok: boolean;
  isInfo?: boolean;
  title: string;
  message: string;
  code?: string;
}

let activeCropCleanup: (() => void) | null = null;

/**
 * Gỡ bỏ Crop Overlay nếu đang mở.
 */
export function dismissQrCropOverlay(): void {
  if (activeCropCleanup) {
    activeCropCleanup();
    activeCropCleanup = null;
  }
  const existing = document.getElementById(CROP_HOST_ID);
  if (existing) {
    existing.remove();
  }
}

/**
 * Hiển thị lớp phủ kéo-thả vùng chọn để cắt mã QR trên trang hiện tại.
 */
export function startQrCropOverlay(itemTitle?: string): void {
  dismissQrCropOverlay();
  if (!document.documentElement) {
    return;
  }

  const host = document.createElement("div");
  host.id = CROP_HOST_ID;
  host.style.cssText =
    "position: fixed !important; inset: 0 !important; width: 100vw !important; height: 100vh !important; " +
    "z-index: 2147483647 !important; pointer-events: auto !important; margin: 0 !important; padding: 0 !important;";

  const shadow = host.attachShadow({ mode: "closed" });

  const style = document.createElement("style");
  style.textContent = `
    .backdrop {
      position: fixed;
      inset: 0;
      cursor: crosshair;
      user-select: none;
      -webkit-user-select: none;
      background: rgba(16, 21, 27, 0.48);
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
    }
    .backdrop.dragging {
      background: transparent;
    }
    .toolbar {
      position: fixed;
      top: 16px;
      left: 50%;
      transform: translateX(-50%);
      display: inline-flex;
      align-items: center;
      gap: 10px;
      padding: 9px 14px;
      border-radius: 999px;
      background: rgba(23, 30, 38, 0.96);
      color: #e4eaf0;
      border: 1px solid #374553;
      box-shadow: 0 12px 30px rgba(0, 0, 0, 0.45);
      font-size: 12.5px;
      font-weight: 500;
      z-index: 2;
      cursor: default;
      /* With left: 50% the box may only use the right half of the page, so it
         would wrap; max-content keeps it on one line up to the cap. */
      width: max-content;
      max-width: min(92vw, 640px);
      box-sizing: border-box;
      white-space: nowrap;
    }
    .toolbar > span {
      min-width: 0;
      overflow: hidden;
      text-overflow: ellipsis;
    }
    .toolbar > span:first-child {
      flex-shrink: 0;
    }
    .toolbarAccent {
      color: #5ec4cc;
      font-weight: 700;
      flex: 0 1 auto;
      min-width: 4em;
    }
    .toolbarHint {
      color: #f0b35a;
      font-size: 11.5px;
    }
    .toolbarHint:empty {
      display: none;
    }
    .cancelBtn {
      flex-shrink: 0;
      white-space: nowrap;
      border: 1px solid #374553;
      background: #29333e;
      color: #e4eaf0;
      border-radius: 999px;
      padding: 4px 10px;
      font-size: 11.5px;
      font-weight: 600;
      cursor: pointer;
    }
    .cancelBtn:hover {
      background: #374553;
      color: #ffffff;
    }
    .selectionBox {
      position: fixed;
      display: none;
      border: 2px solid #5ec4cc;
      border-radius: 6px;
      box-shadow: 0 0 0 99999px rgba(16, 21, 27, 0.52);
      pointer-events: none;
      box-sizing: border-box;
    }
    @media (prefers-color-scheme: light) {
      .toolbar {
        background: rgba(255, 255, 255, 0.97);
        color: #17212b;
        border-color: #c9d1d9;
        box-shadow: 0 12px 30px rgba(23, 33, 43, 0.18);
      }
      .toolbarAccent { color: #0d7480; }
      .toolbarHint { color: #8f5400; }
      .cancelBtn { background: #eef1f4; border-color: #c9d1d9; color: #17212b; }
      .cancelBtn:hover { background: #e1e6eb; color: #17212b; }
      .selectionBox { border-color: #0d7480; }
    }
  `;
  style.textContent = themedCss(style.textContent);

  const backdrop = document.createElement("div");
  backdrop.className = "backdrop";

  const toolbar = document.createElement("div");
  toolbar.className = "toolbar";

  const label = document.createElement("span");
  label.textContent = t("Drag selection box around 2FA QR code");
  toolbar.appendChild(label);

  if (itemTitle && itemTitle.trim()) {
    const targetSpan = document.createElement("span");
    targetSpan.className = "toolbarAccent";
    targetSpan.textContent = `• ${itemTitle.trim()}`;
    toolbar.appendChild(targetSpan);
  }

  const hintSpan = document.createElement("span");
  hintSpan.className = "toolbarHint";
  toolbar.appendChild(hintSpan);

  const cancelBtn = document.createElement("button");
  cancelBtn.type = "button";
  cancelBtn.className = "cancelBtn";
  cancelBtn.textContent = t("Cancel (Esc)");
  toolbar.appendChild(cancelBtn);

  const selectionBox = document.createElement("div");
  selectionBox.className = "selectionBox";

  backdrop.appendChild(selectionBox);
  backdrop.appendChild(toolbar);
  shadow.appendChild(style);
  shadow.appendChild(backdrop);

  let isDragging = false;
  let startX = 0;
  let startY = 0;
  let curX = 0;
  let curY = 0;

  const sendCancelToBackground = () => {
    const extChrome = (globalThis as Record<string, any>).chrome;
    if (extChrome?.runtime?.sendMessage) {
      extChrome.runtime.sendMessage({ action: "qr_crop_cancelled", payload: {} });
    }
  };

  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      dismissQrCropOverlay();
      sendCancelToBackground();
    }
  };

  const cleanupListeners = () => {
    window.removeEventListener("keydown", onKeyDown, true);
  };
  activeCropCleanup = cleanupListeners;

  window.addEventListener("keydown", onKeyDown, true);

  cancelBtn.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
  });
  cancelBtn.addEventListener("click", (e) => {
    e.stopPropagation();
    dismissQrCropOverlay();
    sendCancelToBackground();
  });
  toolbar.addEventListener("pointerdown", (e) => {
    e.stopPropagation();
  });

  const updateBox = () => {
    const left = Math.min(startX, curX);
    const top = Math.min(startY, curY);
    const width = Math.abs(curX - startX);
    const height = Math.abs(curY - startY);
    selectionBox.style.left = `${left}px`;
    selectionBox.style.top = `${top}px`;
    selectionBox.style.width = `${width}px`;
    selectionBox.style.height = `${height}px`;
    return { left, top, width, height };
  };

  backdrop.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    isDragging = true;
    startX = e.clientX;
    startY = e.clientY;
    curX = e.clientX;
    curY = e.clientY;
    hintSpan.textContent = "";
    backdrop.classList.add("dragging");
    selectionBox.style.display = "block";
    updateBox();
    try {
      backdrop.setPointerCapture(e.pointerId);
    } catch {
      // ignore if unsupported
    }
  });

  backdrop.addEventListener("pointermove", (e) => {
    if (!isDragging) return;
    e.preventDefault();
    curX = Math.max(0, Math.min(window.innerWidth, e.clientX));
    curY = Math.max(0, Math.min(window.innerHeight, e.clientY));
    updateBox();
  });

  const finishDrag = (e: PointerEvent) => {
    if (!isDragging) return;
    isDragging = false;
    e.preventDefault();
    curX = Math.max(0, Math.min(window.innerWidth, e.clientX));
    curY = Math.max(0, Math.min(window.innerHeight, e.clientY));
    const rect = updateBox();

    try {
      backdrop.releasePointerCapture(e.pointerId);
    } catch {
      // ignore
    }

    if (rect.width < 16 || rect.height < 16) {
      backdrop.classList.remove("dragging");
      selectionBox.style.display = "none";
      hintSpan.textContent = t("Selection too small, please drag a larger area");
      return;
    }

    // Ẩn toàn bộ overlay trước khi Background gọi captureVisibleTab
    host.style.display = "none";
    requestAnimationFrame(() => {
      requestAnimationFrame(() => {
        dismissQrCropOverlay();
        const extChrome = (globalThis as Record<string, any>).chrome;
        if (extChrome?.runtime?.sendMessage) {
          extChrome.runtime.sendMessage({
            action: "qr_crop_selected",
            payload: {
              rect: {
                x: rect.left,
                y: rect.top,
                width: rect.width,
                height: rect.height,
              },
              devicePixelRatio: window.devicePixelRatio || 1,
            },
          });
        }
      });
    });
  };

  backdrop.addEventListener("pointerup", finishDrag);
  backdrop.addEventListener("pointercancel", () => {
    isDragging = false;
    backdrop.classList.remove("dragging");
    selectionBox.style.display = "none";
  });

  document.documentElement.appendChild(host);
}

/**
 * Hiển thị toast kết quả quét/cập nhật mã QR 2FA ở góc trên-phải màn hình.
 */
export function showQrResultToast(params: QrCropResultToastParams): void {
  const existing = document.getElementById(QR_TOAST_HOST_ID);
  if (existing) {
    existing.remove();
  }
  if (!document.body && !document.documentElement) {
    return;
  }

  const host = document.createElement("div");
  host.id = QR_TOAST_HOST_ID;
  host.style.cssText =
    "position: fixed !important; top: 16px !important; right: 16px !important; z-index: 2147483647 !important;";

  const shadow = host.attachShadow({ mode: "closed" });
  const style = document.createElement("style");
  style.textContent = `
    .card {
      width: 340px;
      background: #1b232c;
      color: #e4eaf0;
      border: 1px solid #29333e;
      border-radius: 12px;
      padding: 14px 16px;
      box-shadow: 0 14px 36px rgba(0, 0, 0, 0.52);
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      font-size: 12.5px;
      box-sizing: border-box;
      max-width: calc(100vw - 32px);
    }
    .header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      margin-bottom: 6px;
    }
    .title {
      font-weight: 700;
      font-size: 13px;
      min-width: 0;
      overflow-wrap: anywhere;
      color: ${params.ok ? "#6fcf8e" : params.isInfo ? "#5ec4cc" : "#ff8a8f"};
    }
    .closeBtn {
      background: transparent;
      border: none;
      color: #97a5b3;
      font-size: 16px;
      line-height: 1;
      cursor: pointer;
      padding: 0 4px;
    }
    .closeBtn:hover {
      color: #ffffff;
    }
    .msg {
      color: #b8c3ce;
      line-height: 1.45;
      margin-bottom: ${params.code ? "10px" : "0"};
    }
    .codeRow {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      background: #171e26;
      border: 1px solid #29333e;
      border-radius: 8px;
      padding: 8px 10px;
    }
    .codeVal {
      font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      font-size: 18px;
      font-weight: 700;
      letter-spacing: 2px;
      color: #6fcf8e;
      white-space: nowrap;
      flex-shrink: 0;
    }
    .btnRow {
      display: flex;
      gap: 6px;
    }
    .btn {
      border: 1px solid #374553;
      background: #29333e;
      color: #e4eaf0;
      border-radius: 6px;
      padding: 5px 9px;
      font-size: 11.5px;
      font-weight: 600;
      cursor: pointer;
      white-space: nowrap;
    }
    .btn:hover {
      background: #374553;
    }
    .btnPrimary {
      border: none;
      background: #5ec4cc;
      color: #06181a;
    }
    .btnPrimary:hover {
      background: #82d6dc;
    }
    @media (prefers-color-scheme: light) {
      .card {
        background: #ffffff;
        color: #17212b;
        border-color: #c9d1d9;
        box-shadow: 0 14px 36px rgba(23, 33, 43, 0.18);
      }
      .title { color: ${params.ok ? "#1b7a3d" : params.isInfo ? "#0d7480" : "#b42335"}; }
      .closeBtn { color: #526070; }
      .closeBtn:hover { color: #17212b; }
      .msg { color: #526070; }
      .codeRow { background: #f5f7f9; border-color: #e1e6eb; }
      .codeVal { color: #1b7a3d; }
      .btn { background: #eef1f4; border-color: #c9d1d9; color: #17212b; }
      .btn:hover { background: #e1e6eb; }
      .btnPrimary { background: #0d7480; color: #ffffff; }
      .btnPrimary:hover { background: #0b646e; }
    }
  `;
  style.textContent = themedCss(style.textContent);

  const card = document.createElement("div");
  card.className = "card";

  const header = document.createElement("div");
  header.className = "header";

  const titleEl = document.createElement("span");
  titleEl.className = "title";
  titleEl.textContent = params.title;

  const closeBtn = document.createElement("button");
  closeBtn.type = "button";
  closeBtn.className = "closeBtn";
  closeBtn.textContent = "×";
  closeBtn.addEventListener("click", () => host.remove());

  header.appendChild(titleEl);
  header.appendChild(closeBtn);
  card.appendChild(header);

  const msgEl = document.createElement("div");
  msgEl.className = "msg";
  msgEl.textContent = params.message;
  card.appendChild(msgEl);

  const cleanCode = (params.code || "").trim();
  if (cleanCode) {
    // Copied only when the user presses Copy: overwriting their clipboard
    // unasked would be surprising (the code also expires within 30 s).
    const codeRow = document.createElement("div");
    codeRow.className = "codeRow";

    const codeSpan = document.createElement("span");
    codeSpan.className = "codeVal";
    codeSpan.textContent =
      cleanCode.length === 6 ? `${cleanCode.slice(0, 3)} ${cleanCode.slice(3)}` : cleanCode;

    const btnRow = document.createElement("div");
    btnRow.className = "btnRow";

    const copyBtn = document.createElement("button");
    copyBtn.type = "button";
    copyBtn.className = "btn";
    copyBtn.textContent = t("Copy");
    copyBtn.addEventListener("click", () => {
      if (navigator.clipboard?.writeText) {
        void navigator.clipboard.writeText(cleanCode).then(
          () => {
            copyBtn.textContent = t("Copied");
          },
          () => {},
        );
      }
    });

    const fillBtn = document.createElement("button");
    fillBtn.type = "button";
    fillBtn.className = "btn btnPrimary";
    fillBtn.textContent = t("Fill Code");
    fillBtn.addEventListener("click", () => {
      const filled = autofillCredentialsOnPage({ totpCode: cleanCode });
      msgEl.textContent = filled
        ? t("Filled 2FA code into verification field on page.")
        : t("No 2FA input field detected on page; code is ready to copy.");
    });

    btnRow.appendChild(copyBtn);
    btnRow.appendChild(fillBtn);
    codeRow.appendChild(codeSpan);
    codeRow.appendChild(btnRow);
    card.appendChild(codeRow);
  }

  shadow.appendChild(style);
  shadow.appendChild(card);
  (document.body || document.documentElement).appendChild(host);

  const ttlMs = cleanCode ? 14000 : 7500;
  setTimeout(() => {
    if (host.isConnected) {
      host.remove();
    }
  }, ttlMs);
}
