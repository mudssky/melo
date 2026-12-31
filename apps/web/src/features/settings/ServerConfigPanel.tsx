import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Database,
  FileCode2,
  FolderCog,
  RotateCcw,
  Save,
  Server,
  ShieldCheck,
} from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema'

type ConfigLocationSource = components['schemas']['ConfigLocationSource']
type ConfigValueSource = components['schemas']['ConfigValueSource']
type AssetSourcePriority = components['schemas']['AssetSourcePriority']
type ServerRuntimeConfig = components['schemas']['ServerRuntimeConfig']

interface ServerConfigPanelProps {
  onNotify: (msg: string) => void
}

/**
 * 将后端配置文件路径来源枚举转换为中文可读标签。
 *
 * # 参数
 * - `source`：配置文件路径来源枚举
 *
 * # 返回值
 * - `string`：中文来源标签
 */
export function formatConfigLocationSource(
  source: ConfigLocationSource,
): string {
  switch (source) {
    case 'env_config_path':
      return 'MELO_CONFIG_PATH'
    case 'env_config':
      return 'MELO_CONFIG'
    case 'env_data_dir':
      return 'MELO_DATA_DIR'
    case 'user_config_dir':
      return '默认配置目录'
    case 'explicit_path':
      return '显式路径'
    default:
      return '默认配置'
  }
}

function SourcePill({ source }: { source: ConfigValueSource }) {
  const isSqlite = source === 'sqlite'
  return (
    <span
      className="rounded px-1.5 py-0.5 text-[10px] font-medium"
      style={{
        background: isSqlite ? 'var(--accent-soft)' : 'var(--bg-elevated)',
        color: isSqlite ? 'var(--accent-primary)' : 'var(--text-muted)',
      }}
    >
      {isSqlite ? 'SQLite 运行态' : 'config.toml'}
    </span>
  )
}

/**
 * 设置页「服务端配置与运行态」管理卡片：
 * - 透明展示服务端实际加载的 `config.toml` 路径、来源与文件存在状态、数据目录及数据库路径；
 * - 支持在线修改热生效的服务端运行态参数（全局默认只读保护、启动自动扫描、定时扫描间隔、扫描并发度、Sidecar 读取优先级），
 *   持久化在 SQLite 中，重启不丢且绝不反向覆写磁盘上的 `config.toml`；
 * - 提供一键恢复回落 `config.toml` 与按需展开的脱敏完整生效配置预览。
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function ServerConfigPanel({ onNotify }: ServerConfigPanelProps) {
  const queryClient = useQueryClient()
  const [defaultReadOnly, setDefaultReadOnly] = useState(false)
  const [scanOnStartup, setScanOnStartup] = useState(false)
  const [scanIntervalMinutes, setScanIntervalMinutes] = useState(0)
  const [scanConcurrency, setScanConcurrency] = useState(4)
  const [sidecarPriority, setSidecarPriority] =
    useState<AssetSourcePriority>('sidecar_first')
  const [dirty, setDirty] = useState(false)
  const [inspectOpen, setInspectOpen] = useState(false)

  const { data: runtimeCfg, isLoading } = useQuery({
    queryKey: ['system-runtime-config'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/system/runtime-config')
      return unwrapApiData(resp)
    },
  })

  const { data: fullConfig, isLoading: fullConfigLoading } = useQuery({
    queryKey: ['system-config-full'],
    enabled: inspectOpen,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/system/config')
      return unwrapApiData(resp)
    },
  })

  const syncFormFromServer = useCallback((cfg: ServerRuntimeConfig) => {
    setDefaultReadOnly(cfg.default_read_only)
    setScanOnStartup(cfg.scan_on_startup)
    setScanIntervalMinutes(cfg.scan_interval_minutes)
    setScanConcurrency(cfg.scan_concurrency)
    setSidecarPriority(cfg.sidecar_priority)
    setDirty(false)
  }, [])

  useEffect(() => {
    if (runtimeCfg && !dirty) {
      syncFormFromServer(runtimeCfg)
    }
  }, [runtimeCfg, dirty, syncFormFromServer])

  const saveMutation = useMutation({
    mutationFn: async (resetToFile: boolean) => {
      const api = createApiClient()
      const resp = await api.PUT('/api/system/runtime-config', {
        body: resetToFile
          ? { reset_to_file: true }
          : {
              reset_to_file: false,
              default_read_only: defaultReadOnly,
              scan_on_startup: scanOnStartup,
              scan_interval_minutes: Math.max(
                0,
                Math.floor(scanIntervalMinutes),
              ),
              scan_concurrency: Math.min(
                16,
                Math.max(1, Math.floor(scanConcurrency)),
              ),
              sidecar_priority: sidecarPriority,
            },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (updated, resetToFile) => {
      syncFormFromServer(updated)
      void queryClient.invalidateQueries({
        queryKey: ['system-runtime-config'],
      })
      void queryClient.invalidateQueries({ queryKey: ['system-config-full'] })
      void queryClient.invalidateQueries({ queryKey: ['library-duplicates'] })
      void queryClient.invalidateQueries({ queryKey: ['jobloom-summary'] })
      onNotify(
        resetToFile
          ? '✓ 已清除 SQLite 运行态覆盖，全部参数已回落 config.toml'
          : '✓ 服务端运行态配置已保存并热生效（重启后保持）',
      )
    },
    onError: (err) => {
      onNotify(
        `保存服务端配置失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const handleCopy = useCallback(
    async (label: string, text: string) => {
      try {
        await navigator.clipboard.writeText(text)
        onNotify(`已复制${label}：${text}`)
      } catch {
        onNotify('复制失败，请手动选中路径复制')
      }
    },
    [onNotify],
  )

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* 标题栏 */}
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <Server
              className="h-4 w-4 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span className="font-semibold">服务端配置与运行态</span>
            <span
              className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px]"
              style={{
                background: 'rgba(16, 185, 129, 0.12)',
                color: '#059669',
              }}
            >
              <ShieldCheck className="h-3 w-3" />
              热生效 · 重启持久 · 不改写 config.toml
            </span>
          </div>
          <p
            className="mt-1 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            引导参数（端口、鉴权、初始种子目录）由服务端配置文件加载；运行态可变参数与单目录读写权限持久化在
            SQLite，重启后不会被 config.toml 覆写。
          </p>
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {runtimeCfg?.has_runtime_overrides && (
            <button
              type="button"
              disabled={saveMutation.isPending}
              onClick={() => saveMutation.mutate(true)}
              className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-45"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <RotateCcw className="h-3.5 w-3.5" />
              <span>回落 config.toml</span>
            </button>
          )}
          <button
            type="button"
            disabled={!dirty || saveMutation.isPending || isLoading}
            onClick={() => saveMutation.mutate(false)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Save className="h-3.5 w-3.5" />
            <span>{saveMutation.isPending ? '保存中…' : '保存运行态配置'}</span>
          </button>
        </div>
      </div>

      {/* 服务端实际生效路径摘要 */}
      {isLoading || !runtimeCfg ? (
        <div
          className="mt-3 rounded-lg border p-3 text-xs"
          style={{
            background: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          正在读取服务端配置与路径信息…
        </div>
      ) : (
        <>
          <div
            className="mt-3 grid gap-2 rounded-lg border p-3 text-xs md:grid-cols-3"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-1.5">
                <FileCode2
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--text-muted)' }}
                />
                <span style={{ color: 'var(--text-secondary)' }}>配置文件</span>
                <span
                  className="rounded px-1.5 py-0.5 text-[10px]"
                  style={{
                    background: 'var(--accent-soft)',
                    color: 'var(--accent-primary)',
                  }}
                >
                  {formatConfigLocationSource(runtimeCfg.paths.config_source)}
                </span>
                <span
                  className="rounded px-1.5 py-0.5 text-[10px]"
                  style={{
                    background: runtimeCfg.paths.config_exists
                      ? 'rgba(16, 185, 129, 0.12)'
                      : 'var(--bg-elevated)',
                    color: runtimeCfg.paths.config_exists
                      ? '#059669'
                      : 'var(--text-muted)',
                  }}
                >
                  {runtimeCfg.paths.config_exists ? '已加载' : '未创建·默认'}
                </span>
              </div>
              <div className="mt-1 flex items-center gap-1">
                <span className="truncate font-mono text-[11px]">
                  {runtimeCfg.paths.config_path}
                </span>
                <button
                  type="button"
                  aria-label="复制配置文件路径"
                  onClick={() =>
                    void handleCopy(
                      '配置文件路径',
                      runtimeCfg.paths.config_path,
                    )
                  }
                  className="shrink-0 rounded p-0.5 hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Copy className="h-3 w-3" />
                </button>
              </div>
            </div>

            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <FolderCog
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--text-muted)' }}
                />
                <span style={{ color: 'var(--text-secondary)' }}>数据目录</span>
              </div>
              <div className="mt-1 flex items-center gap-1">
                <span className="truncate font-mono text-[11px]">
                  {runtimeCfg.paths.data_dir}
                </span>
                <button
                  type="button"
                  aria-label="复制数据目录路径"
                  onClick={() =>
                    void handleCopy('数据目录路径', runtimeCfg.paths.data_dir)
                  }
                  className="shrink-0 rounded p-0.5 hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Copy className="h-3 w-3" />
                </button>
              </div>
            </div>

            <div className="min-w-0">
              <div className="flex items-center gap-1.5">
                <Database
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--text-muted)' }}
                />
                <span style={{ color: 'var(--text-secondary)' }}>数据库</span>
              </div>
              <div className="mt-1 flex items-center gap-1">
                <span className="truncate font-mono text-[11px]">
                  {runtimeCfg.paths.database_path}
                </span>
                <button
                  type="button"
                  aria-label="复制数据库路径"
                  onClick={() =>
                    void handleCopy(
                      '数据库路径',
                      runtimeCfg.paths.database_path,
                    )
                  }
                  className="shrink-0 rounded p-0.5 hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Copy className="h-3 w-3" />
                </button>
              </div>
            </div>
          </div>

          {/* 运行态热生效开关与参数 */}
          <div className="mt-3 grid gap-3 text-xs md:grid-cols-2">
            {/* 默认只读保护 */}
            <label
              className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border p-3"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="min-w-0 space-y-1">
                <div className="flex flex-wrap items-center gap-1.5 font-medium">
                  <span>未归属目录默认只读保护</span>
                  <SourcePill source={runtimeCfg.default_read_only_source} />
                </div>
                <p
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  已注册的曲库根目录各自以「解锁写回 /
                  只读保护」为准；此处仅兜底未归属路径与新目录默认保护。
                </p>
              </div>
              <input
                type="checkbox"
                checked={defaultReadOnly}
                onChange={(e) => {
                  setDefaultReadOnly(e.target.checked)
                  setDirty(true)
                }}
                aria-label="未归属目录默认只读保护"
                className="mt-0.5 h-4 w-4 shrink-0 accent-[var(--accent-primary)]"
              />
            </label>

            {/* 启动自动增量扫描 */}
            <label
              className="flex cursor-pointer items-start justify-between gap-3 rounded-lg border p-3"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="min-w-0 space-y-1">
                <div className="flex flex-wrap items-center gap-1.5 font-medium">
                  <span>服务启动后自动增量扫描</span>
                  <SourcePill source={runtimeCfg.scan_on_startup_source} />
                </div>
                <p
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  daemon
                  启动时后台快速核对已启用目录的新增与变更曲目（下次重启生效）。
                </p>
              </div>
              <input
                type="checkbox"
                checked={scanOnStartup}
                onChange={(e) => {
                  setScanOnStartup(e.target.checked)
                  setDirty(true)
                }}
                aria-label="服务启动后自动增量扫描"
                className="mt-0.5 h-4 w-4 shrink-0 accent-[var(--accent-primary)]"
              />
            </label>

            {/* 定时增量扫描间隔 */}
            <div
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border p-3"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="min-w-0 space-y-0.5">
                <div className="flex flex-wrap items-center gap-1.5 font-medium">
                  <span>定时增量扫描间隔（分钟）</span>
                  <SourcePill
                    source={runtimeCfg.scan_interval_minutes_source}
                  />
                </div>
                <p
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  设为 0 表示关闭定时扫描；保存后无需重启立即生效。
                </p>
              </div>
              <input
                type="number"
                min={0}
                max={10080}
                step={5}
                value={scanIntervalMinutes}
                onChange={(e) => {
                  setScanIntervalMinutes(Number(e.target.value))
                  setDirty(true)
                }}
                aria-label="定时增量扫描间隔（分钟）"
                className="font-mono-num h-8 w-24 rounded-md border px-2 text-right text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>

            {/* 扫描并发度与 Sidecar 读取优先级 */}
            <div
              className="flex flex-wrap items-center justify-between gap-3 rounded-lg border p-3"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="space-y-1">
                <div className="flex flex-wrap items-center gap-1.5 font-medium">
                  <span>扫描并发 / 资源读取优先级</span>
                  <SourcePill
                    source={
                      runtimeCfg.scan_concurrency_source === 'sqlite' ||
                      runtimeCfg.sidecar_priority_source === 'sqlite'
                        ? 'sqlite'
                        : 'config_file'
                    }
                  />
                </div>
                <p
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  控制标签解析线程数（1~16）及封面/歌词读取顺序。
                </p>
              </div>
              <div className="flex items-center gap-2">
                <input
                  type="number"
                  min={1}
                  max={16}
                  value={scanConcurrency}
                  onChange={(e) => {
                    setScanConcurrency(Number(e.target.value))
                    setDirty(true)
                  }}
                  aria-label="扫描并发度"
                  title="扫描并发线程数（1~16）"
                  className="font-mono-num h-8 w-16 rounded-md border px-2 text-right text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
                <select
                  value={sidecarPriority}
                  onChange={(e) => {
                    setSidecarPriority(e.target.value as AssetSourcePriority)
                    setDirty(true)
                  }}
                  aria-label="封面与歌词读取优先级"
                  className="h-8 rounded-md border px-2 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                >
                  <option value="sidecar_first">外置 Sidecar 优先</option>
                  <option value="embedded_first">音频内嵌优先</option>
                </select>
              </div>
            </div>
          </div>

          {/* 折叠区：查看完整脱敏生效配置 */}
          <div className="mt-3">
            <button
              type="button"
              onClick={() => setInspectOpen((prev) => !prev)}
              className="inline-flex items-center gap-1 text-xs hover:underline"
              style={{ color: 'var(--text-secondary)' }}
            >
              {inspectOpen ? (
                <ChevronDown className="h-3.5 w-3.5" />
              ) : (
                <ChevronRight className="h-3.5 w-3.5" />
              )}
              <span>查看完整服务端生效配置（已脱敏 JSON）</span>
            </button>
            {inspectOpen && (
              <pre
                className="mt-2 max-h-64 overflow-auto rounded-lg border p-3 font-mono text-[11px]"
                style={{
                  background: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                {fullConfigLoading
                  ? '正在加载完整配置快照…'
                  : JSON.stringify(fullConfig ?? {}, null, 2)}
              </pre>
            )}
          </div>
        </>
      )}
    </div>
  )
}
