import assert from "node:assert/strict";
import test from "node:test";

import {
  FIELD_PATTERNS as P,
  isPlausibleTotpInput,
  isSearchOrFilterInput,
} from "../src/content/classifier.ts";

// Just enough of an <input> for the attribute-based checks.
function input(attrs = {}) {
  const { type = "text", name = "", id = "", placeholder = "", className = "", value = "" } = attrs;
  return {
    type,
    name,
    id,
    placeholder,
    className,
    value,
    maxLength: attrs.maxLength ?? -1,
    getAttribute: (k) => attrs[k] ?? null,
    closest: (sel) => (attrs.inSearchForm && sel.includes("search") ? {} : null),
  };
}

const matches = (re, list) => list.forEach((s) => assert.ok(re.test(s), `${re} should match "${s}"`));
const rejects = (re, list) => list.forEach((s) => assert.ok(!re.test(s), `${re} should not match "${s}"`));

test("username fields are recognised by common names", () => {
  matches(P.username, ["username", "email", "e-mail", "login_id", "j_username", "user id", "accountName"]);
  rejects(P.username, ["password", "firstname", "search"]);
});

test("new and confirm password fields, in English and Vietnamese", () => {
  matches(P.newPassword, ["new-password", "create_password", "Mật khẩu mới"]);
  matches(P.confirmPassword, ["confirm", "retype", "Xác nhận mật khẩu", "Nhập lại mật khẩu"]);
  rejects(P.newPassword, ["password", "current-password"]);
});

test("2FA code fields match, look-alike words do not", () => {
  matches(P.totp, ["otp", "totp", "2fa-code", "verification_code", "one-time", "pin", "authenticator", "xxxxxx"]);
  rejects(P.totp, ["option", "shipping", "description", "spinner", "topic"]);
  matches(P.nonTotp, ["title", "commit message", "first_name", "website"]);
});

test("login buttons and page context, in English and Vietnamese", () => {
  matches(P.submit, ["Sign in", "Log in", "Đăng nhập", "Tiếp tục", "Continue"]);
  matches(P.loginContext, ["/signin", "Đăng nhập tài khoản", "SSO"]);
  matches(P.nonLoginButton, ["Search", "Cancel", "Hủy", "Quay lại"]);
});

test("search and filter inputs are not treated as login fields", () => {
  assert.equal(isSearchOrFilterInput(input({ type: "search" })), true);
  assert.equal(isSearchOrFilterInput(input({ role: "searchbox" })), true);
  assert.equal(isSearchOrFilterInput(input({ inSearchForm: true })), true);
  assert.equal(isSearchOrFilterInput(input({ placeholder: "Tìm kiếm" })), true);
  assert.equal(isSearchOrFilterInput(input({ name: "q-filter" })), true);
  assert.equal(isSearchOrFilterInput(input({ name: "username" })), false);
});

test("a 2FA input must look like a short code field", () => {
  assert.equal(isPlausibleTotpInput(input({ autocomplete: "one-time-code", type: "password" }), ""), true);
  assert.equal(isPlausibleTotpInput(input({ type: "tel", maxLength: 6 }), "otp"), true);
  assert.equal(isPlausibleTotpInput(input({ type: "password" }), "otp"), false);
  assert.equal(isPlausibleTotpInput(input({ maxLength: 64 }), "otp"), false);
  assert.equal(isPlausibleTotpInput(input({ value: "a long value already typed" }), "otp"), false);
  assert.equal(isPlausibleTotpInput(input(), "pull request title"), false);
});
