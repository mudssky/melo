import { Fingerprint, FolderPlus, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { DuplicatesWorkspacePanel } from './DuplicatesWorkspacePanel'
import { LibraryRootsPanel } from './LibraryRootsPanel'

export type LibraryMaintenanceTab = 'roots' | 'duplicates'

interface LibraryMaintenanceModalProps {
  open: boolean
  initialTab?: LibraryMaintenanceTab
  onClose: () => void
  onNotify: (msg: string) => void
}

/**
 * 曲库维护居中模态弹窗（消除曲目列表内联展开导致的布局位移）：
 * - 双标签页统一收纳「目录与扫描」与「声学指纹与查重」；
 * - 支持 Esc 键与遮罩点击关闭，后台扫描/指纹计算在关闭后仍持续运行。
 *
 * # 参数
 * - `open`：是否展示弹窗
 * - `initialTab`：打开时默认激活的标签页（`'roots'` 或 `'duplicates'`）
 * - `onClose`：关闭弹窗回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function LibraryMaintenanceModal({
  open,
  initialTab = 'roots',
  onClose,
  onNotify,
}: LibraryMaintenanceModalProps) {
  const [activeTab, setActiveTab] = useState<LibraryMaintenanceTab>(initialTab)

  useEffect(() => {
    if (open) {
      setActiveTab(initialTab)
    }
  }, [open, initialTab])

  useEffect(() => {
    if (!open) return
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        onClose()
      }
    }
    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [open, onClose])

  if (!open) return null

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-label="曲库维护与跨格式查重"
      className="fixed inset-0 z-50 flex items-center justify-center p-4"
    >
      {/* 半透明毛玻璃遮罩（按钮语义，满足无障碍规范） */}
      <button
        type="button"
        aria-label="关闭曲库维护弹窗"
        onClick={onClose}
        className="fixed inset-0 cursor-default bg-black/45 backdrop-blur-[2px]"
      />

      {/* 居中宽卡片主体 */}
      <div
        className="relative z-10 flex max-h-[86vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
        style={{
          background: 'var(--bg-canvas)',
          borderColor: 'var(--border-strong)',
        }}
      >
        {/* 顶栏双 Tab 切换与关闭按钮 */}
        <div
          className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b px-5 py-3"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <fieldset
            aria-label="曲库维护功能页签"
            className="inline-flex items-center rounded-lg border p-0.5"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <button
              type="button"
              aria-pressed={activeTab === 'roots'}
              onClick={() => setActiveTab('roots')}
              className="inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition"
              style={{
                background:
                  activeTab === 'roots' ? 'var(--accent-soft)' : 'transparent',
                color:
                  activeTab === 'roots'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <FolderPlus className="h-3.5 w-3.5" />
              <span>目录与后台扫描</span>
            </button>
            <button
              type="button"
              aria-pressed={activeTab === 'duplicates'}
              onClick={() => setActiveTab('duplicates')}
              className="inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition"
              style={{
                background:
                  activeTab === 'duplicates'
                    ? 'var(--accent-soft)'
                    : 'transparent',
                color:
                  activeTab === 'duplicates'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <Fingerprint className="h-3.5 w-3.5" />
              <span>声学指纹与跨格式查重</span>
            </button>
          </fieldset>

          <button
            type="button"
            onClick={onClose}
            aria-label="关闭窗口"
            className="inline-flex h-8 w-8 items-center justify-center rounded-md border transition hover:bg-[var(--bg-hover)]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* 内部滚动内容区 */}
        <div className="flex-1 overflow-y-auto p-5">
          {activeTab === 'roots' ? (
            <LibraryRootsPanel onNotify={onNotify} />
          ) : (
            <DuplicatesWorkspacePanel
              compact
              onNotify={onNotify}
              onOpenRootsTab={() => setActiveTab('roots')}
            />
          )}
        </div>
      </div>
    </div>
  )
}
