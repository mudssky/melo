import { type AppLocale, useT } from '@/i18n'

import styles from './SettingsPage.module.css'

const OPTIONS: Array<{ value: AppLocale; labelKey: 'localeZh' | 'localeEn' }> =
  [
    { value: 'zh-CN', labelKey: 'localeZh' },
    { value: 'en', labelKey: 'localeEn' },
  ]

/**
 * 界面语言切换：zh-CN / en，写入 localStorage `melo.locale`。
 *
 * @returns 语言切换节点
 */
export function LocaleSwitch() {
  const { t, locale, setLocale } = useT('settings')

  return (
    <section className={styles.section} data-testid="locale-switch">
      <header className={styles.sectionHeader}>
        <h2 className={styles.sectionTitle}>{t('locale')}</h2>
        <p className={styles.sectionHint}>{t('localeHint')}</p>
      </header>

      <fieldset className={styles.localeRow}>
        <legend className={styles.srOnly}>{t('locale')}</legend>
        {OPTIONS.map((option) => {
          const active = option.value === locale
          return (
            <button
              key={option.value}
              type="button"
              className={
                active ? styles.localeButtonActive : styles.localeButton
              }
              aria-pressed={active}
              data-testid={`locale-option-${option.value}`}
              onClick={() => {
                setLocale(option.value)
              }}
            >
              {t(option.labelKey)}
            </button>
          )
        })}
      </fieldset>
    </section>
  )
}
