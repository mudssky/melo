import { Plus } from 'lucide-react'
import { useCallback, useState } from 'react'
import { useNavigate } from 'react-router-dom'

import {
  type PlaylistSummary,
  useCreatePlaylist,
  useDeletePlaylist,
  useLoadPlaylist,
  usePlaylists,
} from '@/api/playlist'
import { TrackRowSkeleton } from '@/components/TrackRow'

import { ConfirmationDialog } from './ConfirmationDialog'
import { PlaylistForm } from './PlaylistForm'
import { PlaylistList } from './PlaylistList'
import styles from './playlists.module.css'

/**
 * 歌单列表页：创建 / 删除确认 / 载入播放。
 *
 * @returns 页面节点
 */
export function PlaylistsPage() {
  const navigate = useNavigate()
  const playlistsQuery = usePlaylists()
  const createMutation = useCreatePlaylist()
  const deleteMutation = useDeletePlaylist()
  const loadMutation = useLoadPlaylist()

  const [formOpen, setFormOpen] = useState(false)
  const [pendingDelete, setPendingDelete] = useState<PlaylistSummary | null>(
    null,
  )
  const [statusMessage, setStatusMessage] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  /**
   * 打开详情。
   *
   * @param name 歌单名
   * @returns 无
   */
  const handleOpen = useCallback(
    (name: string) => {
      void navigate(`/playlists/${encodeURIComponent(name)}`)
    },
    [navigate],
  )

  return (
    <section className={styles.page} data-testid="playlists-page">
      <header className={styles.header}>
        <div className={styles.titleBlock}>
          <h1 className={styles.title}>Playlists</h1>
          <p className={styles.subtitle}>
            {playlistsQuery.data
              ? `${playlistsQuery.data.length} 个歌单`
              : '管理 static / smart / ephemeral 歌单'}
          </p>
        </div>
        <div className={styles.toolbar}>
          <button
            type="button"
            className={styles.primaryBtn}
            data-testid="playlist-create-open"
            onClick={() => {
              setErrorMessage(null)
              setFormOpen(true)
            }}
          >
            <Plus size={16} aria-hidden />
            新建歌单
          </button>
        </div>
      </header>

      {errorMessage ? (
        <div className={`${styles.banner} ${styles.bannerError}`} role="alert">
          {errorMessage}
        </div>
      ) : null}
      {statusMessage ? (
        <div
          className={`${styles.banner} ${styles.bannerSuccess}`}
          role="status"
          data-testid="playlists-status"
        >
          {statusMessage}
        </div>
      ) : null}

      {playlistsQuery.isLoading ? <TrackRowSkeleton count={6} /> : null}

      {playlistsQuery.isError ? (
        <div className={`${styles.banner} ${styles.bannerError}`} role="alert">
          <span>
            {playlistsQuery.error instanceof Error
              ? playlistsQuery.error.message
              : '加载歌单失败'}
          </span>
          <button
            type="button"
            className={styles.secondaryBtn}
            onClick={() => {
              void playlistsQuery.refetch()
            }}
          >
            重试
          </button>
        </div>
      ) : null}

      {playlistsQuery.isSuccess ? (
        <PlaylistList
          items={playlistsQuery.data}
          onOpen={handleOpen}
          onDelete={(playlist) => {
            setPendingDelete(playlist)
          }}
          onPlay={(playlist) => {
            setErrorMessage(null)
            setStatusMessage(null)
            loadMutation.mutate(
              { name: playlist.name, mode: 'replace', play: true },
              {
                onSuccess: (result) => {
                  setStatusMessage(
                    `已载入「${result.name}」${result.count} 首并开始播放`,
                  )
                },
                onError: (error) => {
                  setErrorMessage(
                    error instanceof Error ? error.message : '载入失败',
                  )
                },
              },
            )
          }}
        />
      ) : null}

      <PlaylistForm
        open={formOpen}
        title="新建歌单"
        submitLabel="创建"
        showDescription
        pending={createMutation.isPending}
        errorMessage={
          createMutation.isError
            ? createMutation.error instanceof Error
              ? createMutation.error.message
              : '创建失败'
            : null
        }
        onClose={() => {
          setFormOpen(false)
          createMutation.reset()
        }}
        onSubmit={(values) => {
          createMutation.mutate(
            {
              name: values.name,
              ...(values.description !== undefined
                ? { description: values.description }
                : {}),
            },
            {
              onSuccess: (result) => {
                setFormOpen(false)
                setStatusMessage(`已创建歌单「${result.name}」`)
                createMutation.reset()
              },
            },
          )
        }}
      />

      <ConfirmationDialog
        open={pendingDelete != null}
        title="删除歌单"
        description={
          pendingDelete
            ? `确定删除静态歌单「${pendingDelete.name}」吗？此操作不可撤销。`
            : ''
        }
        confirmLabel="删除"
        danger
        pending={deleteMutation.isPending}
        onCancel={() => {
          setPendingDelete(null)
        }}
        onConfirm={() => {
          if (!pendingDelete) {
            return
          }
          deleteMutation.mutate(pendingDelete.name, {
            onSuccess: () => {
              setStatusMessage(`已删除「${pendingDelete.name}」`)
              setPendingDelete(null)
            },
            onError: (error) => {
              setErrorMessage(
                error instanceof Error ? error.message : '删除失败',
              )
              setPendingDelete(null)
            },
          })
        }}
      />
    </section>
  )
}
