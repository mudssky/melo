import { useT } from '@/i18n'
import { type PlaybackMode, usePlaybackStore } from '@/stores/playbackStore'

import styles from './SettingsPage.module.css'

/**
 * 出声方式设置：默认浏览器；服务器扬声器为高级选项。
 * 从底栏移除后放在这里，避免误触导致进度条被清零、语义不明。
 *
 * @returns 设置区块节点
 */
export function PlaybackOutputForm() {
  const { t } = useT('settings')
  const mode = usePlaybackStore((s) => s.mode)
  const setMode = usePlaybackStore((s) => s.setMode)

  /**
   * 切换出声方式。
   *
   * @param next 目标模式
   * @returns 无
   */
  function selectMode(next: PlaybackMode): void {
    setMode(next)
  }

  return (
    <section className={styles.section} data-testid="playback-output-form">
      <header className={styles.sectionHeader}>
        <h2 className={styles.sectionTitle}>{t('playbackOutput')}</h2>
        <p className={styles.sectionHint}>{t('playbackOutputHint')}</p>
      </header>

      <fieldset className={styles.actions} aria-label={t('playbackOutput')}>
        <button
          type="button"
          className={
            mode === 'local' ? styles.localeButtonActive : styles.localeButton
          }
          data-testid="output-mode-browser"
          aria-pressed={mode === 'local'}
          onClick={() => {
            selectMode('local')
          }}
        >
          {t('outputBrowser')}
        </button>
        <button
          type="button"
          className={
            mode === 'remote' ? styles.localeButtonActive : styles.localeButton
          }
          data-testid="output-mode-server"
          aria-pressed={mode === 'remote'}
          onClick={() => {
            selectMode('remote')
          }}
        >
          {t('outputServer')}
        </button>
      </fieldset>
    </section>
  )
}
