import { useQueryClient } from '@tanstack/react-query'
import { type FormEvent, useState } from 'react'

import {
  DEFAULT_MELO_BASE_URL,
  getBaseUrl,
  getStoredBaseUrl,
  setStoredBaseUrl,
} from '@/api/client'
import { probeHealth, systemConfigQueryKey } from '@/api/system'
import { healthQueryKey } from '@/api/useHealth'
import { useT } from '@/i18n'

import styles from './SettingsPage.module.css'

type ProbeState =
  | { kind: 'idle' }
  | { kind: 'testing' }
  | { kind: 'ok'; detail: string }
  | { kind: 'error'; detail: string }
  | { kind: 'saved' }

/**
 * Daemon 连接表单：编辑 base URL、测试连接、持久化到 localStorage。
 *
 * @returns 表单节点
 */
export function ConnectionForm() {
  const { t } = useT('settings')
  const queryClient = useQueryClient()
  const [baseUrl, setBaseUrl] = useState(
    () => getStoredBaseUrl() ?? getBaseUrl(),
  )
  const [probe, setProbe] = useState<ProbeState>({ kind: 'idle' })

  /**
   * 测试当前输入框中的地址是否可达。
   *
   * @returns Promise<void>
   */
  async function handleTest(): Promise<void> {
    setProbe({ kind: 'testing' })
    try {
      const health = await probeHealth(baseUrl.trim() || DEFAULT_MELO_BASE_URL)
      setProbe({
        kind: 'ok',
        detail: `${t('connectionOk')} · ${health.instance_id}`,
      })
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error)
      setProbe({
        kind: 'error',
        detail: `${t('connectionFailed')}: ${message}`,
      })
    }
  }

  /**
   * 保存 base URL 并失效依赖连接的查询。
   *
   * @param event 表单提交事件
   */
  function handleSave(event: FormEvent<HTMLFormElement>): void {
    event.preventDefault()
    const next = baseUrl.trim() || DEFAULT_MELO_BASE_URL
    setStoredBaseUrl(next)
    setBaseUrl(next)
    setProbe({ kind: 'saved' })
    void queryClient.invalidateQueries({ queryKey: healthQueryKey })
    void queryClient.invalidateQueries({ queryKey: systemConfigQueryKey })
  }

  return (
    <section className={styles.section} data-testid="connection-form">
      <header className={styles.sectionHeader}>
        <h2 className={styles.sectionTitle}>{t('connection')}</h2>
        <p className={styles.sectionHint}>{t('baseUrlHint')}</p>
      </header>

      <form className={styles.form} onSubmit={handleSave}>
        <label className={styles.field}>
          <span className={styles.label}>{t('baseUrl')}</span>
          <input
            className={styles.input}
            name="baseUrl"
            type="url"
            inputMode="url"
            autoComplete="off"
            spellCheck={false}
            placeholder={t('baseUrlPlaceholder')}
            value={baseUrl}
            onChange={(event) => {
              setBaseUrl(event.target.value)
              if (probe.kind !== 'idle') {
                setProbe({ kind: 'idle' })
              }
            }}
            data-testid="base-url-input"
          />
        </label>

        <div className={styles.actions}>
          <button
            type="button"
            className={styles.secondaryButton}
            onClick={() => {
              void handleTest()
            }}
            disabled={probe.kind === 'testing'}
            data-testid="test-connection-button"
          >
            {probe.kind === 'testing' ? t('testing') : t('testConnection')}
          </button>
          <button
            type="submit"
            className={styles.primaryButton}
            data-testid="save-connection-button"
          >
            {t('saveConnection')}
          </button>
        </div>
      </form>

      {probe.kind === 'ok' ||
      probe.kind === 'error' ||
      probe.kind === 'saved' ? (
        <p
          className={
            probe.kind === 'error' ? styles.feedbackError : styles.feedbackOk
          }
          data-testid="connection-feedback"
          role="status"
        >
          {probe.kind === 'saved' ? t('saved') : probe.detail}
        </p>
      ) : null}
    </section>
  )
}
