import { type RefObject, useEffect, useState } from 'react'

/**
 * 延迟挂载开关 Hook：首次打开前返回 `false` 减轻首屏负担，一旦打开过即常驻 `true` 以保留关闭退场动效。
 *
 * # 参数
 * - `open`：目标弹层或抽屉当前是否打开
 *
 * # 返回值
 * - `boolean`：是否已达到首次挂载条件
 */
export function useHasMounted(open: boolean): boolean {
  const [mounted, setMounted] = useState(open)
  useEffect(() => {
    if (open) setMounted(true)
  }, [open])
  return mounted
}

/**
 * 监听滚动容器内容区净宽（扣除左右 padding），供专辑墙、艺人墙、歌单墙虚拟网格实时计算列数。
 *
 * # 参数
 * - `ref`：容器 DOM 引用
 * - `initialWidth`：首次测量前的回退宽度（默认 `960`）
 *
 * # 返回值
 * - `number`：实时容器内部净宽（px）
 */
export function useContainerInnerWidth(
  ref: RefObject<HTMLElement | null>,
  enabled = true,
  initialWidth = 960,
  minWidth = 260,
): number {
  const [width, setWidth] = useState(initialWidth)

  useEffect(() => {
    if (!enabled) return
    const el = ref.current
    if (!el) return
    const measure = () => {
      const style = window.getComputedStyle(el)
      const padLeft = Number.parseFloat(style.paddingLeft || '0') || 0
      const padRight = Number.parseFloat(style.paddingRight || '0') || 0
      const next = Math.max(
        minWidth,
        Math.floor(el.clientWidth - padLeft - padRight),
      )
      if (next > 0) setWidth(next)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    return () => observer.disconnect()
  }, [ref, enabled, minWidth])

  return width
}
