import { useVirtualizer } from '@tanstack/react-virtual'
import {
  type CSSProperties,
  type ReactElement,
  type ReactNode,
  useEffect,
  useRef,
} from 'react'

import styles from './VirtualList.module.css'

/** 超过该数量启用虚拟滚动。 */
export const VIRTUAL_LIST_THRESHOLD = 50

export type VirtualListProps<T> = {
  /** 列表数据。 */
  items: T[]
  /** 估算行高（px）。 */
  estimateSize?: number
  /** 可视区高度（px）。 */
  height?: number
  /** 额外 overscan 行数。 */
  overscan?: number
  /** 行 key。 */
  getItemKey: (item: T, index: number) => string | number
  /** 渲染单行。 */
  renderItem: (item: T, index: number) => ReactNode
  /** 无障碍列表标签。 */
  ariaLabel?: string
  /** 触底加载更多。 */
  onEndReached?: () => void
  /** 是否还有更多。 */
  hasMore?: boolean
  /** 自定义 className。 */
  className?: string
}

/**
 * 虚拟化列表：>50 行走 @tanstack/react-virtual，短列表直接渲染。
 *
 * @typeParam T 行数据类型
 * @param props 组件属性
 * @returns 列表节点
 */
export function VirtualList<T>({
  items,
  estimateSize = 64,
  height = 480,
  overscan = 8,
  getItemKey,
  renderItem,
  ariaLabel = '列表',
  onEndReached,
  hasMore = false,
  className,
}: VirtualListProps<T>): ReactElement {
  const useVirtual = items.length > VIRTUAL_LIST_THRESHOLD
  const rootClassName = [styles.root, className]
    .filter(
      (part): part is string => typeof part === 'string' && part.length > 0,
    )
    .join(' ')

  if (!useVirtual) {
    return (
      <ul
        className={rootClassName}
        style={{ maxHeight: height, overflow: 'auto' } satisfies CSSProperties}
        data-testid="virtual-list"
        data-virtualized="false"
        aria-label={ariaLabel}
      >
        {items.map((item, index) => (
          <li key={getItemKey(item, index)} data-index={index}>
            {renderItem(item, index)}
          </li>
        ))}
        {hasMore && onEndReached ? (
          <li>
            <button
              type="button"
              data-testid="virtual-list-load-more"
              onClick={onEndReached}
              style={{
                width: '100%',
                minHeight: 44,
                border: 0,
                background: 'transparent',
                color: 'inherit',
                cursor: 'pointer',
              }}
            >
              加载更多
            </button>
          </li>
        ) : null}
      </ul>
    )
  }

  return (
    <VirtualizedBody
      items={items}
      estimateSize={estimateSize}
      height={height}
      overscan={overscan}
      getItemKey={getItemKey}
      renderItem={renderItem}
      ariaLabel={ariaLabel}
      onEndReached={onEndReached}
      hasMore={hasMore}
      className={rootClassName}
    />
  )
}

type VirtualizedBodyProps<T> = Required<
  Pick<
    VirtualListProps<T>,
    | 'items'
    | 'estimateSize'
    | 'height'
    | 'overscan'
    | 'getItemKey'
    | 'renderItem'
    | 'ariaLabel'
    | 'hasMore'
  >
> & {
  /** 触底加载更多。 */
  onEndReached?: (() => void) | undefined
  /** 根 className。 */
  className: string
}

/**
 * 真正启用虚拟滚动的内部实现。
 *
 * @typeParam T 行数据类型
 * @param props 组件属性
 * @returns 虚拟列表节点
 */
function VirtualizedBody<T>({
  items,
  estimateSize,
  height,
  overscan,
  getItemKey,
  renderItem,
  ariaLabel,
  onEndReached,
  hasMore,
  className,
}: VirtualizedBodyProps<T>): ReactElement {
  const parentRef = useRef<HTMLUListElement | null>(null)
  const endReachedLock = useRef(false)

  const virtualizer = useVirtualizer({
    count: items.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => estimateSize,
    overscan,
    getItemKey: (index) => {
      const item = items[index]
      if (item === undefined) {
        return index
      }
      return getItemKey(item, index)
    },
  })

  const virtualItems = virtualizer.getVirtualItems()
  const lastItem = virtualItems[virtualItems.length - 1]
  const nearEnd =
    lastItem != null && lastItem.index >= Math.max(0, items.length - 5)

  useEffect(() => {
    if (!hasMore || !onEndReached || !nearEnd) {
      endReachedLock.current = false
      return
    }
    if (endReachedLock.current) {
      return
    }
    endReachedLock.current = true
    onEndReached()
  }, [hasMore, nearEnd, onEndReached])

  return (
    <ul
      ref={parentRef}
      className={className}
      style={{ height } satisfies CSSProperties}
      data-testid="virtual-list"
      data-virtualized="true"
      aria-label={ariaLabel}
    >
      <li
        className={styles.inner}
        style={{
          height: virtualizer.getTotalSize(),
          listStyle: 'none',
          margin: 0,
          padding: 0,
        }}
        aria-hidden={false}
      >
        <ul
          style={{
            position: 'relative',
            height: virtualizer.getTotalSize(),
            margin: 0,
            padding: 0,
            listStyle: 'none',
          }}
        >
          {virtualItems.map((virtualRow) => {
            const item = items[virtualRow.index]
            if (item === undefined) {
              return null
            }
            return (
              <li
                key={virtualRow.key}
                className={styles.row}
                data-index={virtualRow.index}
                ref={virtualizer.measureElement}
                style={{
                  height: virtualRow.size,
                  transform: `translateY(${virtualRow.start}px)`,
                }}
              >
                {renderItem(item, virtualRow.index)}
              </li>
            )
          })}
        </ul>
      </li>
    </ul>
  )
}
