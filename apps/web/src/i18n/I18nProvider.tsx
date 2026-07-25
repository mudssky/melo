import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useMemo,
  useState,
} from 'react'

import en from './en.json'
import zhCN from './zh-CN.json'

/** 支持的界面语言。与 CLI locale 术语一致，但存储与解析独立。 */
export type AppLocale = 'zh-CN' | 'en'

/** 文案命名空间。 */
export type I18nNamespace = 'common' | 'player' | 'library' | 'settings'

/** localStorage 中 Web UI locale 键名。 */
export const LOCALE_STORAGE_KEY = 'melo.locale'

type Catalog = typeof en

const catalogs: Record<AppLocale, Catalog> = {
  en,
  'zh-CN': zhCN as Catalog,
}

type I18nContextValue = {
  /** 当前界面语言。 */
  locale: AppLocale
  /** 切换并持久化界面语言。 */
  setLocale: (locale: AppLocale) => void
  /**
   * 按 `namespace.key` 取文案；缺失时回退到 key 本身。
   *
   * @param key 形如 `settings.title` 或带命名空间前缀的路径
   * @returns 本地化字符串
   */
  t: (key: string) => string
}

const I18nContext = createContext<I18nContextValue | null>(null)

/**
 * 从 navigator.language 推断默认 locale。
 *
 * @param language `navigator.language` 风格字符串
 * @returns 归一化后的 AppLocale
 */
export function resolveDefaultLocale(language: string): AppLocale {
  const normalized = language.trim().toLowerCase()
  if (normalized === 'zh' || normalized.startsWith('zh-')) {
    return 'zh-CN'
  }
  return 'en'
}

/**
 * 读取 localStorage 中已保存的 locale。
 *
 * @returns 合法 locale，或 null
 */
export function getStoredLocale(): AppLocale | null {
  if (typeof localStorage === 'undefined') {
    return null
  }
  try {
    const raw = localStorage.getItem(LOCALE_STORAGE_KEY)
    if (raw === 'zh-CN' || raw === 'en') {
      return raw
    }
    return null
  } catch {
    return null
  }
}

/**
 * 将 locale 写入 localStorage。
 *
 * @param locale 目标语言
 */
export function setStoredLocale(locale: AppLocale): void {
  localStorage.setItem(LOCALE_STORAGE_KEY, locale)
}

/**
 * 在 catalog 中按点分路径取值。
 *
 * @param catalog 语言包
 * @param key 点分路径，如 `settings.title`
 * @returns 字符串文案；找不到时返回 null
 */
export function lookupMessage(catalog: Catalog, key: string): string | null {
  const parts = key.split('.')
  let cursor: unknown = catalog
  for (const part of parts) {
    if (cursor === null || typeof cursor !== 'object' || !(part in cursor)) {
      return null
    }
    cursor = (cursor as Record<string, unknown>)[part]
  }
  return typeof cursor === 'string' ? cursor : null
}

/**
 * 解析初始 locale：localStorage > navigator.language > en。
 *
 * @returns 初始 AppLocale
 */
function readInitialLocale(): AppLocale {
  const stored = getStoredLocale()
  if (stored) {
    return stored
  }
  if (
    typeof navigator !== 'undefined' &&
    typeof navigator.language === 'string'
  ) {
    return resolveDefaultLocale(navigator.language)
  }
  return 'en'
}

type I18nProviderProps = {
  /** 子树。 */
  children: ReactNode
  /** 测试可注入的初始 locale。 */
  initialLocale?: AppLocale
}

/**
 * 轻量 i18n Provider：自建 Context + JSON 目录，不引入 react-i18next。
 *
 * @param props Provider 参数
 * @returns Provider 节点
 */
export function I18nProvider({ children, initialLocale }: I18nProviderProps) {
  const [locale, setLocaleState] = useState<AppLocale>(
    () => initialLocale ?? readInitialLocale(),
  )

  const setLocale = useCallback((next: AppLocale) => {
    setLocaleState(next)
    try {
      setStoredLocale(next)
    } catch {
      // 持久化失败不阻断 UI 切换
    }
  }, [])

  const t = useCallback(
    (key: string): string => {
      const primary = lookupMessage(catalogs[locale], key)
      if (primary !== null) {
        return primary
      }
      const fallback = lookupMessage(catalogs.en, key)
      return fallback ?? key
    },
    [locale],
  )

  const value = useMemo(
    () => ({
      locale,
      setLocale,
      t,
    }),
    [locale, setLocale, t],
  )

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>
}

/**
 * 读取 i18n 上下文。
 *
 * @returns locale / setLocale / t
 * @throws 未包裹 I18nProvider 时抛错
 */
export function useI18n(): I18nContextValue {
  const ctx = useContext(I18nContext)
  if (!ctx) {
    throw new Error('useI18n must be used within I18nProvider')
  }
  return ctx
}

/**
 * 翻译 hook。可固定命名空间前缀。
 *
 * @param namespace 可选命名空间；传入后 `t('title')` 等价于 `t('settings.title')`
 * @returns 绑定命名空间的 t，以及 locale / setLocale
 */
export function useT(namespace?: I18nNamespace) {
  const { t, locale, setLocale } = useI18n()

  const scopedT = useCallback(
    (key: string): string => {
      if (!namespace) {
        return t(key)
      }
      if (key.startsWith(`${namespace}.`)) {
        return t(key)
      }
      return t(`${namespace}.${key}`)
    },
    [namespace, t],
  )

  return {
    t: scopedT,
    locale,
    setLocale,
  }
}
