import { useMutation, useQueryClient } from '@tanstack/react-query'
import { KeyRound, Save, Trash2, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import {
  createApiClient,
  type PluginConfigField,
  type PluginSummary,
  unwrapApiData,
} from '../../api/client'
import { ModalShell } from '../../components/MotionPrimitives'
import { getErrorMessage } from '../../lib/format'

interface PluginConfigModalProps {
  plugin: PluginSummary | null
  onClose: () => void
  onNotify: (msg: string) => void
}

/**
 * 基于插件 `manifest.json#config_schema` 自动生成的动态配置弹窗：
 * - `secret` 字段永不回显明文；未输入新值时传 `null` 保留已存凭据，点击「清空凭据」显式传空串清除；
 * - 支持 `text` / `secret` / `select` / `boolean` 四类声明式字段。
 *
 * # 参数
 * - `plugin`：当前正在配置的插件摘要（`null` 时关闭）
 * - `onClose`：关闭弹窗回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PluginConfigModal({
  plugin,
  onClose,
  onNotify,
}: PluginConfigModalProps) {
  const queryClient = useQueryClient()
  const [draft, setDraft] = useState<Record<string, string | boolean>>({})
  const [clearedSecrets, setClearedSecrets] = useState<Record<string, boolean>>(
    {},
  )

  useEffect(() => {
    if (!plugin) return
    const nextDraft: Record<string, string | boolean> = {}
    const values = (plugin.config_values ?? {}) as Record<string, unknown>
    for (const field of plugin.config_schema ?? []) {
      const current = values[field.key]
      if (field.type === 'boolean') {
        nextDraft[field.key] =
          typeof current === 'boolean'
            ? current
            : typeof field.default === 'boolean'
              ? field.default
              : false
      } else if (field.type === 'secret') {
        nextDraft[field.key] = ''
      } else {
        nextDraft[field.key] =
          typeof current === 'string'
            ? current
            : typeof field.default === 'string'
              ? field.default
              : ''
      }
    }
    setDraft(nextDraft)
    setClearedSecrets({})
  }, [plugin])

  const saveMutation = useMutation({
    mutationFn: async () => {
      if (!plugin) throw new Error('未选择插件')
      const configPatch: Record<string, unknown> = {}
      const configuredSecrets = new Set(plugin.configured_secret_keys ?? [])

      for (const field of plugin.config_schema ?? []) {
        const val = draft[field.key]
        if (field.type === 'secret') {
          const text = typeof val === 'string' ? val.trim() : ''
          if (clearedSecrets[field.key]) {
            configPatch[field.key] = ''
          } else if (text.length > 0) {
            configPatch[field.key] = text
          } else if (configuredSecrets.has(field.key)) {
            configPatch[field.key] = null
          }
        } else if (field.type === 'boolean') {
          configPatch[field.key] = Boolean(val)
        } else {
          configPatch[field.key] = typeof val === 'string' ? val.trim() : ''
        }
      }

      const api = createApiClient()
      const resp = await api.PUT('/api/plugins/{id}/state', {
        params: { path: { id: plugin.id } },
        body: { config: configPatch },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (updated) => {
      void queryClient.invalidateQueries({ queryKey: ['plugins-list'] })
      onNotify(`✓ 已保存插件「${updated.name}」配置`)
      onClose()
    },
    onError: (err) => {
      onNotify(`保存插件配置失败：${getErrorMessage(err)}`)
    },
  })

  const configuredSecrets = new Set(plugin?.configured_secret_keys ?? [])
  const schema = plugin?.config_schema ?? []

  return (
    <ModalShell
      open={plugin != null}
      onClose={onClose}
      ariaLabel={plugin ? `配置插件 ${plugin.name}` : '插件配置'}
      backdropAriaLabel="关闭插件配置弹窗"
      zIndexClassName="z-50"
      panelClassName="flex max-h-[82vh] w-full max-w-lg flex-col overflow-hidden rounded-2xl border shadow-2xl"
      panelStyle={{ background: 'var(--bg-canvas)' }}
    >
      <div
        className="flex items-center justify-between border-b px-4 py-3"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="min-w-0">
          <div className="truncate font-semibold">
            {plugin ? `${plugin.name} · 插件配置` : '插件配置'}
          </div>
          <div
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            凭据仅保存在本机 SQLite，接口永不回显明文且日志自动打码
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="关闭配置弹窗"
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault()
          saveMutation.mutate()
        }}
        className="flex flex-1 flex-col gap-3 overflow-y-auto p-4"
      >
        {schema.map((field: PluginConfigField) => {
          const isSecretConfigured =
            field.type === 'secret' &&
            configuredSecrets.has(field.key) &&
            !clearedSecrets[field.key]

          return (
            <div key={field.key} className="space-y-1">
              <div className="flex items-center justify-between gap-2">
                <label
                  htmlFor={`plugin-cfg-${field.key}`}
                  className="text-xs font-medium"
                >
                  {field.label}
                  {field.required && (
                    <span className="ml-1 text-red-500">*</span>
                  )}
                </label>
                {field.type === 'secret' &&
                  configuredSecrets.has(field.key) && (
                    <button
                      type="button"
                      onClick={() => {
                        setClearedSecrets((prev) => ({
                          ...prev,
                          [field.key]: !prev[field.key],
                        }))
                        setDraft((prev) => ({ ...prev, [field.key]: '' }))
                      }}
                      className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] transition hover:bg-[var(--bg-hover)]"
                      style={{
                        color: clearedSecrets[field.key]
                          ? 'var(--accent-primary)'
                          : 'var(--text-secondary)',
                      }}
                    >
                      <Trash2 className="h-3 w-3" />
                      {clearedSecrets[field.key] ? '撤销清空' : '清空已存凭据'}
                    </button>
                  )}
              </div>

              {field.type === 'boolean' ? (
                <label className="flex cursor-pointer items-center gap-2 text-xs">
                  <input
                    id={`plugin-cfg-${field.key}`}
                    type="checkbox"
                    checked={Boolean(draft[field.key])}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        [field.key]: e.target.checked,
                      }))
                    }
                    className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
                  />
                  <span style={{ color: 'var(--text-secondary)' }}>
                    {field.description || '启用此选项'}
                  </span>
                </label>
              ) : field.type === 'select' ? (
                <select
                  id={`plugin-cfg-${field.key}`}
                  value={String(draft[field.key] ?? '')}
                  onChange={(e) =>
                    setDraft((prev) => ({
                      ...prev,
                      [field.key]: e.target.value,
                    }))
                  }
                  className="h-8 w-full rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                >
                  {(field.options ?? []).map((opt) => (
                    <option key={opt.value} value={opt.value}>
                      {opt.label}
                    </option>
                  ))}
                </select>
              ) : (
                <div className="relative flex items-center">
                  {field.type === 'secret' && (
                    <KeyRound
                      className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
                      style={{ color: 'var(--text-muted)' }}
                    />
                  )}
                  <input
                    id={`plugin-cfg-${field.key}`}
                    type={field.type === 'secret' ? 'password' : 'text'}
                    autoComplete="off"
                    value={String(draft[field.key] ?? '')}
                    disabled={Boolean(clearedSecrets[field.key])}
                    onChange={(e) =>
                      setDraft((prev) => ({
                        ...prev,
                        [field.key]: e.target.value,
                      }))
                    }
                    placeholder={
                      clearedSecrets[field.key]
                        ? '保存后将清空已存凭据'
                        : isSecretConfigured
                          ? '已配置（留空保持不变，输入新值可覆盖）'
                          : field.description || `请输入 ${field.label}`
                    }
                    className={`h-8 w-full rounded-md border pr-2.5 text-xs outline-none focus:border-[var(--accent-primary)] disabled:opacity-50 ${
                      field.type === 'secret' ? 'pl-8' : 'pl-2.5'
                    }`}
                    style={{
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  />
                </div>
              )}

              {field.type !== 'boolean' && field.description && (
                <p
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {field.description}
                </p>
              )}
            </div>
          )
        })}

        <div
          className="mt-2 flex items-center justify-end gap-2 border-t pt-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <button
            type="button"
            onClick={onClose}
            className="h-8 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            取消
          </button>
          <button
            type="submit"
            disabled={saveMutation.isPending}
            className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium disabled:opacity-50"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Save className="h-3.5 w-3.5" />
            {saveMutation.isPending ? '保存中…' : '保存配置'}
          </button>
        </div>
      </form>
    </ModalShell>
  )
}
