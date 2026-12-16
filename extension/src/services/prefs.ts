/**
 * @file extension/src/services/prefs.ts
 * @brief Ngôn ngữ và giao diện (sáng/tối) của tiện ích, đồng bộ theo ứng dụng desktop.
 *
 * The desktop app reports its language and theme in every `get_vault_status`
 * reply. The background keeps the latest values in `storage.local`, where the
 * popup and the content scripts read them, so the extension always looks and
 * speaks like the app, from the first frame and while the app is closed.
 */

import { getChromeApi } from "./protocol";

export type Language = "vi" | "en";
export type Theme = "dark" | "light";

export interface UiPrefs {
  language: Language;
  theme: Theme;
}

const STORAGE_KEY = "svm_ui_prefs";

/** The desktop app's own defaults, used until it has reported anything. */
export const DEFAULT_PREFS: UiPrefs = { language: "vi", theme: "dark" };

let current: UiPrefs = { ...DEFAULT_PREFS };

export function currentPrefs(): UiPrefs {
  return current;
}

function normalize(raw: Partial<Record<keyof UiPrefs, unknown>> | undefined): UiPrefs {
  return {
    language: raw?.language === "en" ? "en" : raw?.language === "vi" ? "vi" : current.language,
    theme: raw?.theme === "light" ? "light" : raw?.theme === "dark" ? "dark" : current.theme,
  };
}

/** Loads the stored preferences (call once at startup, before rendering). */
export async function loadPrefs(): Promise<UiPrefs> {
  try {
    const res = await getChromeApi()?.storage?.local?.get(STORAGE_KEY);
    current = normalize(res?.[STORAGE_KEY]);
  } catch {
    // storage unavailable (tests): keep the defaults.
  }
  return current;
}

/** Calls `listener` whenever the app's language or theme changes. */
export function onPrefsChanged(listener: (prefs: UiPrefs) => void): void {
  getChromeApi()?.storage?.onChanged?.addListener(
    (changes: Record<string, { newValue?: unknown }>, area: string) => {
      if (area !== "local" || !changes[STORAGE_KEY]) return;
      current = normalize(changes[STORAGE_KEY].newValue as Partial<UiPrefs>);
      listener(current);
    },
  );
}

/**
 * Background only: records the language/theme from a `get_vault_status` reply.
 * Writes only on change, so the frequent status polls cost nothing.
 */
export async function rememberPrefsFromStatus(payload: unknown): Promise<void> {
  const raw = payload as Partial<Record<keyof UiPrefs, unknown>> | undefined;
  if (!raw || (raw.language === undefined && raw.theme === undefined)) return;
  const next = normalize(raw);
  if (next.language === current.language && next.theme === current.theme) return;
  current = next;
  try {
    await getChromeApi()?.storage?.local?.set({ [STORAGE_KEY]: next });
  } catch {
    // ignore
  }
}

/**
 * Makes a stylesheet written with `@media (prefers-color-scheme: light)` blocks
 * follow the app's theme instead of the operating system's: the blocks always
 * apply in the light theme and never in the dark one.
 */
export function themedCss(css: string, theme: Theme = current.theme): string {
  return css.replace(
    /@media\s*\(prefers-color-scheme:\s*light\)/g,
    theme === "light" ? "@media all" : "@media not all",
  );
}
