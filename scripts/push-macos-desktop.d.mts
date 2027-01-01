export const DEFAULT_REMOTE_DIR: string
export const DEFAULT_APP_DIR: string
export const DEFAULT_SIDECAR_PROFILE: 'release-fast'
export const RSYNC_EXCLUDES: readonly string[]

export interface PushMacOptions {
  help: boolean
  buildHost: string
  targetHost: string
  remoteDir: string
  appDir: string
  profile: 'release-fast' | 'release'
  skipSidecar: boolean
  noRestart: boolean
  dryRun: boolean
}

export interface PushMacTransferPlan {
  sourceCmd: string
  targetCmd: string
}

export interface PushMacPlan {
  sameHost: boolean
  ensureDirCmd: string
  rsyncArgs: string[]
  remoteBuildCmd: string
  transfer: PushMacTransferPlan | null
}

export function shellQuote(value: string): string
export function toRemoteShellPath(remotePath: string): string
export function parsePushMacArgs(
  argv: string[],
  env?: NodeJS.ProcessEnv,
): PushMacOptions
export function buildPushMacPlan(
  options: PushMacOptions,
  repoRoot: string,
): PushMacPlan
