/**
 * 浏览器实验性 API 与 Tauri 运行时注入属性的类型扩展，消除业务源码中分散的 `window as unknown as` 断言。
 */
export interface DocumentPictureInPictureApi {
  requestWindow: (options?: {
    width?: number
    height?: number
  }) => Promise<Window>
}

export interface BrowserLocalFontFace {
  family?: string
}

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown
    webkitAudioContext?: typeof AudioContext
    documentPictureInPicture?: DocumentPictureInPictureApi
    queryLocalFonts?: () => Promise<BrowserLocalFontFace[]>
  }
}
