import { useSystemConfig } from '@/api/system'
import { useI18n } from '@/i18n'

import styles from './SettingsPage.module.css'

/**
 * 将任意配置值格式化为只读展示文本。
 *
 * @param value JSON 叶子值
 * @returns 展示字符串
 */
function formatConfigValue(value: unknown): string {
  if (value === null) {
    return 'null'
  }
  if (typeof value === 'string') {
    return value
  }
  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value)
  }
  return JSON.stringify(value)
}

/**
 * 判断值是否为可展开的普通对象（非数组）。
 *
 * @param value 任意值
 * @returns 是否为 Record
 */
function isPlainObject(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value)
}

type ConfigTreeProps = {
  /** 当前层级数据。 */
  data: Record<string, unknown>
  /** 路径前缀，用于稳定 key。 */
  pathPrefix?: string
}

/**
 * 递归渲染配置树。
 *
 * @param props 数据与路径
 * @returns 树节点
 */
function ConfigTree({ data, pathPrefix = '' }: ConfigTreeProps) {
  const entries = Object.entries(data)

  return (
    <dl className={styles.configList}>
      {entries.map(([key, value]) => {
        const path = pathPrefix ? `${pathPrefix}.${key}` : key
        if (isPlainObject(value)) {
          return (
            <div key={path} className={styles.configGroup}>
              <dt className={styles.configGroupTitle}>{key}</dt>
              <dd className={styles.configGroupBody}>
                <ConfigTree data={value} pathPrefix={path} />
              </dd>
            </div>
          )
        }
        return (
          <div key={path} className={styles.configRow}>
            <dt className={styles.configKey}>{key}</dt>
            <dd
              className={styles.configValue}
              data-testid={`config-value-${path}`}
            >
              {formatConfigValue(value)}
            </dd>
          </div>
        )
      })}
    </dl>
  )
}

/**
 * 只读展示 `/api/system/config` 返回的 section 树。
 *
 * @returns 配置面板节点
 */
export function ConfigReadonly() {
  const { t } = useI18n()
  const configQuery = useSystemConfig()

  return (
    <section className={styles.section} data-testid="config-readonly">
      <header className={styles.sectionHeader}>
        <h2 className={styles.sectionTitle}>{t('settings.config')}</h2>
        <p className={styles.sectionHint}>{t('settings.configHint')}</p>
      </header>

      {configQuery.isPending ? (
        <p className={styles.muted} data-testid="config-loading">
          {t('settings.configLoading')}
        </p>
      ) : null}

      {configQuery.isError ? (
        <div className={styles.errorBox} data-testid="config-error">
          <p>{t('settings.configError')}</p>
          <button
            type="button"
            className={styles.secondaryButton}
            onClick={() => {
              void configQuery.refetch()
            }}
          >
            {t('common.retry')}
          </button>
        </div>
      ) : null}

      {configQuery.isSuccess ? (
        Object.keys(configQuery.data).length === 0 ? (
          <p className={styles.muted}>{t('settings.configEmpty')}</p>
        ) : (
          <div className={styles.configPanel}>
            {Object.entries(configQuery.data).map(([section, value]) => (
              <article
                key={section}
                className={styles.configSection}
                data-testid={`config-section-${section}`}
              >
                <h3 className={styles.configSectionTitle}>{section}</h3>
                {isPlainObject(value) ? (
                  <ConfigTree data={value} pathPrefix={section} />
                ) : (
                  <p className={styles.configValue}>
                    {formatConfigValue(value)}
                  </p>
                )}
              </article>
            ))}
          </div>
        )
      ) : null}
    </section>
  )
}
