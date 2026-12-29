import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, Laptop, Pencil, RotateCcw, Trash2, X } from 'lucide-react'
import { useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import {
  formatListenedDuration,
  formatLocalDateTime,
  getLocalDeviceIdentity,
} from './deviceIdentity'

interface DeviceManagementPanelProps {
  onNotify: (msg: string) => void
}

/**
 * 听歌终端设备管理面板（挂载于设置页）：
 * - 展示所有访问并听过歌的浏览器与桌面端设备；
 * - 支持给任意设备起自定义昵称（立刻同步到所有历史足迹与单曲记录中）或清理旧设备。
 *
 * # 参数
 * - `onNotify`：操作提示回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DeviceManagementPanel({
  onNotify,
}: DeviceManagementPanelProps) {
  const queryClient = useQueryClient()
  const localDevice = getLocalDeviceIdentity()
  const [editingId, setEditingId] = useState<string | null>(null)
  const [draftName, setDraftName] = useState('')

  const { data: devices = [], isLoading } = useQuery({
    queryKey: ['client-devices'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/devices')
      return unwrapApiData(resp)
    },
  })

  const renameMutation = useMutation({
    mutationFn: async (input: { deviceId: string; nickname: string }) => {
      const api = createApiClient()
      const resp = await api.PUT('/api/devices/{device_id}', {
        params: { path: { device_id: input.deviceId } },
        body: { nickname: input.nickname },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (updated) => {
      setEditingId(null)
      void queryClient.invalidateQueries({ queryKey: ['client-devices'] })
      void queryClient.invalidateQueries({ queryKey: ['song-stats'] })
      void queryClient.invalidateQueries({ queryKey: ['listening-overview'] })
      onNotify(`✓ 设备名已更新为「${updated.display_name}」`)
    },
    onError: (err) => {
      onNotify(
        `更新设备昵称失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const deleteMutation = useMutation({
    mutationFn: async (deviceId: string) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/devices/{device_id}', {
        params: { path: { device_id: deviceId } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['client-devices'] })
      onNotify('✓ 已移除设备记录（历史听歌记录保留原快照名）')
    },
    onError: (err) => {
      onNotify(
        `移除设备失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-3 flex items-center justify-between gap-2">
        <div>
          <div className="flex items-center gap-2 font-semibold">
            <Laptop
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>听歌设备管理</span>
          </div>
          <p
            className="mt-0.5 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            给不同电脑、浏览器或桌面客户端起个好记的昵称，所有历史播放记录与单曲足迹会自动同步显示。
          </p>
        </div>
        <span
          className="font-mono-num shrink-0 rounded-full px-2.5 py-0.5 text-[11px]"
          style={{
            background: 'var(--bg-elevated)',
            color: 'var(--text-secondary)',
          }}
        >
          共 {devices.length} 台
        </span>
      </div>

      {isLoading ? (
        <div
          className="py-6 text-center text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          正在读取已登记设备…
        </div>
      ) : devices.length === 0 ? (
        <div
          className="rounded-lg border px-3 py-5 text-center text-xs"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          当前设备正在登记中，刷新或播放任意歌曲后会显示在这里。
        </div>
      ) : (
        <div className="space-y-2">
          {devices.map((dev) => {
            const isCurrent = dev.device_id === localDevice.deviceId
            const isEditing = editingId === dev.device_id
            return (
              <div
                key={dev.device_id}
                className="flex flex-col gap-2 rounded-lg border px-3 py-2.5 sm:flex-row sm:items-center sm:justify-between"
                style={{
                  background: isCurrent
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                  borderColor: isCurrent
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                }}
              >
                <div className="min-w-0 flex-1">
                  {isEditing ? (
                    <div className="flex items-center gap-1.5">
                      <input
                        type="text"
                        value={draftName}
                        onChange={(e) => setDraftName(e.target.value)}
                        placeholder={dev.default_name}
                        maxLength={48}
                        className="h-7 min-w-0 flex-1 rounded border px-2 text-xs outline-none focus:border-[var(--accent-primary)]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-strong)',
                          color: 'var(--text-primary)',
                        }}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            renameMutation.mutate({
                              deviceId: dev.device_id,
                              nickname: draftName.trim(),
                            })
                          } else if (e.key === 'Escape') {
                            setEditingId(null)
                          }
                        }}
                      />
                      <button
                        type="button"
                        disabled={renameMutation.isPending}
                        onClick={() =>
                          renameMutation.mutate({
                            deviceId: dev.device_id,
                            nickname: draftName.trim(),
                          })
                        }
                        title="保存昵称"
                        className="rounded p-1 text-white"
                        style={{ background: 'var(--accent-primary)' }}
                      >
                        <Check className="h-3.5 w-3.5" />
                      </button>
                      <button
                        type="button"
                        onClick={() => setEditingId(null)}
                        title="取消"
                        className="rounded p-1 hover:bg-[var(--bg-hover)]"
                      >
                        <X className="h-3.5 w-3.5" />
                      </button>
                    </div>
                  ) : (
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate text-xs font-semibold">
                        {dev.display_name}
                      </span>
                      {isCurrent && (
                        <span
                          className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                          style={{
                            background: 'var(--accent-primary)',
                            color: '#ffffff',
                          }}
                        >
                          当前设备
                        </span>
                      )}
                      {dev.nickname && dev.nickname !== dev.default_name && (
                        <span
                          className="text-[10.5px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          ({dev.default_name})
                        </span>
                      )}
                    </div>
                  )}

                  <div
                    className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[11px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <span className="font-mono-num">
                      播放 {dev.play_count} 次 · 完播 {dev.completed_plays} 次
                    </span>
                    <span>
                      {formatListenedDuration(dev.total_listened_seconds)}
                    </span>
                    <span>
                      最近活跃 {formatLocalDateTime(dev.last_seen_at)}
                    </span>
                  </div>
                </div>

                {!isEditing && (
                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      onClick={() => {
                        setEditingId(dev.device_id)
                        setDraftName(dev.nickname ?? '')
                      }}
                      className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <Pencil className="h-3 w-3" />
                      <span>改昵称</span>
                    </button>

                    {dev.nickname && (
                      <button
                        type="button"
                        onClick={() =>
                          renameMutation.mutate({
                            deviceId: dev.device_id,
                            nickname: '',
                          })
                        }
                        title="恢复自动识别名"
                        className="rounded-md border p-1 hover:bg-[var(--bg-hover)]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        <RotateCcw className="h-3 w-3" />
                      </button>
                    )}

                    {!isCurrent && (
                      <button
                        type="button"
                        disabled={deleteMutation.isPending}
                        onClick={() => deleteMutation.mutate(dev.device_id)}
                        title="移除设备记录"
                        className="rounded-md border p-1 text-red-500/80 hover:bg-red-500/10"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        <Trash2 className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                )}
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
