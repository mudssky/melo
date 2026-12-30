import {
  ArrowLeft,
  Palette,
  RotateCcw,
  SlidersHorizontal,
  X,
} from 'lucide-react'
import { useState } from 'react'
import {
  DrawerShell,
  MotionTabIndicator,
} from '../../components/MotionPrimitives'
import { GlobalAppearanceTab } from './GlobalAppearanceTab'
import {
  getPlayerSkinPreset,
  type PlayerSkinId,
  usePlayerSkinStore,
} from './playerSkinStore'
import { SingleSkinDetailView } from './SingleSkinDetailView'
import { SkinGalleryTab } from './SkinGalleryTab'

interface PlayerSkinDrawerProps {
  open: boolean
  onClose: () => void
}

type TopTab = 'skins' | 'global'

/**
 * 沉浸播放页外观抽屉（顶部双 Tab + 全局默认 / 单皮肤按需覆写）：
 * - 顶部固定双 Tab：`皮肤`（纯净画廊，任意扩充皮肤数量不挤占通用设置）｜ `全局表现`（跨全皮肤共享默认歌词动效、模糊度与频谱）；
 * - 每款皮肤卡片右下角均提供小铅笔按钮进入二级「定制」页：可配置皮肤调整背景与版式，全部皮肤均支持对歌词动效、模糊度与频谱按需覆写或一键恢复跟随全局。
 */
export function PlayerSkinDrawer({ open, onClose }: PlayerSkinDrawerProps) {
  const skinId = usePlayerSkinStore((s) => s.skinId)
  const skinConfigs = usePlayerSkinStore((s) => s.skinConfigs)
  const setSkinId = usePlayerSkinStore((s) => s.setSkinId)
  const resetSkinConfig = usePlayerSkinStore((s) => s.resetSkinConfig)

  const [activeTab, setActiveTab] = useState<TopTab>('skins')
  const [editingSkinId, setEditingSkinId] = useState<PlayerSkinId | null>(null)

  const handleClose = () => {
    setEditingSkinId(null)
    onClose()
  }

  const editingSkin = editingSkinId ? getPlayerSkinPreset(editingSkinId) : null
  const editingConfig = editingSkinId
    ? (skinConfigs[editingSkinId] ??
      getPlayerSkinPreset(editingSkinId).defaultAppearance)
    : null

  return (
    <DrawerShell
      open={open}
      onClose={handleClose}
      ariaLabel="播放页换肤与外观设置"
      widthClassName="w-[400px] max-w-[94vw]"
    >
      {/* 顶栏：一级双 Tab 页 vs 二级单皮肤定制页 */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-3.5"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        {editingSkinId && editingSkin ? (
          <div className="flex min-w-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setEditingSkinId(null)}
              aria-label="返回皮肤画廊"
              className="melo-pressable inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-secondary)' }}
            >
              <ArrowLeft className="h-4 w-4" />
            </button>
            <div className="min-w-0">
              <h3 className="truncate text-sm font-semibold">
                定制 · {editingSkin.name}
              </h3>
              <p
                className="mt-0.5 truncate text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                仅对当前皮肤生效，未覆写项自动跟随全局
              </p>
            </div>
          </div>
        ) : (
          <div>
            <h3 className="text-sm font-semibold">播放页外观</h3>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              切换皮肤或调整全局歌词与频谱表现，实时预览
            </p>
          </div>
        )}

        <div className="flex shrink-0 items-center gap-1">
          {editingSkinId && (
            <button
              type="button"
              onClick={() => resetSkinConfig(editingSkinId)}
              title="恢复该皮肤默认外观并清除全部覆写"
              className="melo-pressable inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-muted)' }}
            >
              <RotateCcw className="h-3 w-3" />
              <span>重置</span>
            </button>
          )}
          <button
            type="button"
            onClick={handleClose}
            aria-label="关闭播放页换肤面板"
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 一级视图顶部固定双 Tab（皮肤画廊无论增长多少，都不会把全局表现挤到底部） */}
      {!editingSkinId && (
        <div
          className="shrink-0 border-b px-4 py-2.5"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div
            role="tablist"
            aria-label="播放页外观分区"
            className="grid grid-cols-2 gap-1 rounded-lg border p-0.5"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'skins'}
              onClick={() => setActiveTab('skins')}
              className="relative inline-flex h-8 items-center justify-center gap-1.5 rounded-md text-xs font-medium transition-colors"
              style={{
                color:
                  activeTab === 'skins'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              {activeTab === 'skins' && (
                <MotionTabIndicator
                  layoutId="player-skin-drawer-tab"
                  className="rounded-md"
                  style={{
                    background: 'var(--bg-surface)',
                    boxShadow: '0 1px 2px rgba(15, 23, 42, 0.08)',
                  }}
                />
              )}
              <Palette className="relative z-10 h-3.5 w-3.5" />
              <span className="relative z-10">皮肤</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'global'}
              onClick={() => setActiveTab('global')}
              className="relative inline-flex h-8 items-center justify-center gap-1.5 rounded-md text-xs font-medium transition-colors"
              style={{
                color:
                  activeTab === 'global'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              {activeTab === 'global' && (
                <MotionTabIndicator
                  layoutId="player-skin-drawer-tab"
                  className="rounded-md"
                  style={{
                    background: 'var(--bg-surface)',
                    boxShadow: '0 1px 2px rgba(15, 23, 42, 0.08)',
                  }}
                />
              )}
              <SlidersHorizontal className="relative z-10 h-3.5 w-3.5" />
              <span className="relative z-10">全局表现</span>
            </button>
          </div>
        </div>
      )}

      {/* 主体滚动区 */}
      <div className="flex-1 overflow-y-auto p-4">
        {/* 一级 Tab 1：纯净皮肤画廊 */}
        {!editingSkinId && activeTab === 'skins' && (
          <SkinGalleryTab
            skinId={skinId}
            skinConfigs={skinConfigs}
            onSelectSkin={setSkinId}
            onEditSkin={(targetSkinId) => {
              setSkinId(targetSkinId)
              setEditingSkinId(targetSkinId)
            }}
          />
        )}

        {/* 一级 Tab 2：全局默认表现（跨全部未覆写皮肤共享） */}
        {!editingSkinId && activeTab === 'global' && <GlobalAppearanceTab />}

        {/* 二级页：单皮肤专属定制（固有外观 + 按需覆写全局歌词/频谱） */}
        {editingSkinId && editingSkin && editingConfig && (
          <SingleSkinDetailView
            skinId={editingSkinId}
            skin={editingSkin}
            config={editingConfig}
          />
        )}
      </div>
    </DrawerShell>
  )
}
