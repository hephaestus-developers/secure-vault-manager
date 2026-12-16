/**
 * @file extension/src/content/classifier.ts
 * @brief Bộ phân loại trường nhập liệu DOM (Heuristic Form Classifier) nhận diện Username, Password và mã xác thực 2 bước.
 */

export interface ClassifiedFormFields {
  usernameInput: HTMLInputElement | null;
  passwordInput: HTMLInputElement | null;
  newPasswordInput: HTMLInputElement | null;
  totpInput: HTMLInputElement | null;
  totpInputs: HTMLInputElement[];
}

const USERNAME_PATTERNS =
  /(?:^|[^a-zA-Z0-9])(?:j[-_]?|os[-_]?|txt[-_]?|form[-_]?)?(user(name)?|e[-_]?mail|login([-_]?id)?|account([-_ ]?(name|id))?|identifier|user[-_ ]?id|member[-_ ]?id)(?:$|[^a-zA-Z0-9])/i;
const NEW_PASSWORD_PATTERNS =
  /\b(new[-_ ]?pass(word)?|create[-_ ]?pass(word)?)\b|mật[-_ ]?khẩu[-_ ]?mới/i;
const CONFIRM_PASSWORD_PATTERNS =
  /\b(confirm|repeat|retype|verify[-_ ]?pass(word)?|again)\b|xác[-_ ]?nhận|nhập[-_ ]?lại/i;
const LOGIN_CONTEXT_PATTERNS =
  /\b(sign[-_ ]?in|log[-_ ]?in|auth(enticate)?|sso|account)\b|đăng[-_ ]?nhập/i;
const TOTP_PATTERNS =
  /totp|2fa|mfa|passcode|one[-_ ]?time|two[-_ ]?factor|2[-_ ]?factor|verification[-_ ]?code|security[-_ ]?code|auth[-_ ]?code|authenticator|recovery[-_ ]?code|(?:^|[^a-zA-Z0-9])(otp|otc|pin)(?:$|[^a-zA-Z0-9]|[A-Z])|^x{6,8}$/i;

const NON_TOTP_INPUT_PATTERNS =
  /\b(title|subject|summary|description|comment|body|content|message|note|slug|branch|commit|repo(sitory)?|project|group|tag|label|milestone|url|link|website|address|street|city|country|company|first[-_ ]?name|last[-_ ]?name|full[-_ ]?name)\b/i;

const TOTP_PAGE_STRONG_PATTERNS =
  /two[-_ ]?factor|2fa|mfa|totp|authenticator|one[-_ ]?time|verification[-_ ]?code|security[-_ ]?code|6[-_ ]?digit|enter[-_ ]+(?:the[-_ ]+)?code|xác[-_ ]?thực[-_ ]?(?:hai|2)[-_ ]?bước|mã[-_ ]?xác[-_ ]?thực/i;

const SUBMIT_PATTERNS =
  /sign[-_ ]?in|log[-_ ]?in|đăng[-_ ]?nhập|submit|continue|tiếp[-_ ]?tục|authenticate|xác[-_ ]?thực/i;

const SEARCH_INPUT_PATTERNS =
  /\b(search|filter|query|find|lookup|keyword)\b|tìm[-_ ]?kiếm|bộ[-_ ]?lọc/i;

const NON_LOGIN_BUTTON_PATTERNS =
  /\b(search|filter|find|clear|reset|cancel|close|delete|remove|copy|edit|back)\b|tìm[-_ ]?kiếm|lọc|hủy|đóng|xóa|quay[-_ ]?lại/i;

/** The field-name patterns, exported for unit tests. */
export const FIELD_PATTERNS = {
  username: USERNAME_PATTERNS,
  newPassword: NEW_PASSWORD_PATTERNS,
  confirmPassword: CONFIRM_PASSWORD_PATTERNS,
  loginContext: LOGIN_CONTEXT_PATTERNS,
  totp: TOTP_PATTERNS,
  nonTotp: NON_TOTP_INPUT_PATTERNS,
  submit: SUBMIT_PATTERNS,
  search: SEARCH_INPUT_PATTERNS,
  nonLoginButton: NON_LOGIN_BUTTON_PATTERNS,
} as const;

/**
 * Kiểm tra xem ô nhập liệu có phải là ô tìm kiếm hoặc bộ lọc không (tránh nhầm lẫn với username/TOTP).
 */
export function isSearchOrFilterInput(input: HTMLInputElement): boolean {
  const type = (input.type || "text").toLowerCase();
  const role = (input.getAttribute("role") || "").toLowerCase();
  if (type === "search" || role === "searchbox") {
    return true;
  }
  if (input.closest("[role='search'], form[role='search']") !== null) {
    return true;
  }
  const placeholder = (input.placeholder || "").trim();
  const signature = `${input.name} ${input.id} ${placeholder} ${input.className} ${input.getAttribute("aria-label") || ""}`;
  return SEARCH_INPUT_PATTERNS.test(signature);
}

/**
 * Lấy văn bản ngữ nghĩa của ô nhập liệu từ các thuộc tính định danh và `<label>` liên kết (không lấy `className` để tránh nhiễu CSS).
 */
function getInputSemanticSignature(input: HTMLInputElement): string {
  const placeholder = (input.placeholder || "").trim();
  const ariaLabel = input.getAttribute("aria-label") || "";
  const testId = input.getAttribute("data-testid") || "";
  const labelText = input.labels
    ? Array.from(input.labels)
        .map((lbl) => lbl.textContent?.trim() || "")
        .join(" ")
    : "";
  return `${input.name} ${input.id} ${placeholder} ${ariaLabel} ${testId} ${labelText}`;
}

/**
 * Kiểm tra xem ô nhập liệu có đặc tính hợp lệ của một trường mã OTP/2FA hay không.
 */
export function isPlausibleTotpInput(input: HTMLInputElement, semanticSignature: string): boolean {
  const type = (input.type || "text").toLowerCase();
  const autocomplete = (input.getAttribute("autocomplete") || "").toLowerCase();
  if (autocomplete === "one-time-code") {
    return true;
  }

  if (type !== "text" && type !== "tel" && type !== "number") {
    return false;
  }

  if (input.maxLength > 12) {
    return false;
  }

  if (input.value.trim().length > 12) {
    return false;
  }

  if (NON_TOTP_INPUT_PATTERNS.test(semanticSignature)) {
    return false;
  }

  return true;
}

/**
 * Kiểm tra phần tử nhập liệu có đang hiển thị trên giao diện hay không (tránh điền vào honey-pot hoặc field ẩn).
 */
export function isElementVisible(el: HTMLElement): boolean {
  if (!el.isConnected) {
    return false;
  }
  const style = window.getComputedStyle(el);
  if (
    style.display === "none" ||
    style.visibility === "hidden" ||
    Number.parseFloat(style.opacity || "1") <= 0
  ) {
    return false;
  }
  const rect = el.getBoundingClientRect();
  return rect.width > 0 && rect.height > 0;
}

/**
 * Kiểm tra ngữ cảnh biểu mẫu đăng nhập khi trang chưa hiển thị ô mật khẩu (ví dụ bước 1 của đăng nhập 2 bước).
 */
function hasLoginContext(input: HTMLInputElement, root: Document | Element): boolean {
  const scope = input.closest("form") || root;
  if (findProbableSubmitButton(scope) !== null) {
    return true;
  }
  const formEl = input.closest("form");
  const formText = formEl
    ? `${formEl.id} ${formEl.className} ${formEl.getAttribute("action") || ""} ${formEl.textContent?.slice(0, 240) || ""}`
    : "";
  const pageContext = `${document.title} ${window.location.pathname} ${formText}`;
  return LOGIN_CONTEXT_PATTERNS.test(pageContext);
}

/**
 * Tìm kiếm và phân loại các trường đăng nhập trên trang hiện tại.
 */
export function classifyDocumentFields(root: Document | Element = document): ClassifiedFormFields {
  const inputs = Array.from(root.querySelectorAll("input")) as HTMLInputElement[];
  let usernameInput: HTMLInputElement | null = null;
  let passwordInput: HTMLInputElement | null = null;
  let newPasswordInput: HTMLInputElement | null = null;
  let totpInput: HTMLInputElement | null = null;
  const totpCandidates: HTMLInputElement[] = [];

  for (const input of inputs) {
    if (input.disabled || input.readOnly || input.type === "hidden" || !isElementVisible(input)) {
      continue;
    }

    const type = (input.type || "text").toLowerCase();
    const autocomplete = (input.getAttribute("autocomplete") || "").toLowerCase();
    const inputmode = (input.getAttribute("inputmode") || "").toLowerCase();
    const placeholder = (input.placeholder || "").trim();
    const semanticSignature = getInputSemanticSignature(input);
    const signature = `${semanticSignature} ${input.className}`;

    if (type === "password") {
      if (!passwordInput || autocomplete === "current-password") {
        passwordInput = input;
      }
      if (
        !newPasswordInput &&
        !CONFIRM_PASSWORD_PATTERNS.test(signature) &&
        (autocomplete === "new-password" || NEW_PASSWORD_PATTERNS.test(signature))
      ) {
        newPasswordInput = input;
      }
      continue;
    }

    if (isSearchOrFilterInput(input)) {
      continue;
    }

    const isTotpCandidate =
      autocomplete === "one-time-code" ||
      (isPlausibleTotpInput(input, semanticSignature) &&
        (TOTP_PATTERNS.test(semanticSignature) ||
          /^x{6,8}$/i.test(placeholder) ||
          /^[•·*]{6,8}$/.test(placeholder) ||
          (input.maxLength === 6 && (type === "tel" || type === "number" || type === "text")) ||
          (inputmode === "numeric" && input.maxLength >= 6 && input.maxLength <= 8)));

    if (isTotpCandidate) {
      totpCandidates.push(input);
      if (!totpInput) {
        totpInput = input;
      }
      continue;
    }

    if (
      type === "email" ||
      autocomplete === "username" ||
      autocomplete === "email" ||
      (type === "text" && USERNAME_PATTERNS.test(signature))
    ) {
      if (!usernameInput) {
        usernameInput = input;
      }
    }
  }

  // Heuristic vị trí (Positional Form Heuristic):
  // Nếu đã tìm thấy passwordInput mà chưa nhận diện được usernameInput (ví dụ Jenkins j_username, Jira os_username, v.v.),
  // quét các ô input hiển thị khả dĩ nằm trong cùng <form> (hoặc toàn tài liệu) đứng ngay trước passwordInput.
  if (passwordInput && !usernameInput) {
    const scope = passwordInput.closest("form") || root;
    const candidates = Array.from(scope.querySelectorAll("input")).filter(
      (inp): inp is HTMLInputElement =>
        inp !== passwordInput &&
        !inp.disabled &&
        !inp.readOnly &&
        inp.type !== "hidden" &&
        inp.type !== "password" &&
        inp.type !== "submit" &&
        inp.type !== "button" &&
        inp.type !== "checkbox" &&
        inp.type !== "radio" &&
        !isSearchOrFilterInput(inp) &&
        isElementVisible(inp),
    );

    // Lấy candidate xuất hiện trước passwordInput trong DOM
    const priorCandidates = candidates.filter((inp) => {
      const position = inp.compareDocumentPosition(passwordInput!);
      return (position & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    });

    if (priorCandidates.length > 0) {
      usernameInput = priorCandidates[priorCandidates.length - 1];
    }
  }

  // Nếu không có ô mật khẩu trên trang, chỉ giữ usernameInput khi có tín hiệu rõ ràng (email / autocomplete / form đăng nhập)
  if (!passwordInput && usernameInput) {
    const uType = (usernameInput.type || "text").toLowerCase();
    const uAuto = (usernameInput.getAttribute("autocomplete") || "").toLowerCase();
    if (
      uType !== "email" &&
      uAuto !== "username" &&
      uAuto !== "email" &&
      !hasLoginContext(usernameInput, root)
    ) {
      usernameInput = null;
    }
  }

  const visibleTextInputs = inputs.filter(
    (inp) =>
      !inp.disabled &&
      !inp.readOnly &&
      inp.type !== "hidden" &&
      inp.type !== "submit" &&
      inp.type !== "button" &&
      inp.type !== "checkbox" &&
      inp.type !== "radio" &&
      !isSearchOrFilterInput(inp) &&
      isElementVisible(inp),
  );

  // Phát hiện nhóm ô OTP tách rời (Segmented OTP: 4-8 ô nhập 1 ký tự nằm cạnh nhau)
  let totpInputs: HTMLInputElement[] = [];
  if (totpCandidates.length >= 4 && totpCandidates.length <= 8) {
    totpInputs = totpCandidates;
  } else {
    const seed =
      totpInput ||
      (visibleTextInputs.length >= 4 && visibleTextInputs.length <= 8
        ? visibleTextInputs[0]
        : null);
    if (seed) {
      const container =
        seed.parentElement?.parentElement || seed.parentElement || seed.closest("form") || root;
      const group = visibleTextInputs.filter(
        (inp) => inp.type !== "password" && container.contains(inp),
      );
      const isSingleCharGroup =
        group.length >= 4 &&
        group.length <= 8 &&
        group.every((inp) => inp.maxLength === 1 || inp.getBoundingClientRect().width <= 72);
      if (isSingleCharGroup) {
        totpInputs = group;
        totpInput = group[0];
        if (usernameInput && group.includes(usernameInput)) {
          usernameInput = null;
        }
      }
    }
  }

  // Heuristic dự phòng: Nếu không tìm thấy totpInput nhưng trang/form là màn hình Two-Factor Authentication thực sự
  if (!totpInput && !passwordInput) {
    const otpLikeInputs = visibleTextInputs.filter((inp) => {
      const inpType = (inp.type || "text").toLowerCase();
      return inpType === "text" || inpType === "tel" || inpType === "number";
    });
    const candidateInput = otpLikeInputs.length === 1 ? otpLikeInputs[0] : null;
    const candidateSig = candidateInput ? getInputSemanticSignature(candidateInput) : "";
    const formContext = candidateInput?.closest("form")?.textContent?.slice(0, 600) || "";
    const routeAndTitle = `${document.title} ${window.location.pathname}`;
    const is2FaPage =
      TOTP_PAGE_STRONG_PATTERNS.test(routeAndTitle) || TOTP_PAGE_STRONG_PATTERNS.test(formContext);

    if (is2FaPage && candidateInput && isPlausibleTotpInput(candidateInput, candidateSig)) {
      totpInput = candidateInput;
      totpInputs = [totpInput];
      if (usernameInput === totpInput) {
        usernameInput = null;
      }
    } else if (is2FaPage && otpLikeInputs.length >= 4 && otpLikeInputs.length <= 8) {
      totpInputs = otpLikeInputs;
      totpInput = otpLikeInputs[0];
      if (usernameInput && totpInputs.includes(usernameInput)) {
        usernameInput = null;
      }
    }
  }

  if (totpInput && totpInputs.length === 0) {
    totpInputs = [totpInput];
  }

  return { usernameInput, passwordInput, newPasswordInput, totpInput, totpInputs };
}

/**
 * Kiểm tra xem một phần tử có phải là nút Submit / Đăng nhập khả dĩ không.
 */
export function isSubmitElement(el: Element | null): boolean {
  if (!el || !(el instanceof HTMLElement)) {
    return false;
  }

  if (el.closest("[role='search'], form[role='search']") !== null) {
    return false;
  }

  // Kiểm tra văn bản nội dung và các thuộc tính để loại trừ nút tìm kiếm / lọc / thao tác khác
  const text = (el.innerText || el.textContent || "").trim();
  const value = (el as HTMLInputElement).value || "";
  const ariaLabel = el.getAttribute("aria-label") || "";
  const title = el.getAttribute("title") || "";
  const idAndClass = `${el.id} ${el.className}`;
  const combined = `${text} ${value} ${ariaLabel} ${title} ${idAndClass}`;

  if (NON_LOGIN_BUTTON_PATTERNS.test(combined)) {
    return false;
  }

  // 1. Kiểm tra type="submit"
  const type = (el.getAttribute("type") || "").toLowerCase();
  if (type === "submit") {
    return true;
  }

  // 2. Thẻ button hoặc phần tử có role="button" hoặc class nút
  const tagName = el.tagName.toLowerCase();
  const role = (el.getAttribute("role") || "").toLowerCase();
  const isButtonLike =
    tagName === "button" ||
    role === "button" ||
    el.classList.contains("btn") ||
    el.classList.contains("button");

  if (!isButtonLike && tagName !== "input" && tagName !== "a") {
    return false;
  }

  // 3. Đối chiếu từ khóa đăng nhập
  return SUBMIT_PATTERNS.test(combined);
}

/**
 * Tìm kiếm nút submit khả dĩ nhất trên biểu mẫu hoặc tài liệu.
 */
export function findProbableSubmitButton(root: Document | Element = document): HTMLElement | null {
  const explicitSubmit = root.querySelector<HTMLElement>(
    'button[type="submit"], input[type="submit"]',
  );
  if (explicitSubmit && explicitSubmit.offsetParent !== null) {
    return explicitSubmit;
  }

  const candidates = Array.from(
    root.querySelectorAll<HTMLElement>(
      "button, [role='button'], input[type='button'], a.btn, a[role='button']",
    ),
  );
  for (const el of candidates) {
    if (el.offsetParent !== null && isSubmitElement(el)) {
      return el;
    }
  }

  return null;
}
