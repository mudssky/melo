/// <reference types="vite/client" />

interface ImportMetaEnv {
  /** Melo daemon base URL；空字符串表示走相对路径 / Vite proxy。 */
  readonly VITE_MELO_BASE_URL?: string
}

interface ImportMeta {
  readonly env: ImportMetaEnv
}

declare module '*.module.css' {
  const classes: Readonly<Record<string, string>>
  export default classes
}
