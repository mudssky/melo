import { Check, Pencil } from 'lucide-react'
import { SkinMiniStage } from './PlayerSkinPreviews'
import {
  countSkinOverrides,
  PLAYER_SKINS,
  type PlayerSkinId,
  type SkinAppearanceMap,
} from './playerSkinStore'

export interface SkinGalleryTabProps {
  skinId: PlayerSkinId
  skinConfigs: SkinAppearanceMap
  onSelectSkin: (skinId: PlayerSkinId) => void
  onEditSkin: (skinId: PlayerSkinId) => void
}

/** 一级 Tab 1：纯净皮肤画廊（支持切换激活皮肤与进入单皮肤专属定制页）。 */
export function SkinGalleryTab({
  skinId,
  skinConfigs,
  onSelectSkin,
  onEditSkin,
}: SkinGalleryTabProps) {
  return (
    <div className="grid grid-cols-2 gap-3">
      {PLAYER_SKINS.map((skin) => {
        const selected = skin.id === skinId
        const savedConfig = skinConfigs[skin.id] ?? skin.defaultAppearance
        const overrideCount = countSkinOverrides(savedConfig)
        const isDarkPreview =
          !skin.configurable || savedConfig.bgTone === 'dark'
        const previewBg =
          skin.configurable && savedConfig.bgTone === 'dark'
            ? 'linear-gradient(135deg, #101d35 0%, #261938 55%, #0e131b 100%)'
            : skin.previewGradient

        return (
          <div
            key={skin.id}
            className="melo-card-lift group relative flex flex-col overflow-hidden rounded-xl border"
            style={{
              borderColor: selected
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
              background: 'var(--bg-surface)',
            }}
          >
            <button
              type="button"
              onClick={() => onSelectSkin(skin.id)}
              aria-pressed={selected}
              className="flex flex-1 flex-col text-left outline-none"
            >
              <div
                className="relative h-24 w-full overflow-hidden"
                style={{ background: previewBg }}
              >
                <SkinMiniStage skinId={skin.id} darkBg={isDarkPreview} />

                {overrideCount > 0 && (
                  <span
                    className="absolute top-2 left-2 rounded-full px-1.5 py-0.5 text-[9.5px] font-medium backdrop-blur-sm"
                    style={{
                      background: isDarkPreview
                        ? 'rgba(15, 23, 42, 0.72)'
                        : 'rgba(255, 255, 255, 0.85)',
                      color: 'var(--accent-primary)',
                    }}
                  >
                    专属 · {overrideCount}
                  </span>
                )}

                {selected && (
                  <span
                    className="absolute top-2 right-2 flex h-5 w-5 items-center justify-center rounded-full text-white shadow-sm"
                    style={{ background: 'var(--accent-primary)' }}
                  >
                    <Check className="h-3 w-3" />
                  </span>
                )}
              </div>

              <div className="p-2.5">
                <div className="flex items-center justify-between gap-1">
                  <span className="truncate text-xs font-semibold">
                    {skin.name}
                  </span>
                  {skin.configurable && (
                    <span
                      className="shrink-0 text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {savedConfig.bgTone === 'dark' ? '深色' : '浅色'}
                    </span>
                  )}
                </div>
                <div
                  className="mt-0.5 line-clamp-2 text-[10.5px] leading-relaxed"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {skin.tagline}
                </div>
              </div>
            </button>

            {/* 全部皮肤统一在预览区右下角提供小铅笔定制按钮 */}
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation()
                onEditSkin(skin.id)
              }}
              title={`定制「${skin.name}」外观与专属覆写`}
              aria-label={`定制 ${skin.name}`}
              className="melo-pressable absolute top-[62px] right-2 flex h-6 w-6 items-center justify-center rounded-full border shadow-sm backdrop-blur-md transition hover:scale-105 hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
              style={{
                background: isDarkPreview
                  ? 'rgba(15, 23, 42, 0.72)'
                  : 'rgba(255, 255, 255, 0.85)',
                borderColor:
                  overrideCount > 0
                    ? 'var(--accent-primary)'
                    : isDarkPreview
                      ? 'rgba(255, 255, 255, 0.2)'
                      : 'rgba(15, 23, 42, 0.12)',
                color:
                  overrideCount > 0
                    ? 'var(--accent-primary)'
                    : isDarkPreview
                      ? '#f8fafc'
                      : '#334155',
              }}
            >
              <Pencil className="h-3 w-3" />
            </button>
          </div>
        )
      })}
    </div>
  )
}
