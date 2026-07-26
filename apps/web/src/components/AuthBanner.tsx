import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'

import { isUnauthorizedFlagSet, subscribeUnauthorized } from '@/api/client'
import { useT } from '@/i18n'

import styles from './AuthBanner.module.css'

/**
 * 全局 401 引导横幅：提示前往设置配置 API Token。
 * 不展示任何 token 明文。
 *
 * @returns 横幅节点或 null
 */
export function AuthBanner() {
  const { t } = useT('settings')
  const [visible, setVisible] = useState(() => isUnauthorizedFlagSet())

  useEffect(() => {
    return subscribeUnauthorized(() => {
      setVisible(true)
    })
  }, [])

  if (!visible) {
    return null
  }

  return (
    <div
      className={styles.banner}
      role="alert"
      data-testid="auth-unauthorized-banner"
    >
      <span>{t('unauthorizedBanner')}</span>
      <Link
        className={styles.action}
        to="/settings"
        data-testid="auth-unauthorized-settings-link"
        onClick={() => {
          setVisible(false)
        }}
      >
        {t('unauthorizedBannerAction')}
      </Link>
      <button
        type="button"
        className={styles.dismiss}
        aria-label={t('unauthorizedBannerAction')}
        data-testid="auth-unauthorized-dismiss"
        onClick={() => {
          setVisible(false)
        }}
      >
        ×
      </button>
    </div>
  )
}
