import { Search, X } from 'lucide-react'
import {
  type ChangeEvent,
  type KeyboardEvent,
  useEffect,
  useId,
  useRef,
  useState,
} from 'react'

import styles from './SearchField.module.css'

/** localStorage 中最近搜索的 key。 */
export const SEARCH_HISTORY_KEY = 'melo.library.searchHistory'

/** 默认 debounce 间隔（ms）。 */
export const SEARCH_DEBOUNCE_MS = 300

/** 最近搜索最多保留条数。 */
const MAX_HISTORY = 8

export type SearchFieldProps = {
  /** 受控初始值（仅挂载时同步一次）。 */
  defaultValue?: string
  /** 外部受控值；提供时优先展示。 */
  value?: string
  /** debounce 后的提交回调。 */
  onSearch: (query: string) => void
  /** 占位文案。 */
  placeholder?: string
  /** 输入框 label。 */
  label?: string
  /** 是否展示最近搜索。 */
  showHistory?: boolean
  /** debounce 毫秒数。 */
  debounceMs?: number
}

/**
 * 读取最近搜索历史。
 *
 * @returns 历史字符串数组
 */
export function readSearchHistory(): string[] {
  try {
    const raw = localStorage.getItem(SEARCH_HISTORY_KEY)
    if (!raw) {
      return []
    }
    const parsed = JSON.parse(raw) as unknown
    if (!Array.isArray(parsed)) {
      return []
    }
    return parsed.filter((item): item is string => typeof item === 'string')
  } catch {
    return []
  }
}

/**
 * 写入最近搜索（去重、截断）。
 *
 * @param query 新 query
 * @returns 更新后的历史
 */
export function pushSearchHistory(query: string): string[] {
  const trimmed = query.trim()
  if (!trimmed) {
    return readSearchHistory()
  }
  const next = [
    trimmed,
    ...readSearchHistory().filter((item) => item !== trimmed),
  ].slice(0, MAX_HISTORY)
  localStorage.setItem(SEARCH_HISTORY_KEY, JSON.stringify(next))
  return next
}

/**
 * 搜索输入框：300ms debounce + 可选最近 query 历史。
 *
 * @param props 组件属性
 * @returns 搜索字段节点
 */
export function SearchField({
  defaultValue = '',
  value,
  onSearch,
  placeholder = '搜索标题、艺术家…（SmartQuery）',
  label = '搜索媒体库',
  showHistory = true,
  debounceMs = SEARCH_DEBOUNCE_MS,
}: SearchFieldProps) {
  const inputId = useId()
  const [draft, setDraft] = useState(value ?? defaultValue)
  const [history, setHistory] = useState<string[]>(() =>
    showHistory ? readSearchHistory() : [],
  )
  const onSearchRef = useRef(onSearch)
  onSearchRef.current = onSearch

  // 外部 value 变化时同步草稿（如路由 q 参数）
  useEffect(() => {
    if (value !== undefined) {
      setDraft(value)
    }
  }, [value])

  // debounce 后提交
  useEffect(() => {
    const handle = window.setTimeout(() => {
      onSearchRef.current(draft)
    }, debounceMs)
    return () => window.clearTimeout(handle)
  }, [draft, debounceMs])

  return (
    <div className={styles.root} data-testid="search-field">
      <label className={styles.label} htmlFor={inputId}>
        {label}
      </label>
      <div className={styles.control}>
        <Search className={styles.icon} size={18} aria-hidden />
        <input
          id={inputId}
          className={styles.input}
          type="search"
          value={draft}
          onChange={(event: ChangeEvent<HTMLInputElement>) => {
            setDraft(event.target.value)
          }}
          onKeyDown={(event: KeyboardEvent<HTMLInputElement>) => {
            if (event.key !== 'Enter') {
              return
            }
            event.preventDefault()
            const next = draft.trim()
            onSearchRef.current(next)
            if (showHistory && next) {
              setHistory(pushSearchHistory(next))
            }
          }}
          placeholder={placeholder}
          autoComplete="off"
          spellCheck={false}
          aria-describedby={showHistory ? `${inputId}-hint` : undefined}
          data-testid="search-input"
        />
        {draft ? (
          <button
            type="button"
            className={styles.clear}
            onClick={() => {
              setDraft('')
              onSearchRef.current('')
            }}
            aria-label="清空搜索"
            data-testid="search-clear"
          >
            <X size={16} aria-hidden />
          </button>
        ) : null}
      </div>
      {showHistory ? (
        <span id={`${inputId}-hint`} className="sr-only">
          输入后约 {debounceMs}ms 自动搜索，回车可立即搜索
        </span>
      ) : null}
      {showHistory && history.length > 0 ? (
        <ul className={styles.history} aria-label="最近搜索">
          {history.map((item) => (
            <li key={item}>
              <button
                type="button"
                className={styles.historyBtn}
                onClick={() => {
                  setDraft(item)
                  onSearchRef.current(item)
                  if (showHistory) {
                    setHistory(pushSearchHistory(item))
                  }
                }}
              >
                {item}
              </button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  )
}
