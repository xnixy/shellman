/* shellman-glass.sys.mjs
 *
 * Firefox now uses the unified non-island Glasshouse look without floating island cutouts,
 * so loading shellman_glass.dll for per-island cutouts is intentionally a clean no-op.
 * The file remains present for compatibility with install-manifest and Firefox profile state tracking.
 */

export function measure() {
  return [];
}

export function start() {}
