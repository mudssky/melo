import { ConnectionBadge } from '@/components/ConnectionBadge'
import { useT } from '@/i18n'

import { ConfigReadonly } from './ConfigReadonly'
import { ConnectionForm } from './ConnectionForm'
import { LocaleSwitch } from './LocaleSwitch'
import { PlaybackOutputForm } from './PlaybackOutputForm'
import styles from './SettingsPage.module.css'

/**
 * 设置页：连接配置、语言切换、只读 daemon 配置、主题占位。
 *
 * @returns 设置页节点
 */
export function SettingsPage() {
  const { t } = useT('settings')

  return (
    <section className={styles.page} data-testid="settings-page">
      <header className={styles.pageHeader}>
        <h1 className={styles.pageTitle}>{t('title')}</h1>
        <ConnectionBadge />
      </header>

      <ConnectionForm />
      <PlaybackOutputForm />
      <LocaleSwitch />
      <ConfigReadonly />

      <section className={styles.section} data-testid="theme-placeholder">
        <header className={styles.sectionHeader}>
          <h2 className={styles.sectionTitle}>{t('theme')}</h2>
          <p className={styles.sectionHint}>{t('themeDarkOnly')}</p>
        </header>
      </section>
    </section>
  )
}
