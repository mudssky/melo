import { ListMusic, MonitorSpeaker, Smartphone } from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'

import { useHealth } from '@/api/useHealth'
import {
  getDurationSeconds,
  getPositionSeconds,
  usePlaybackStore,
} from '@/stores/playbackStore'
import { Controls } from './Controls'
import { CoverArt } from './CoverArt'
import styles from './PlayerBar.module.css'
import { QueueSheet } from './QueueSheet'
import { SeekBar } from './SeekBar'
import { useLocalAudio } from './useLocalAudio'
import {
  commandCycleRepeat,
  commandNext,
  commandPrev,
  commandSeek,
  commandToggle,
  commandToggleMute,
  commandToggleShuffle,
  commandVolume,
  usePlaybackSync,
} from './usePlaybackSync'
import { VolumeControl } from './VolumeControl'

/** mini 模式断点（px）。 */
const MINI_BREAKPOINT = 480

/**
 * 读取是否应进入 mini 布局。
 *
 * @returns 是否 mini
 */
function useIsMini(): boolean {
  const [mini, setMini] = useState(() => {
    if (typeof window === 'undefined') {
      return false
    }
    return window.innerWidth < MINI_BREAKPOINT
  })

  useEffect(() => {
    /**
     * 同步窗口宽度。
     *
     * @returns 无
     */
    const update = (): void => {
      setMini(window.innerWidth < MINI_BREAKPOINT)
    }
    update()
    window.addEventListener('resize', update)
    return () => {
      window.removeEventListener('resize', update)
    }
  }, [])

  return mini
}

/**
 * APlayer 取向底部播放器壳；支持 remote（daemon 出声）与 local（浏览器出声）。
 *
 * @returns PlayerBar 节点
 */
export function PlayerBar() {
  usePlaybackSync()
  const localAudio = useLocalAudio()

  const health = useHealth()
  const online = health.isSuccess && health.data.status.length > 0
  const mini = useIsMini()

  const mode = usePlaybackStore((s) => s.mode)
  const setMode = usePlaybackStore((s) => s.setMode)
  const snapshot = usePlaybackStore((s) => s.snapshot)
  const seekPreviewSeconds = usePlaybackStore((s) => s.seekPreviewSeconds)
  const queueOpen = usePlaybackStore((s) => s.queueOpen)
  const setQueueOpen = usePlaybackStore((s) => s.setQueueOpen)
  const setSeekPreviewSeconds = usePlaybackStore((s) => s.setSeekPreviewSeconds)
  const lastCommandError = usePlaybackStore((s) => s.lastCommandError)
  const transport = usePlaybackStore((s) => s.transport)

  const disabled = !online

  const duration = useMemo(() => getDurationSeconds(snapshot), [snapshot])
  const authoritativePosition = useMemo(
    () => getPositionSeconds(snapshot),
    [snapshot],
  )
  const positionBase =
    mode === 'local' ? localAudio.positionSeconds : authoritativePosition
  const displayPosition =
    seekPreviewSeconds !== null ? seekPreviewSeconds : positionBase
  const isPlaying =
    mode === 'local'
      ? localAudio.playing
      : snapshot.playback_state === 'playing'

  const title = snapshot.current_song?.title ?? '未在播放'
  const modeLabel = mode === 'local' ? '本机浏览器' : '远端 daemon'
  const meta =
    snapshot.queue_len > 0
      ? `队列 ${snapshot.queue_len} · ${snapshot.repeat_mode}${snapshot.shuffle_enabled ? ' · 随机' : ''} · ${modeLabel}`
      : `队列为空 · ${modeLabel}`

  /**
   * 提交 seek 并结束预览。
   *
   * @param seconds 目标秒
   * @returns 无
   */
  const commitSeek = useCallback(
    (seconds: number) => {
      setSeekPreviewSeconds(null)
      void commandSeek(seconds)
    },
    [setSeekPreviewSeconds],
  )

  // Space 全局切换播放（焦点不在输入类控件时）
  useEffect(() => {
    /**
     * 键盘快捷键：Space 播放/暂停。
     *
     * @param event 键盘事件
     * @returns 无
     */
    const onKeyDown = (event: KeyboardEvent): void => {
      if (disabled) {
        return
      }
      if (event.code !== 'Space' && event.key !== ' ') {
        return
      }
      const target = event.target
      if (target instanceof HTMLElement) {
        const tag = target.tagName
        if (
          tag === 'INPUT' ||
          tag === 'TEXTAREA' ||
          tag === 'SELECT' ||
          target.isContentEditable
        ) {
          return
        }
      }
      event.preventDefault()
      void commandToggle()
    }

    window.addEventListener('keydown', onKeyDown)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
    }
  }, [disabled])

  const rootClass = [
    styles.root,
    mini ? styles.rootMini : '',
    disabled ? styles.rootDisabled : '',
  ]
    .filter(Boolean)
    .join(' ')

  return (
    <section className={rootClass} data-testid="player-bar" aria-label="播放器">
      <QueueSheet
        open={queueOpen}
        items={snapshot.queue_preview}
        currentIndex={snapshot.queue_index ?? null}
        onClose={() => {
          setQueueOpen(false)
        }}
      />

      <div className={styles.metaBlock}>
        <CoverArt title={title} spinning={isPlaying && !disabled} mini={mini} />
        <div className={styles.metaText}>
          <div className={styles.title} title={title}>
            {title}
          </div>
          {!mini ? (
            <div className={styles.subtitle} title={meta}>
              {meta}
            </div>
          ) : null}
        </div>
      </div>

      <div className={styles.centerBlock}>
        {!mini ? (
          <Controls
            playbackState={isPlaying ? 'playing' : snapshot.playback_state}
            disabled={disabled}
            hasPrev={snapshot.has_prev}
            hasNext={snapshot.has_next}
            repeatMode={snapshot.repeat_mode}
            shuffleEnabled={snapshot.shuffle_enabled}
            onToggle={() => {
              void commandToggle()
            }}
            onPrev={() => {
              void commandPrev()
            }}
            onNext={() => {
              void commandNext()
            }}
            onCycleRepeat={() => {
              void commandCycleRepeat(snapshot.repeat_mode)
            }}
            onToggleShuffle={() => {
              void commandToggleShuffle(snapshot.shuffle_enabled)
            }}
          />
        ) : (
          <button
            type="button"
            className={styles.playButton}
            aria-label={isPlaying ? '暂停' : '播放'}
            disabled={disabled}
            data-testid="play-pause-button"
            onClick={() => {
              void commandToggle()
            }}
          >
            {isPlaying ? '暂停' : '播放'}
          </button>
        )}

        <SeekBar
          position={displayPosition}
          duration={duration}
          disabled={disabled}
          onPreview={(seconds) => {
            setSeekPreviewSeconds(seconds)
          }}
          onCommit={commitSeek}
        />
      </div>

      {!mini ? (
        <div className={styles.rightBlock}>
          <VolumeControl
            volume={snapshot.volume_percent}
            muted={snapshot.muted}
            disabled={disabled}
            onVolume={(value) => {
              void commandVolume(value)
            }}
            onToggleMute={() => {
              void commandToggleMute(snapshot.muted)
            }}
          />
          <button
            type="button"
            className={`${styles.iconButton} ${mode === 'local' ? styles.iconButtonActive : ''}`}
            aria-label={
              mode === 'local' ? '切换到远端播放' : '切换到浏览器本地播放'
            }
            data-testid="playback-mode-toggle"
            disabled={disabled}
            onClick={() => {
              setMode(mode === 'local' ? 'remote' : 'local')
            }}
          >
            {mode === 'local' ? (
              <Smartphone size={18} aria-hidden />
            ) : (
              <MonitorSpeaker size={18} aria-hidden />
            )}
          </button>
          <button
            type="button"
            className={`${styles.iconButton} ${queueOpen ? styles.iconButtonActive : ''}`}
            aria-label={queueOpen ? '收起队列' : '展开队列'}
            aria-expanded={queueOpen}
            disabled={disabled}
            data-testid="queue-toggle"
            onClick={() => {
              setQueueOpen()
            }}
          >
            <ListMusic size={18} aria-hidden />
          </button>
        </div>
      ) : null}

      {lastCommandError ? (
        <div className={styles.errorBanner} role="status" aria-live="polite">
          {lastCommandError}
        </div>
      ) : null}

      <span className={styles.srOnly} data-testid="transport-mode">
        {transport}
      </span>
      <span className={styles.srOnly} data-testid="playback-mode">
        {mode}
      </span>
    </section>
  )
}
