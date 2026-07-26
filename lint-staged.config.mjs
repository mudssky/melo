/**
 * lint-staged 显式忽略的目录（相对仓库根）。
 * 平台配置、缓存、工具与生成目录，与业务代码无关；增删只改本列表。
 *
 * @type {readonly string[]}
 */
export const ignoredDirectories = [
  'node_modules',
  'target',
  'bin',
  'local',
  '.pi',
  '.claude',
  '.codex',
  '.trellis',
  '.zcode',
  '.husky',
  '.agents',
  '.omp',
  '.vscode',
  '.cargo',
  '.rumdl_cache',
  '.superpowers',
]

/**
 * 显式忽略的路径片段（POSIX）。默认空；项目可覆盖，例如 '/static/assets/'。
 *
 * @type {readonly string[]}
 */
export const ignoredPathFragments = [
  // OpenAPI 产物由 docs:api 生成，不参与 staged 格式化
  'docs/openapi/',
]

/**
 * 显式忽略的文件名。默认空；项目可覆盖，例如 'next-env.d.ts'。
 *
 * @type {readonly string[]}
 */
export const ignoredFileNames = [
  // 技能文档由 rumdl 全局 exclude；staged 侧再挡一次
  'SKILL.md',
]

/**
 * 将路径规范化为 POSIX 风格，便于跨平台匹配。
 *
 * @param {string} file 文件路径（绝对或相对）
 * @returns {string} 使用 `/` 分隔的路径
 */
export function normalizePath(file) {
  return file.replaceAll('\\', '/')
}

/**
 * 判断暂存文件是否应被忽略。
 *
 * @param {string} file 暂存文件路径
 * @param {{
 *   directories?: readonly string[]
 *   pathFragments?: readonly string[]
 *   fileNames?: readonly string[]
 * }} [options] 可选覆盖默认列表
 * @returns {boolean} 应忽略时为 true
 */
export function isIgnoredPath(file, options = {}) {
  const directories = options.directories ?? ignoredDirectories
  const pathFragments = options.pathFragments ?? ignoredPathFragments
  const fileNames = options.fileNames ?? ignoredFileNames
  const normalized = normalizePath(file)

  if (
    directories.some((dir) => {
      const name = dir.replace(/\/+$/, '')
      return (
        normalized === name ||
        normalized.startsWith(`${name}/`) ||
        normalized.includes(`/${name}/`)
      )
    })
  ) {
    return true
  }

  if (pathFragments.some((fragment) => normalized.includes(fragment))) {
    return true
  }

  if (
    fileNames.some(
      (name) => normalized === name || normalized.endsWith(`/${name}`),
    )
  ) {
    return true
  }

  return false
}

/**
 * 过滤掉配置中忽略的文件。
 *
 * @param {readonly string[]} files 暂存文件路径列表
 * @param {Parameters<typeof isIgnoredPath>[1]} [options] 可选覆盖默认列表
 * @returns {string[]} 需要实际处理的文件
 */
export function filterLintStagedFiles(files, options) {
  return files.filter((file) => !isIgnoredPath(file, options))
}

/**
 * 为匹配的 JS/TS/JSON/CSS 暂存文件生成 Biome 命令。
 *
 * @param {string[]} files 暂存文件的绝对路径
 * @returns {string[]} Biome 命令；无有效文件时返回空数组
 */
export function createBiomeCheckCommands(files) {
  const targets = filterLintStagedFiles(files)
  if (targets.length === 0) {
    return []
  }

  return [
    `biome check --write --no-errors-on-unmatched ${targets
      .map((file) => JSON.stringify(file))
      .join(' ')}`,
  ]
}

/**
 * 为暂存 Markdown 生成 rumdl 格式化命令。
 *
 * @param {string[]} files 暂存 Markdown 路径
 * @returns {string[]} rumdl 命令；无文件时返回空数组
 */
export function createMarkdownCommands(files) {
  const targets = filterLintStagedFiles(files)
  if (targets.length === 0) {
    return []
  }

  return [`rumdl fmt ${targets.map((file) => JSON.stringify(file)).join(' ')}`]
}

/**
 * 为暂存 Rust 源文件生成 rustfmt 命令（仅 staged，不跑全仓 clippy）。
 *
 * @param {string[]} files 暂存文件路径
 * @returns {string[]} rustfmt 命令；无有效 .rs 时返回空数组
 */
export function createRustfmtCommands(files) {
  const targets = filterLintStagedFiles(files).filter((file) =>
    normalizePath(file).endsWith('.rs'),
  )
  if (targets.length === 0) {
    return []
  }

  return [
    `rustfmt --edition 2024 ${targets
      .map((file) => JSON.stringify(file))
      .join(' ')}`,
  ]
}

export default {
  '*.{js,jsx,ts,tsx,mjs,cjs,json,jsonc,css}': createBiomeCheckCommands,
  '*.md': createMarkdownCommands,
  '*.rs': createRustfmtCommands,
}
