import {
  Fingerprint,
  FolderPlus,
  FolderSync,
  Sparkles,
  Tag,
  X,
} from 'lucide-react'
import { m } from 'motion/react'
import { useEffect, useState } from 'react'
import {
  MOTION_DURATION,
  MOTION_EASE,
  ModalShell,
  MotionTabIndicator,
} from '../../components/MotionPrimitives'
import { BatchScrapePanel } from './BatchScrapePanel'
import { DuplicatesWorkspacePanel } from './DuplicatesWorkspacePanel'
import { LibraryRootsPanel } from './LibraryRootsPanel'
import { OrganizePathsPanel } from './OrganizePathsPanel'
import { TagDictionaryPanel } from './TagDictionaryPanel'

export type LibraryMaintenanceTab =
  'roots' | 'duplicates' | 'organize' | 'tags' | 'scrape'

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

  return (
    <ModalShell
      open={open}
      onClose={onClose}
      ariaLabel="曲库维护与跨格式查重"
      backdropAriaLabel="关闭曲库维护弹窗"
      zIndexClassName="z-50"
      panelClassName="flex max-h-[86vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
      panelStyle={{ background: 'var(--bg-canvas)' }}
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
            className="relative inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors"
            style={{
              color:
                activeTab === 'roots'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            {activeTab === 'roots' && (
              <MotionTabIndicator
                layoutId="maintenance-modal-tab"
                className="rounded-md"
                style={{ background: 'var(--accent-soft)' }}
              />
            )}
            <FolderPlus className="relative z-10 h-3.5 w-3.5" />
            <span className="relative z-10">目录与后台扫描</span>
          </button>
          <button
            type="button"
            aria-pressed={activeTab === 'duplicates'}
            onClick={() => setActiveTab('duplicates')}
            className="relative inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors"
            style={{
              color:
                activeTab === 'duplicates'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            {activeTab === 'duplicates' && (
              <MotionTabIndicator
                layoutId="maintenance-modal-tab"
                className="rounded-md"
                style={{ background: 'var(--accent-soft)' }}
              />
            )}
            <Fingerprint className="relative z-10 h-3.5 w-3.5" />
            <span className="relative z-10">声学指纹与跨格式查重</span>
          </button>
          <button
            type="button"
            aria-pressed={activeTab === 'organize'}
            onClick={() => setActiveTab('organize')}
            className="relative inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors"
            style={{
              color:
                activeTab === 'organize'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            {activeTab === 'organize' && (
              <MotionTabIndicator
                layoutId="maintenance-modal-tab"
                className="rounded-md"
                style={{ background: 'var(--accent-soft)' }}
              />
            )}
            <FolderSync className="relative z-10 h-3.5 w-3.5" />
            <span className="relative z-10">路径整理</span>
          </button>
          <button
            type="button"
            aria-pressed={activeTab === 'tags'}
            onClick={() => setActiveTab('tags')}
            className="relative inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors"
            style={{
              color:
                activeTab === 'tags'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            {activeTab === 'tags' && (
              <MotionTabIndicator
                layoutId="maintenance-modal-tab"
                className="rounded-md"
                style={{ background: 'var(--accent-soft)' }}
              />
            )}
            <Tag className="relative z-10 h-3.5 w-3.5" />
            <span className="relative z-10">标签词典</span>
          </button>
          <button
            type="button"
            aria-pressed={activeTab === 'scrape'}
            onClick={() => setActiveTab('scrape')}
            className="relative inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors"
            style={{
              color:
                activeTab === 'scrape'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            {activeTab === 'scrape' && (
              <MotionTabIndicator
                layoutId="maintenance-modal-tab"
                className="rounded-md"
                style={{ background: 'var(--accent-soft)' }}
              />
            )}
            <Sparkles className="relative z-10 h-3.5 w-3.5" />
            <span className="relative z-10">在线补全</span>
          </button>
        </fieldset>

        <button
          type="button"
          onClick={onClose}
          aria-label="关闭窗口"
          className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-md border transition hover:bg-[var(--bg-hover)]"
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
        <m.div
          key={activeTab}
          initial={{ opacity: 0, y: 6 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: MOTION_DURATION.fast, ease: MOTION_EASE }}
        >
          {activeTab === 'roots' ? (
            <LibraryRootsPanel onNotify={onNotify} />
          ) : activeTab === 'duplicates' ? (
            <DuplicatesWorkspacePanel
              compact
              onNotify={onNotify}
              onOpenRootsTab={() => setActiveTab('roots')}
            />
          ) : activeTab === 'organize' ? (
            <OrganizePathsPanel
              onNotify={onNotify}
              onOpenRootsTab={() => setActiveTab('roots')}
            />
          ) : activeTab === 'tags' ? (
            <TagDictionaryPanel onNotify={onNotify} />
          ) : (
            <BatchScrapePanel onNotify={onNotify} />
          )}
        </m.div>
      </div>
    </ModalShell>
  )
}
