import { useMutation, useQueryClient } from '@tanstack/react-query'
import { X } from 'lucide-react'
import { useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { ModalShell } from '../../components/MotionPrimitives'

interface CreatePlaylistModalProps {
  open: boolean
  onClose: () => void
  onNotify: (msg: string) => void
}

/**
 * 居中新建歌单弹窗（接入统一 ModalShell 进退场）：
 * - 维护歌单名称与简介表单输入；
 * - 提交成功后刷新 `['playlists']` 查询缓存并触发通知。
 */
export function CreatePlaylistModal({
  open,
  onClose,
  onNotify,
}: CreatePlaylistModalProps) {
  const queryClient = useQueryClient()
  const [newName, setNewName] = useState('')
  const [newDesc, setNewDesc] = useState('')

  const createMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists', {
        body: {
          name: newName.trim(),
          description: newDesc.trim() || null,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      setNewName('')
      setNewDesc('')
      onClose()
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify('✓ 歌单创建成功')
    },
    onError: (err) => {
      onNotify(`创建失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  return (
    <ModalShell
      open={open}
      onClose={onClose}
      ariaLabel="新建歌单"
      backdropAriaLabel="关闭新建歌单弹窗"
      zIndexClassName="z-[65]"
      panelClassName="w-[420px] max-w-full overflow-hidden rounded-[14px] border"
    >
      <form
        onSubmit={(e) => {
          e.preventDefault()
          if (newName.trim()) createMutation.mutate()
        }}
      >
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <h3 className="text-sm font-semibold">新建歌单</h3>
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭"
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
        <div className="space-y-3 p-4">
          <div>
            <label
              htmlFor="new-playlist-name"
              className="mb-1 block text-xs"
              style={{ color: 'var(--text-secondary)' }}
            >
              歌单名称
            </label>
            <input
              id="new-playlist-name"
              value={newName}
              onChange={(e) => setNewName(e.target.value)}
              placeholder="例如：深夜听歌、运动精选"
              className="h-9 w-full rounded-md border px-3 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </div>
          <div>
            <label
              htmlFor="new-playlist-desc"
              className="mb-1 block text-xs"
              style={{ color: 'var(--text-secondary)' }}
            >
              歌单简介（可选）
            </label>
            <textarea
              id="new-playlist-desc"
              rows={2}
              value={newDesc}
              onChange={(e) => setNewDesc(e.target.value)}
              placeholder="写点备注或心情…"
              className="w-full rounded-md border px-3 py-2 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </div>
        </div>
        <div
          className="flex justify-end gap-2 border-t px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <button
            type="button"
            onClick={onClose}
            className="rounded-md border px-3 py-1.5 text-xs hover:bg-[var(--bg-hover)]"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            取消
          </button>
          <button
            type="submit"
            disabled={createMutation.isPending || !newName.trim()}
            className="rounded-md px-3.5 py-1.5 text-xs font-medium disabled:opacity-50"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            {createMutation.isPending ? '创建中…' : '创建'}
          </button>
        </div>
      </form>
    </ModalShell>
  )
}
