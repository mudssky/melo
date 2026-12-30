export function parseDeployArgs(argv: string[]): {
  skipBuild: boolean
  target: string | null
  verifyUrl: string | null
}

export function resolveDeployTargetDir(
  cliTarget: string | null,
  env?: Record<string, string | undefined>,
): string

export function atomicSyncWebDist(
  sourceDir: string,
  targetDir: string,
): { targetDir: string; indexMtimeMs: number }
