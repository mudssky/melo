import { ListMusic, Repeat, Repeat1, Shuffle } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { songArtworkUrl } from '@/api/library'
import type { PlayerSnapshot } from '@/api/types'
import { useHealth } from '@/api/useHealth'
import {
  getDurationSeconds,
  isEmptyPlayerSession,
  usePlaybackStore,
} from '@/stores/playbackStore'

import { Controls } from './Controls'
import { CoverArt } from './CoverArt'
import { localAudioController } from './localAudio'
import styles from './PlayerBar.module.css'
import { QueueSheet } from './QueueSheet'
import {
  clockFromSnapshot,
  displayRemotePosition,
  type RemotePositionClock,
} from './remotePosition'
import { SeekBar } from './SeekBar'
import { useLocalAudio } from './useLocalAudio'
import {
  commandCycleQueuePlayMode,
  commandNext,
  commandPrev,
  commandSeek,
  commandToggle,
  commandToggleMute,
  commandVolume,
  queuePlayModeLabel,
  resolveQueuePlayMode,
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
 * remote 模式展示进度：快照锚点 + rAF 插值。
 *
 * @param snapshot 权威快照
 * @param enabled 是否启用
 * @returns 插值后的秒数
 */
function useRemoteInterpolatedPosition(
  snapshot: PlayerSnapshot,
  enabled: boolean,
): number {
  const clockRef = useRef<RemotePositionClock>(
    clockFromSnapshot(snapshot, performance.now()),
  )
  const [displaySeconds, setDisplaySeconds] = useState(() =>
    displayRemotePosition(
      clockRef.current,
      performance.now(),
      getDurationSeconds(snapshot),
    ),
  )

  useEffect(() => {
    clockRef.current = clockFromSnapshot(snapshot, performance.now())
    setDisplaySeconds(
      displayRemotePosition(
        clockRef.current,
        performance.now(),
        getDurationSeconds(snapshot),
      ),
    )
  }, [snapshot])

  const durationSeconds = getDurationSeconds(snapshot)

  useEffect(() => {
    if (!enabled) {
      return
    }
    let frame = 0
    const tick = (now: number): void => {
      setDisplaySeconds(
        displayRemotePosition(clockRef.current, now, durationSeconds),
      )
      frame = requestAnimationFrame(tick)
    }
    frame = requestAnimationFrame(tick)
    return () => {
      cancelAnimationFrame(frame)
    }
  }, [enabled, durationSeconds])

  return displaySeconds
}

/**
 * 底部播放器：浏览器出声 / 服务器出声。
 *
 * @returns PlayerBar 节点
 */
export function PlayerBar() {
  usePlaybackSync()
  const localAudio = useLocalAudio()
  const streamError = localAudio.streamError
  const streamPhase = localAudio.streamPhase

  const health = useHealth()
  const online = health.isSuccess && health.data.status.length > 0
  const mini = useIsMini()

  const mode = usePlaybackStore((s) => s.mode)
  const snapshot = usePlaybackStore((s) => s.snapshot)
  const seekPreviewSeconds = usePlaybackStore((s) => s.seekPreviewSeconds)
  const queueOpen = usePlaybackStore((s) => s.queueOpen)
  const setQueueOpen = usePlaybackStore((s) => s.setQueueOpen)
  const setSeekPreviewSeconds = usePlaybackStore((s) => s.setSeekPreviewSeconds)
  const lastCommandError = usePlaybackStore((s) => s.lastCommandError)
  const transport = usePlaybackStore((s) => s.transport)
  const sessionPhase = usePlaybackStore((s) => s.sessionPhase)
  const sessionError = usePlaybackStore((s) => s.sessionError)
  const requestBootstrapRetry = usePlaybackStore((s) => s.requestBootstrapRetry)

  const disabled = !online

  const duration = useMemo(() => getDurationSeconds(snapshot), [snapshot])
  const remoteInterpolated = useRemoteInterpolatedPosition(
    snapshot,
    mode === 'remote',
  )
  const positionBase =
    mode === 'local' ? localAudio.positionSeconds : remoteInterpolated
  const displayPosition =
    seekPreviewSeconds !== null ? seekPreviewSeconds : positionBase
  const isPlaying =
    mode === 'local'
      ? localAudio.playing
      : snapshot.playback_state === 'playing'
  const transportPlaybackState = isPlaying ? 'playing' : 'paused'
  const title =
    snapshot.current_song?.title ??
    (sessionPhase === 'loading' ? '同步中…' : '未在播放')
  const modeLabel = mode === 'local' ? '浏览器播放' : '服务器出声'
  const queuePlayMode = resolveQueuePlayMode(
    snapshot.repeat_mode,
    snapshot.shuffle_enabled,
  )
  const queuePlayModeText = queuePlayModeLabel(queuePlayMode)
  const emptySession = isEmptyPlayerSession(snapshot)
  const meta =
    sessionPhase === 'loading'
      ? `正在同步上次会话 · ${modeLabel}`
      : sessionPhase === 'error'
        ? `会话同步失败 · ${modeLabel}`
        : snapshot.queue_len > 0
          ? `队列 ${snapshot.queue_len} · ${queuePlayModeText} · ${modeLabel}`
          : emptySession
            ? `队列为空 · ${modeLabel}`
            : `队列 ${snapshot.queue_len} · ${queuePlayModeText} · ${modeLabel}`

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

  useEffect(() => {
    /**
     * Space 播放/暂停。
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
      localAudioController.prepareFromUserGesture()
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
        <CoverArt
          title={title}
          src={
            snapshot.current_song?.song_id != null
              ? songArtworkUrl(snapshot.current_song.song_id)
              : null
          }
          spinning={isPlaying && !disabled}
          mini={mini}
        />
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
            playbackState={transportPlaybackState}
            disabled={disabled}
            hasPrev={snapshot.has_prev}
            hasNext={snapshot.has_next}
            onToggle={() => {
              localAudioController.prepareFromUserGesture()
              void commandToggle()
            }}
            onPrev={() => {
              localAudioController.prepareFromUserGesture()
              void commandPrev()
            }}
            onNext={() => {
              localAudioController.prepareFromUserGesture()
              void commandNext()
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
              localAudioController.prepareFromUserGesture()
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
          <button
            type="button"
            className={`${styles.iconButton} ${styles.iconButtonActive}`}
            aria-label={`播放模式：${queuePlayModeText}（点击切换）`}
            title={queuePlayModeText}
            disabled={disabled}
            data-testid="queue-play-mode-button"
            onClick={() => {
              void commandCycleQueuePlayMode(
                snapshot.repeat_mode,
                snapshot.shuffle_enabled,
              )
            }}
          >
            {queuePlayMode === 'shuffle' ? (
              <Shuffle size={16} aria-hidden />
            ) : queuePlayMode === 'one' ? (
              <Repeat1 size={16} aria-hidden />
            ) : (
              <Repeat size={16} aria-hidden />
            )}
          </button>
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

      {mode === 'local' && streamError ? (
        <div
          className={styles.sessionErrorBanner}
          role="status"
          aria-live="polite"
          data-testid="stream-load-error"
          data-phase={streamPhase}
        >
          <span>{streamError}</span>
          {streamPhase === 'failed' || streamPhase === 'retrying' ? (
            <button
              type="button"
              className={styles.sessionRetryButton}
              data-testid="stream-load-retry"
              onClick={() => {
                localAudioController.prepareFromUserGesture()
                localAudio.retryStream()
              }}
            >
              重试
            </button>
          ) : null}
        </div>
      ) : sessionPhase === 'error' && sessionError ? (
        <div
          className={styles.sessionErrorBanner}
          role="status"
          aria-live="polite"
          data-testid="session-sync-error"
        >
          <span>{sessionError}</span>
          <button
            type="button"
            className={styles.sessionRetryButton}
            data-testid="session-sync-retry"
            onClick={() => {
              requestBootstrapRetry()
            }}
          >
            重试
          </button>
        </div>
      ) : lastCommandError ? (
        <div className={styles.errorBanner} role="status" aria-live="polite">
          {lastCommandError}
        </div>
      ) : null}

      <span className={styles.srOnly} data-testid="session-phase">
        {sessionPhase}
      </span>
      <span className={styles.srOnly} data-testid="transport-mode">
        {transport}
      </span>
      <span className={styles.srOnly} data-testid="playback-mode">
        {mode}
      </span>
      <span className={styles.srOnly} data-testid="queue-play-mode">
        {queuePlayMode}
      </span>
    </section>
  )
}
