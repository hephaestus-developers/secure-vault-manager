/**
 * @file extension/src/services/version.ts
 * @brief So sánh phiên bản tiện ích với ứng dụng desktop (định dạng `YYYY.MM.PATCH`).
 */

/**
 * Compares two versions part by part, numerically (`2026.9.0` < `2026.11.0`).
 * Returns a negative number if `a` is older, 0 if equal, positive if newer.
 * A missing part counts as 0, so `2026.11` equals `2026.11.0`; a pre-release
 * suffix (`-beta.1`) is ignored.
 */
export function compareVersions(a: string, b: string): number {
  const parts = (v: string) =>
    v
      .trim()
      .replace(/^v/i, "")
      .split(/[-+]/)[0]
      .split(".")
      .map((p) => Number.parseInt(p, 10) || 0);
  const pa = parts(a);
  const pb = parts(b);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return 0;
}

export type VersionMismatch = "extension-older" | "app-older" | null;

/** Which side should be updated, or null when they match or one is unknown. */
export function versionMismatch(extensionVersion: string, appVersion: string): VersionMismatch {
  if (!extensionVersion || !appVersion || extensionVersion === "0.0.0") return null;
  const cmp = compareVersions(extensionVersion, appVersion);
  if (cmp < 0) return "extension-older";
  if (cmp > 0) return "app-older";
  return null;
}
