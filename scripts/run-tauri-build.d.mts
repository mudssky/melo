export const OPTIONAL_TAURI_SIGNING_ENV_KEYS: readonly string[]

export function sanitizeTauriSigningEnv(
  rawEnv: NodeJS.ProcessEnv,
  platform?: NodeJS.Platform,
): NodeJS.ProcessEnv
