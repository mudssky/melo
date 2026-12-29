export declare function parseSha256Sums(raw: string): Record<string, string>

export declare function renderHomebrewFormula(opts: {
  version: string
  repo: string
  sums: Record<string, string>
}): string

export declare function renderHomebrewCask(opts: {
  version: string
  repo: string
  sums: Record<string, string>
}): string

export declare function renderScoopManifest(opts: {
  version: string
  repo: string
  sums: Record<string, string>
}): string

export declare function generatePackageManifests(opts: {
  version: string
  repo?: string
  sums: Record<string, string>
  outDir: string
}): string[]
