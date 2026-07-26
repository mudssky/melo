import { useQueryClient } from '@tanstack/react-query'
import { type FormEvent, useState } from 'react'

import {
  clearStoredApiToken,
  DEFAULT_MELO_BASE_URL,
  getBaseUrl,
  getStoredApiToken,
  getStoredBaseUrl,
  isLoopbackUrl,
  setStoredApiToken,
  setStoredBaseUrl,
} from '@/api/client'
import { libraryKeys } from '@/api/library'
import { playlistKeys } from '@/api/playlist'
import {
  probeHealth,
  systemConfigQueryKey,
  systemMeQueryKey,
} from '@/api/system'
import { healthQueryKey } from '@/api/useHealth'
import { useT } from '@/i18n'

import styles from './SettingsPage.module.css'

type ProbeState =
  | { kind: 'idle' }
  | { kind: 'testing' }
  | { kind: 'ok'; detail: string }
  | { kind: 'error'; detail: string }
  | { kind: 'saved' }
  | { kind: 'cleared' }

/**
 * Daemon 连接表单：base URL + API Token、测试连接、持久化。
 *
 * @returns 表单节点
 */
export function ConnectionForm() {
  const { t } = useT('settings')
  const queryClient = useQueryClient()
  const [baseUrl, setBaseUrl] = useState(
    () => getStoredBaseUrl() ?? getBaseUrl(),
  )
  const [apiToken, setApiToken] = useState(() => getStoredApiToken() ?? '')
  const [showToken, setShowToken] = useState(false)
  const [probe, setProbe] = useState<ProbeState>({ kind: 'idle' })

  const nonLoopbackWithoutToken =
    baseUrl.trim().length > 0 &&
    !isLoopbackUrl(baseUrl.trim() || DEFAULT_MELO_BASE_URL) &&
    apiToken.trim().length === 0

  /**
   * 失效依赖连接/鉴权的查询缓存。
   *
   * @returns 无
   */
  function invalidateConnectionQueries(): void {
    void queryClient.invalidateQueries({ queryKey: healthQueryKey })
    void queryClient.invalidateQueries({ queryKey: systemConfigQueryKey })
    void queryClient.invalidateQueries({ queryKey: systemMeQueryKey })
    void queryClient.invalidateQueries({ queryKey: libraryKeys.all })
    void queryClient.invalidateQueries({ queryKey: playlistKeys.all })
  }

  /**
   * 测试当前输入框中的地址是否可达（health 匿名，不强制 token）。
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
   * 保存 base URL 与 token 并失效依赖连接的查询。
   *
   * @param event 表单提交事件
   * @returns 无
   */
  function handleSave(event: FormEvent<HTMLFormElement>): void {
    event.preventDefault()
    const next = baseUrl.trim() || DEFAULT_MELO_BASE_URL
    setStoredBaseUrl(next)
    setBaseUrl(next)
    setStoredApiToken(apiToken)
    setApiToken(getStoredApiToken() ?? '')
    setProbe({ kind: 'saved' })
    invalidateConnectionQueries()
  }

  /**
   * 清除 token（保留 base URL）。
   *
   * @returns 无
   */
  function handleClearToken(): void {
    clearStoredApiToken()
    setApiToken('')
    setProbe({ kind: 'cleared' })
    invalidateConnectionQueries()
  }

  return (
    <section className={styles.section} data-testid="connection-form">
      <header className={styles.sectionHeader}>
        <h2 className={styles.sectionTitle}>{t('connection')}</h2>
        <p className={styles.sectionHint}>{t('baseUrlHint')}</p>
        <details className={styles.discoveryHelp} data-testid="discovery-help">
          <summary className={styles.discoveryHelpSummary}>
            {t('discoveryHelpTitle')}
          </summary>
          <p className={styles.sectionHint}>{t('discoveryHelpBody')}</p>
        </details>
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

        <label className={styles.field}>
          <span className={styles.label}>{t('apiToken')}</span>
          <div className={styles.tokenRow}>
            <input
              className={styles.input}
              name="apiToken"
              type={showToken ? 'text' : 'password'}
              autoComplete="off"
              spellCheck={false}
              placeholder={t('apiTokenPlaceholder')}
              value={apiToken}
              onChange={(event) => {
                setApiToken(event.target.value)
                if (probe.kind !== 'idle') {
                  setProbe({ kind: 'idle' })
                }
              }}
              data-testid="api-token-input"
            />
            <button
              type="button"
              className={styles.secondaryButton}
              onClick={() => {
                setShowToken((prev) => !prev)
              }}
              data-testid="toggle-token-visibility"
            >
              {showToken ? t('hideToken') : t('showToken')}
            </button>
          </div>
          <span className={styles.fieldHint}>{t('apiTokenHint')}</span>
        </label>

        {nonLoopbackWithoutToken ? (
          <p
            className={styles.warningBox}
            role="status"
            data-testid="token-soft-warning"
          >
            {t('tokenSoftWarning')}
          </p>
        ) : null}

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
            type="button"
            className={styles.secondaryButton}
            onClick={handleClearToken}
            data-testid="clear-token-button"
          >
            {t('clearToken')}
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
      probe.kind === 'saved' ||
      probe.kind === 'cleared' ? (
        <p
          className={
            probe.kind === 'error' ? styles.feedbackError : styles.feedbackOk
          }
          data-testid="connection-feedback"
          role="status"
        >
          {probe.kind === 'saved'
            ? t('saved')
            : probe.kind === 'cleared'
              ? t('tokenCleared')
              : probe.detail}
        </p>
      ) : null}
    </section>
  )
}
