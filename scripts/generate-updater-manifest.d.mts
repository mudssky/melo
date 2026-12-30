export interface UpdaterPlatformEntry {
  signature: string
  url: string
}

export interface UpdaterManifest {
  version: string
  notes: string
  pub_date: string
  platforms: Record<string, UpdaterPlatformEntry>
}

export function detectUpdaterPlatformKeys(
  relativePath: string,
  assetName: string,
): string[]

export function buildUpdaterManifest(options: {
  version: string
  repo?: string
  artifactsDir: string
  notes?: string
  pubDate?: string
}): UpdaterManifest

export function writeUpdaterManifest(options: {
  version: string
  repo?: string
  artifactsDir: string
  outFile: string
  notes?: string
  pubDate?: string
}): UpdaterManifest
