import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  FileText,
  HardDrive,
  Image as ImageIcon,
  Layers,
  SlidersHorizontal,
  Sparkles,
} from 'lucide-react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema'

type MetadataSaveStrategy = components['schemas']['MetadataSaveStrategy']
type AssetSaveStrategy = components['schemas']['AssetSaveStrategy']
type UpdateLibraryEditPolicyInput =
  components['schemas']['UpdateLibraryEditPolicyInput']

interface SongEditPolicyPanelProps {
  onNotify: (msg: string) => void
}

const METADATA_OPTIONS: readonly {
  id: MetadataSaveStrategy
  label: string
  hint: string
  icon: typeof Layers
}[] = [
  {
    id: 'overlay',
    label: '快速本地覆盖层（推荐）',
    hint: '毫秒级写入 SQLite，不改原音频、不触发网盘重传，重扫自动保留并支持按需批量写回',
    icon: Layers,
  },
  {
    id: 'embedded',
    label: '直接原子写回音频',
    hint: '可写曲库直接原子写回音频本体；只读曲库自动安全回落本地覆盖层',
    icon: HardDrive,
  },
]

const ASSET_OPTIONS: readonly {
  id: AssetSaveStrategy
  label: string
  hint: string
  icon: typeof FileText
}[] = [
  {
    id: 'sidecar',
    label: '外置 Sidecar（默认）',
    hint: '写入同目录独立文件，性能最优且读取优先；只读曲库自动回落本地覆盖层',
    icon: FileText,
  },
  {
    id: 'follow',
    label: '智能跟随来源',
    hint: '原为内嵌写内嵌、原为外置写外置、为空时回落外置 Sidecar（只读回落覆盖层）',
    icon: Sparkles,
  },
  {
    id: 'embedded',
    label: '原子写回音频本体',
    hint: '直接内嵌进音频文件本体（受只读保护校验）',
    icon: HardDrive,
  },
]

/**
 * 设置页「歌曲信息保存策略」持久化面板：
 * - 独立配置基础元数据（`overlay` / `embedded`）、封面（`sidecar` / `follow` / `embedded`）
 *   与歌词（`sidecar` / `follow` / `embedded`）的默认落盘策略；
 * - 持久化至后端 SQLite（`PUT /api/library/edit-policy`），只读曲库同样可配置，
 *   并在「编辑歌曲信息」抽屉中允许单次覆盖。
 *
 * # 参数
 * - `onNotify`：Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function SongEditPolicyPanel({ onNotify }: SongEditPolicyPanelProps) {
  const queryClient = useQueryClient()

  const { data: policy, isLoading } = useQuery({
    queryKey: ['library-edit-policy'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/edit-policy')
      return unwrapApiData(resp)
    },
  })

  const updateMutation = useMutation({
    mutationFn: async (body: UpdateLibraryEditPolicyInput) => {
      const api = createApiClient()
      const resp = await api.PUT('/api/library/edit-policy', { body })
      return unwrapApiData(resp)
    },
    onSuccess: (next) => {
      queryClient.setQueryData(['library-edit-policy'], next)
      onNotify('✓ 已保存歌曲信息默认保存策略')
    },
    onError: (err) => {
      onNotify(
        `保存策略更新失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const metadataStrategy = policy?.metadata_save_strategy ?? 'overlay'
  const coverStrategy = policy?.cover_save_strategy ?? 'sidecar'
  const lyricsStrategy = policy?.lyrics_save_strategy ?? 'sidecar'

  const activeMetaHint =
    METADATA_OPTIONS.find((opt) => opt.id === metadataStrategy)?.hint ?? ''
  const activeCoverHint =
    ASSET_OPTIONS.find((opt) => opt.id === coverStrategy)?.hint ?? ''
  const activeLyricsHint =
    ASSET_OPTIONS.find((opt) => opt.id === lyricsStrategy)?.hint ?? ''

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-3">
        <div className="flex items-center gap-2 font-semibold">
          <SlidersHorizontal
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>歌曲信息保存策略（默认高性能不碰原文件）</span>
        </div>
        <p className="mt-1 text-xs" style={{ color: 'var(--text-secondary)' }}>
          分别控制「编辑歌曲信息」时基础元数据、封面与歌词的默认保存方式；每次编辑时仍可在抽屉内单次覆盖。编辑基础元数据绝不会自动重命名或移动磁盘文件路径。
        </p>
      </div>

      {isLoading && !policy ? (
        <div className="py-2 text-xs" style={{ color: 'var(--text-muted)' }}>
          正在读取默认保存策略…
        </div>
      ) : (
        <div className="space-y-3.5">
          {/* 1. 基础元数据策略 */}
          <div className="space-y-1.5">
            <div className="flex items-center gap-1.5 text-xs font-medium">
              <Layers
                className="h-3.5 w-3.5"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>基础元数据（标题 / 艺人 / 专辑 / 流派）</span>
            </div>
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              {METADATA_OPTIONS.map((opt) => {
                const active = metadataStrategy === opt.id
                const Icon = opt.icon
                return (
                  <button
                    key={opt.id}
                    type="button"
                    disabled={updateMutation.isPending}
                    aria-pressed={active}
                    onClick={() =>
                      updateMutation.mutate({ metadata_save_strategy: opt.id })
                    }
                    className="melo-pressable flex items-center justify-center gap-1.5 rounded-md border px-3 py-2 text-xs font-medium disabled:opacity-55"
                    style={{
                      background: active
                        ? 'var(--accent-soft)'
                        : 'var(--bg-elevated)',
                      borderColor: active
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-secondary)',
                    }}
                  >
                    <Icon className="h-3.5 w-3.5 shrink-0" />
                    <span>{opt.label}</span>
                  </button>
                )
              })}
            </div>
            <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
              {activeMetaHint}
            </p>
          </div>

          {/* 2. 封面与歌词独立策略 */}
          <div className="grid grid-cols-1 gap-3.5 md:grid-cols-2">
            {/* 封面 */}
            <div className="space-y-1.5">
              <div className="flex items-center gap-1.5 text-xs font-medium">
                <ImageIcon
                  className="h-3.5 w-3.5"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span>封面保存策略</span>
              </div>
              <div className="grid grid-cols-3 gap-1.5">
                {ASSET_OPTIONS.map((opt) => {
                  const active = coverStrategy === opt.id
                  const Icon = opt.icon
                  return (
                    <button
                      key={`cover-${opt.id}`}
                      type="button"
                      disabled={updateMutation.isPending}
                      aria-pressed={active}
                      onClick={() =>
                        updateMutation.mutate({ cover_save_strategy: opt.id })
                      }
                      className="melo-pressable flex items-center justify-center gap-1 rounded-md border px-2 py-1.5 text-[11px] font-medium disabled:opacity-55"
                      style={{
                        background: active
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                        borderColor: active
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                        color: active
                          ? 'var(--accent-primary)'
                          : 'var(--text-secondary)',
                      }}
                    >
                      <Icon className="h-3 w-3 shrink-0" />
                      <span className="truncate">{opt.label}</span>
                    </button>
                  )
                })}
              </div>
              <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                {activeCoverHint}
              </p>
            </div>

            {/* 歌词 */}
            <div className="space-y-1.5">
              <div className="flex items-center gap-1.5 text-xs font-medium">
                <FileText
                  className="h-3.5 w-3.5"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span>歌词保存策略</span>
              </div>
              <div className="grid grid-cols-3 gap-1.5">
                {ASSET_OPTIONS.map((opt) => {
                  const active = lyricsStrategy === opt.id
                  const Icon = opt.icon
                  return (
                    <button
                      key={`lyrics-${opt.id}`}
                      type="button"
                      disabled={updateMutation.isPending}
                      aria-pressed={active}
                      onClick={() =>
                        updateMutation.mutate({ lyrics_save_strategy: opt.id })
                      }
                      className="melo-pressable flex items-center justify-center gap-1 rounded-md border px-2 py-1.5 text-[11px] font-medium disabled:opacity-55"
                      style={{
                        background: active
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                        borderColor: active
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                        color: active
                          ? 'var(--accent-primary)'
                          : 'var(--text-secondary)',
                      }}
                    >
                      <Icon className="h-3 w-3 shrink-0" />
                      <span className="truncate">{opt.label}</span>
                    </button>
                  )
                })}
              </div>
              <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                {activeLyricsHint}
              </p>
            </div>
          </div>
        </div>
      )}
    </div>
  )
}
