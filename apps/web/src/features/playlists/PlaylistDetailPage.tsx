import { ArrowLeft, ListPlus, Play, Trash2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'

import {
  useAddSongsToPlaylist,
  useDeletePlaylist,
  useLoadPlaylist,
  usePlaylistDetail,
  useRemoveSongsFromPlaylist,
  useRenamePlaylist,
} from '@/api/playlist'
import { EmptyState } from '@/components/EmptyState'
import { TrackRowSkeleton } from '@/components/TrackRow'

import { ConfirmationDialog } from './ConfirmationDialog'
import { PlaylistForm } from './PlaylistForm'
import { kindChipClass, kindLabel } from './PlaylistList'
import styles from './playlists.module.css'
import { SongPicker } from './SongPicker'

/**
 * 歌单详情页：曲目列表、增删、重命名、载入队列。
 *
 * @returns 页面节点
 */
export function PlaylistDetailPage() {
  const navigate = useNavigate()
  const params = useParams()
  const rawName = params.id ?? ''
  // 路由可能已编码；decode 失败时回退原文
  let name = rawName
  try {
    name = decodeURIComponent(rawName)
  } catch {
    name = rawName
  }

  const detailQuery = usePlaylistDetail(name)
  const renameMutation = useRenamePlaylist()
  const deleteMutation = useDeletePlaylist()
  const addSongsMutation = useAddSongsToPlaylist()
  const removeSongsMutation = useRemoveSongsFromPlaylist()
  const loadMutation = useLoadPlaylist()

  const [renameOpen, setRenameOpen] = useState(false)
  const [pickerOpen, setPickerOpen] = useState(false)
  const [deleteOpen, setDeleteOpen] = useState(false)
  const [removeSongId, setRemoveSongId] = useState<number | null>(null)
  const [statusMessage, setStatusMessage] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  const isStatic = detailQuery.data?.kind === 'static'
  const existingSongIds = useMemo(
    () => detailQuery.data?.songs.map((song) => song.id) ?? [],
    [detailQuery.data],
  )

  if (!name) {
    return (
      <section className={styles.page}>
        <EmptyState title="缺少歌单名" description="请从列表重新进入。" />
      </section>
    )
  }

  return (
    <section className={styles.page} data-testid="playlist-detail-page">
      <Link to="/playlists" className={styles.backLink}>
        <ArrowLeft size={16} aria-hidden />
        返回列表
      </Link>

      {detailQuery.isLoading ? <TrackRowSkeleton count={8} /> : null}

      {detailQuery.isError ? (
        <div className={`${styles.banner} ${styles.bannerError}`} role="alert">
          <span>
            {detailQuery.error instanceof Error
              ? detailQuery.error.message
              : '加载详情失败'}
          </span>
          <button
            type="button"
            className={styles.secondaryBtn}
            onClick={() => {
              void detailQuery.refetch()
            }}
          >
            重试
          </button>
        </div>
      ) : null}

      {detailQuery.data ? (
        <>
          <header className={styles.header}>
            <div className={styles.titleBlock}>
              <h1 className={styles.title} data-testid="playlist-detail-title">
                {detailQuery.data.name}
              </h1>
              <div className={styles.itemMeta}>
                <span className={kindChipClass(detailQuery.data.kind)}>
                  {kindLabel(detailQuery.data.kind)}
                </span>
                <span>{detailQuery.data.count} 首</span>
                {detailQuery.data.description ? (
                  <span>{detailQuery.data.description}</span>
                ) : null}
              </div>
            </div>
            <div className={styles.toolbar}>
              <button
                type="button"
                className={styles.primaryBtn}
                data-testid="playlist-load-play"
                disabled={
                  loadMutation.isPending || detailQuery.data.count === 0
                }
                onClick={() => {
                  setErrorMessage(null)
                  loadMutation.mutate(
                    {
                      name: detailQuery.data.name,
                      mode: 'replace',
                      play: true,
                    },
                    {
                      onSuccess: (result) => {
                        setStatusMessage(
                          `已替换队列并播放（${result.count} 首）`,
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
              >
                <Play size={16} aria-hidden />
                播放
              </button>
              <button
                type="button"
                className={styles.secondaryBtn}
                data-testid="playlist-load-append"
                disabled={
                  loadMutation.isPending || detailQuery.data.count === 0
                }
                onClick={() => {
                  setErrorMessage(null)
                  loadMutation.mutate(
                    {
                      name: detailQuery.data.name,
                      mode: 'append',
                      play: false,
                    },
                    {
                      onSuccess: (result) => {
                        setStatusMessage(`已追加到队列（${result.count} 首）`)
                      },
                      onError: (error) => {
                        setErrorMessage(
                          error instanceof Error ? error.message : '追加失败',
                        )
                      },
                    },
                  )
                }}
              >
                <ListPlus size={16} aria-hidden />
                追加队列
              </button>
              {isStatic ? (
                <>
                  <button
                    type="button"
                    className={styles.secondaryBtn}
                    data-testid="playlist-rename-open"
                    onClick={() => {
                      setRenameOpen(true)
                    }}
                  >
                    重命名
                  </button>
                  <button
                    type="button"
                    className={styles.secondaryBtn}
                    data-testid="playlist-add-songs-open"
                    onClick={() => {
                      setPickerOpen(true)
                    }}
                  >
                    添加歌曲
                  </button>
                  <button
                    type="button"
                    className={styles.dangerBtn}
                    data-testid="playlist-detail-delete"
                    onClick={() => {
                      setDeleteOpen(true)
                    }}
                  >
                    <Trash2 size={16} aria-hidden />
                    删除
                  </button>
                </>
              ) : null}
            </div>
          </header>

          {errorMessage ? (
            <div
              className={`${styles.banner} ${styles.bannerError}`}
              role="alert"
            >
              {errorMessage}
            </div>
          ) : null}
          {statusMessage ? (
            <div
              className={`${styles.banner} ${styles.bannerSuccess}`}
              role="status"
            >
              {statusMessage}
            </div>
          ) : null}

          {detailQuery.data.songs.length === 0 ? (
            <EmptyState
              title="歌单是空的"
              description={
                isStatic
                  ? '从媒体库挑选几首歌曲加入吧。'
                  : '该歌单当前没有可预览的曲目。'
              }
              action={
                isStatic ? (
                  <button
                    type="button"
                    className={styles.primaryBtn}
                    onClick={() => {
                      setPickerOpen(true)
                    }}
                  >
                    添加歌曲
                  </button>
                ) : undefined
              }
            />
          ) : (
            <ul className={styles.songList} data-testid="playlist-songs">
              {detailQuery.data.songs.map((song, index) => (
                <li key={song.id} className={styles.songRow}>
                  <span className={styles.songIndex}>{index + 1}</span>
                  <span className={styles.songTitle}>{song.title}</span>
                  {isStatic ? (
                    <button
                      type="button"
                      className={styles.ghostBtn}
                      data-testid={`playlist-remove-song-${song.id}`}
                      onClick={() => {
                        setRemoveSongId(song.id)
                      }}
                    >
                      移除
                    </button>
                  ) : null}
                </li>
              ))}
            </ul>
          )}
        </>
      ) : null}

      <PlaylistForm
        open={renameOpen}
        title="重命名歌单"
        submitLabel="保存"
        initialName={detailQuery.data?.name ?? name}
        pending={renameMutation.isPending}
        errorMessage={
          renameMutation.isError
            ? renameMutation.error instanceof Error
              ? renameMutation.error.message
              : '重命名失败'
            : null
        }
        onClose={() => {
          setRenameOpen(false)
          renameMutation.reset()
        }}
        onSubmit={(values) => {
          renameMutation.mutate(
            { name, nextName: values.name },
            {
              onSuccess: (result) => {
                setRenameOpen(false)
                renameMutation.reset()
                void navigate(`/playlists/${encodeURIComponent(result.name)}`, {
                  replace: true,
                })
              },
            },
          )
        }}
      />

      <SongPicker
        open={pickerOpen}
        pending={addSongsMutation.isPending}
        existingSongIds={existingSongIds}
        errorMessage={
          addSongsMutation.isError
            ? addSongsMutation.error instanceof Error
              ? addSongsMutation.error.message
              : '添加失败'
            : null
        }
        onClose={() => {
          setPickerOpen(false)
          addSongsMutation.reset()
        }}
        onConfirm={(songIds) => {
          addSongsMutation.mutate(
            { name, songIds },
            {
              onSuccess: () => {
                setPickerOpen(false)
                setStatusMessage(`已添加 ${songIds.length} 首`)
                addSongsMutation.reset()
              },
            },
          )
        }}
      />

      <ConfirmationDialog
        open={deleteOpen}
        title="删除歌单"
        description={`确定删除「${name}」吗？此操作不可撤销。`}
        confirmLabel="删除"
        danger
        pending={deleteMutation.isPending}
        onCancel={() => {
          setDeleteOpen(false)
        }}
        onConfirm={() => {
          deleteMutation.mutate(name, {
            onSuccess: () => {
              void navigate('/playlists', { replace: true })
            },
            onError: (error) => {
              setErrorMessage(
                error instanceof Error ? error.message : '删除失败',
              )
              setDeleteOpen(false)
            },
          })
        }}
      />

      <ConfirmationDialog
        open={removeSongId != null}
        title="移除歌曲"
        description="确定从歌单中移除这首歌吗？"
        confirmLabel="移除"
        danger
        pending={removeSongsMutation.isPending}
        onCancel={() => {
          setRemoveSongId(null)
        }}
        onConfirm={() => {
          if (removeSongId == null) {
            return
          }
          removeSongsMutation.mutate(
            { name, songIds: [removeSongId] },
            {
              onSuccess: () => {
                setRemoveSongId(null)
                setStatusMessage('已移除歌曲')
              },
              onError: (error) => {
                setErrorMessage(
                  error instanceof Error ? error.message : '移除失败',
                )
                setRemoveSongId(null)
              },
            },
          )
        }}
      />
    </section>
  )
}
