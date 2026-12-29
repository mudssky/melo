export interface ManifestVersionEntry {
  rel: string
  version: string
}

export interface VersionCheckResult {
  ok: boolean
  version: string | null
  entries: ManifestVersionEntry[]
  errors: string[]
}

export declare const MANIFEST_FILES: Array<{
  rel: string
  kind: 'cargo' | 'json'
}>
export declare function normalizeVersion(raw: string): string
export declare function readManifestVersions(
  rootDir: string,
): ManifestVersionEntry[]
export declare function checkVersions(
  rootDir: string,
  expectedTag?: string | null,
): VersionCheckResult
export declare function syncVersions(
  rootDir: string,
  nextRawVersion: string,
): string
