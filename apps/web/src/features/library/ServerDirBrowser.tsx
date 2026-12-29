import { useQuery } from '@tanstack/react-query'
import { ArrowUp, Folder, Music } from 'lucide-react'
import { useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'

interface ServerDirBrowserProps {
  onSelectPath: (path: string) => void
}

/**
 * 服务端文件系统目录浏览器：允许用户在授权根路径下逐层浏览并点选曲库目录。
 *
 * # 参数
 * - `onSelectPath`：选定目录后的回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function ServerDirBrowser({ onSelectPath }: ServerDirBrowserProps) {
  const [browsePath, setBrowsePath] = useState<string>('')

  const {
    data: browseData,
    isFetching: browseLoading,
    error: browseError,
  } = useQuery({
    queryKey: ['system-fs-browse', browsePath],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/system/fs/browse', {
        params: { query: browsePath ? { path: browsePath } : {} },
      })
      return unwrapApiData(resp)
    },
  })

  return (
    <div
      className="mt-2.5 rounded-lg border p-2.5 text-xs"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 items-center gap-1.5">
          {browseData?.parent_path != null && (
            <button
              type="button"
              onClick={() => setBrowsePath(browseData.parent_path ?? '')}
              className="inline-flex h-6 items-center gap-1 rounded border px-2 text-[11px] hover:bg-[var(--bg-hover)]"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <ArrowUp className="h-3 w-3" />
              <span>上级</span>
            </button>
          )}
          <span
            className="truncate font-mono text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            {browseData?.current_path || '允许浏览的根目录'}
          </span>
        </div>
        {browseData?.current_path && (
          <button
            type="button"
            onClick={() => onSelectPath(browseData.current_path)}
            className="rounded px-2.5 py-1 text-[11px] font-medium"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            选定当前目录
          </button>
        )}
      </div>

      {browseLoading ? (
        <div
          className="py-3 text-center"
          style={{ color: 'var(--text-muted)' }}
        >
          正在读取服务端目录…
        </div>
      ) : browseError ? (
        <div className="py-2 text-red-500">
          目录读取失败：
          {browseError instanceof Error
            ? browseError.message
            : String(browseError)}
        </div>
      ) : (browseData?.entries ?? []).length === 0 ? (
        <div className="py-2" style={{ color: 'var(--text-muted)' }}>
          当前目录下无可见子目录（可直接点击右上角「选定当前目录」）。
        </div>
      ) : (
        <div className="grid max-h-44 grid-cols-1 gap-1 overflow-y-auto sm:grid-cols-2">
          {(browseData?.entries ?? []).map((entry) => (
            <div
              key={entry.path}
              className="flex items-center justify-between gap-2 rounded border px-2 py-1.5 hover:bg-[var(--bg-hover)]"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <button
                type="button"
                onClick={() => setBrowsePath(entry.path)}
                className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
              >
                <Folder
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span className="truncate">{entry.name}</span>
                {entry.has_audio_hint && (
                  <Music
                    className="h-3 w-3 shrink-0"
                    style={{ color: 'var(--signal-exclusive)' }}
                    aria-label="包含音频文件"
                  />
                )}
              </button>
              <button
                type="button"
                onClick={() => onSelectPath(entry.path)}
                className="shrink-0 rounded border px-1.5 py-0.5 text-[10px]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                选择
              </button>
            </div>
          ))}
        </div>
      )}
    </div>
  )
}
