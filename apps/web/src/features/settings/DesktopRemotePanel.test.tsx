import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type {
  DesktopPrefs,
  OfflineMigrationReport,
  OfflineTrackEntry,
  RemoteConnectionTestResult,
  RemoteServerProfile,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { usePlayerStore } from '../player/playerStore'
import { DesktopRemotePanel } from './DesktopRemotePanel'

const mockSetApiBaseUrl = vi.fn()
const mockSetApiToken = vi.fn()
const mockGetDesktopPrefs = vi.fn<() => Promise<DesktopPrefs | null>>()
const mockUpsertRemoteProfile = vi.fn()
const mockDeleteRemoteProfile = vi.fn()
const mockSetConnectionMode = vi.fn()
const mockSetAutoCacheMode = vi.fn()
const mockListOfflineTracks = vi.fn<() => Promise<OfflineTrackEntry[]>>()
const mockPickMusicFolder = vi.fn<() => Promise<string | null>>()
const mockMigrateOfflineCache =
  vi.fn<() => Promise<OfflineMigrationReport | null>>()
const mockRefreshNativeDevice = vi.fn().mockResolvedValue({
  status: null,
  devices: [],
})
const mockTestRemoteConnection =
  vi.fn<
    (
      baseUrl: string,
      token: string,
    ) => Promise<RemoteConnectionTestResult | null>
  >()

vi.mock('../../api/client', () => ({
  createApiClient: () => ({
    POST: vi.fn().mockResolvedValue({ data: { data: { started: true } } }),
  }),
  isTauriDesktop: () => true,
  setApiBaseUrl: (...args: unknown[]) => mockSetApiBaseUrl(...args),
  setApiToken: (...args: unknown[]) => mockSetApiToken(...args),
  unwrapApiData: <T,>(resp: { data?: { data?: T } }) => resp.data?.data,
}))

vi.mock('../../desktop/bridge', () => ({
  clearDesktopAutoCache: vi.fn().mockResolvedValue(0),
  deleteDesktopRemoteProfile: (...args: unknown[]) =>
    mockDeleteRemoteProfile(...args),
  exportDesktopOfflineTrack: vi.fn().mockResolvedValue(null),
  flushDesktopOfflinePlayEvents: vi.fn().mockResolvedValue(null),
  getDesktopDaemonBaseUrl: vi.fn().mockResolvedValue('http://127.0.0.1:38123'),
  getDesktopOfflineCacheSummary: vi.fn().mockResolvedValue({
    profile_id: 'srv-nas',
    cache_dir: '/tmp/melo/profiles/srv-nas',
    total_tracks: 2,
    auto_tracks: 1,
    pinned_tracks: 1,
    auto_bytes: 5 * 1024 * 1024,
    pinned_bytes: 30 * 1024 * 1024,
    artwork_bytes: 1024,
    lyrics_bytes: 512,
    max_auto_cache_bytes: 2 * 1024 * 1024 * 1024,
    pending_play_events: 0,
  }),
  getDesktopPrefs: () => mockGetDesktopPrefs(),
  listDesktopOfflineTracks: () => mockListOfflineTracks(),
  migrateDesktopOfflineCacheToLocal: (...args: unknown[]) =>
    mockMigrateOfflineCache(...(args as [])),
  pickDesktopMusicFolder: () => mockPickMusicFolder(),
  refreshDesktopNativeAudioDevice: (...args: unknown[]) =>
    mockRefreshNativeDevice(...args),
  revealDesktopOfflineTrack: vi.fn().mockResolvedValue(undefined),
  setDesktopAutoCacheMode: (...args: unknown[]) =>
    mockSetAutoCacheMode(...args),
  setDesktopConnectionMode: (...args: unknown[]) =>
    mockSetConnectionMode(...args),
  setDesktopOfflinePinned: vi.fn().mockResolvedValue(null),
  testDesktopRemoteConnection: (baseUrl: string, token: string) =>
    mockTestRemoteConnection(baseUrl, token),
  upsertDesktopRemoteProfile: (...args: unknown[]) =>
    mockUpsertRemoteProfile(...args),
}))

const sampleProfile: RemoteServerProfile = {
  id: 'srv-nas',
  name: '家庭 NAS',
  base_url: 'http://melo.example.local',
  token: 'demo-secret-key',
  cache_quality: 'original',
  cache_format: 'original',
  max_auto_cache_bytes: 2 * 1024 * 1024 * 1024,
  auto_cache_mode: 'auto',
}

const samplePrefs: DesktopPrefs = {
  close_to_tray: true,
  window_memory_policy: 'hide_to_tray',
  idle_destroy_minutes: 15,
  close_lyrics_on_webui_mode: false,
  connection_mode: 'remote',
  active_profile_id: 'srv-nas',
  remote_profiles: [sampleProfile],
  main_bounds: null,
  mini_position: null,
  lyrics_position: null,
  lyrics_bounds: null,
  auto_cache_mode: 'auto',
}

const sampleOfflineTracks: OfflineTrackEntry[] = [
  {
    cache_key: 'h1_original_orig',
    song_id: 1,
    audio_hash: 'h1',
    title: '晴天',
    artist: '周杰伦',
    album: '叶惠美',
    duration_seconds: 269,
    quality: 'original',
    format: 'original',
    audio_rel_path: 'audio/h1_original_orig.flac',
    audio_bytes: 30 * 1024 * 1024,
    artwork_rel_path: 'artwork/a1.jpg',
    lyrics_rel_path: 'lyrics/h1.lrc',
    pinned: true,
    last_accessed_ms: 2000,
    cached_at_ms: 1000,
  },
  {
    cache_key: 'h2_high_m4a',
    song_id: 2,
    audio_hash: 'h2',
    title: '七里香',
    artist: '周杰伦',
    album: '七里香',
    duration_seconds: 299,
    quality: 'high',
    format: 'm4a',
    audio_rel_path: 'audio/h2_high_m4a.m4a',
    audio_bytes: 5 * 1024 * 1024,
    artwork_rel_path: null,
    lyrics_rel_path: null,
    pinned: false,
    last_accessed_ms: 1500,
    cached_at_ms: 1000,
  },
]

function renderPanel(onNotify = vi.fn()) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={qc}>
      <DesktopRemotePanel onNotify={onNotify} />
    </QueryClientProvider>,
  )
}

describe('DesktopRemotePanel edit, test connection & diagnostics', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGetDesktopPrefs.mockResolvedValue(samplePrefs)
    mockListOfflineTracks.mockResolvedValue([])
    mockPickMusicFolder.mockResolvedValue(null)
    mockSetAutoCacheMode.mockResolvedValue(samplePrefs)
    mockMigrateOfflineCache.mockResolvedValue(null)
    useDesktopOfflineStore.setState({
      connectionMode: 'remote',
      activeProfileId: 'srv-nas',
      activeProfileName: '家庭 NAS',
      offlineMode: false,
      connectionDiagnostic: null,
      connectionRevision: 0,
      pendingPlayEventsCount: 0,
    })
  })

  afterEach(() => {
    cleanup()
  })

  it('远端连接被 CORS 403 拦截时展示明确诊断、修复建议并支持复制配置片段', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.assign(navigator, { clipboard: { writeText } })
    const onNotify = vi.fn()

    useDesktopOfflineStore.setState({
      offlineMode: true,
      connectionDiagnostic: {
        ok: false,
        code: 'cors_blocked',
        summary: '服务端拦截了桌面端跨域请求（HTTP 403）',
        detail:
          '服务端已连通（v2.4.1，12ms），但未放行桌面端来源 tauri://localhost。',
        suggestion: '请升级服务端或添加 cors_origins 配置后重启。',
        cors_config_snippet:
          '[daemon]\ncors_origins = ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"]',
        http_status: 403,
        server_version: '2.4.1',
        latency_ms: 12,
        auth_required: null,
        cors_ok: false,
      },
    })

    renderPanel(onNotify)

    await screen.findByText('服务端拦截了桌面端跨域请求（HTTP 403）')
    expect(screen.getByText(/请升级服务端或添加 cors_origins/)).toBeTruthy()
    expect(
      screen.getByText(/cors_origins = \["tauri:\/\/localhost"/),
    ).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '复制配置' }))
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith(
        expect.stringContaining('cors_origins'),
      )
      expect(onNotify).toHaveBeenCalledWith(
        '✓ 已复制服务端 cors_origins 配置片段',
      )
    })
  })

  it('支持编辑已有远端档案、按原 id 覆写并即时刷新激活中的运行时配置', async () => {
    const updatedProfile: RemoteServerProfile = {
      ...sampleProfile,
      name: '客厅 NAS',
      base_url: 'http://nas-new.example.local',
      token: 'rotated-key-456',
    }
    mockUpsertRemoteProfile.mockResolvedValue({
      ...samplePrefs,
      remote_profiles: [updatedProfile],
    })
    const onNotify = vi.fn()

    renderPanel(onNotify)

    const editBtn = await screen.findByRole('button', { name: '编辑 家庭 NAS' })
    fireEvent.click(editBtn)

    expect(screen.getByText('编辑远端服务端档案')).toBeTruthy()
    const nameInput = screen.getByPlaceholderText(
      '档案名称（如 家庭 NAS 曲库）',
    )
    const urlInput = screen.getByPlaceholderText(
      '服务端地址（如 http://melo.internal）',
    )
    const tokenInput = screen.getByPlaceholderText(
      'Bearer Token（免登服务可留空）',
    )
    expect((nameInput as HTMLInputElement).value).toBe('家庭 NAS')
    expect((urlInput as HTMLInputElement).value).toBe(
      'http://melo.example.local',
    )
    expect((tokenInput as HTMLInputElement).value).toBe('demo-secret-key')

    fireEvent.change(nameInput, { target: { value: '客厅 NAS' } })
    fireEvent.change(urlInput, {
      target: { value: 'http://nas-new.example.local' },
    })
    fireEvent.change(tokenInput, { target: { value: 'rotated-key-456' } })
    fireEvent.click(screen.getByRole('button', { name: '保存修改' }))

    await waitFor(() => {
      expect(mockUpsertRemoteProfile).toHaveBeenCalledWith(
        expect.objectContaining({
          id: 'srv-nas',
          name: '客厅 NAS',
          base_url: 'http://nas-new.example.local',
          token: 'rotated-key-456',
        }),
      )
    })

    expect(mockSetApiBaseUrl).toHaveBeenCalledWith(
      'http://nas-new.example.local',
    )
    expect(mockSetApiToken).toHaveBeenCalledWith('rotated-key-456')
    expect(useDesktopOfflineStore.getState().connectionRevision).toBe(1)
  })

  it('支持在保存前表单内测试连接并展示鉴权失败或连通结果', async () => {
    mockTestRemoteConnection
      .mockResolvedValueOnce({
        ok: false,
        code: 'auth_invalid',
        summary: 'Bearer Token 鉴权失败（HTTP 401）',
        detail: '服务端已连通，但填入的密钥被拒绝。',
        suggestion: '请核对 MELO_API_TOKEN 是否完整。',
        cors_config_snippet: null,
        http_status: 401,
        server_version: '2.5.0',
        latency_ms: 8,
        auth_required: true,
        cors_ok: true,
      })
      .mockResolvedValueOnce({
        ok: true,
        code: 'ok',
        summary: '连接正常 · 鉴权通过（v2.5.0 · 7ms）',
        detail: '已连通 http://melo.example.local，跨域与鉴权均正常。',
        suggestion: null,
        cors_config_snippet: null,
        http_status: 200,
        server_version: '2.5.0',
        latency_ms: 7,
        auth_required: true,
        cors_ok: true,
      })

    renderPanel()
    await screen.findByText('家庭 NAS')

    fireEvent.click(screen.getByRole('button', { name: '添加远端服务' }))
    fireEvent.change(
      screen.getByPlaceholderText('服务端地址（如 http://melo.internal）'),
      { target: { value: 'http://melo.example.local' } },
    )
    fireEvent.change(
      screen.getByPlaceholderText('Bearer Token（免登服务可留空）'),
      { target: { value: 'bad-token' } },
    )

    fireEvent.click(screen.getByRole('button', { name: '测试连接' }))
    await screen.findByText('Bearer Token 鉴权失败（HTTP 401）')

    fireEvent.change(
      screen.getByPlaceholderText('Bearer Token（免登服务可留空）'),
      { target: { value: 'good-token' } },
    )
    fireEvent.click(screen.getByRole('button', { name: '测试连接' }))
    await screen.findByText('连接正常 · 鉴权通过（v2.5.0 · 7ms）')
  })

  it('支持在已保存档案卡片上直接测试连接，激活档案恢复时自动清除离线状态', async () => {
    useDesktopOfflineStore.setState({
      offlineMode: true,
      connectionDiagnostic: {
        ok: false,
        code: 'timeout',
        summary: '连接远端服务端超时',
        detail: '请求超时',
        suggestion: '请检查网络',
        cors_config_snippet: null,
        http_status: null,
        server_version: null,
        latency_ms: null,
        auth_required: null,
        cors_ok: null,
      },
    })
    mockTestRemoteConnection.mockResolvedValue({
      ok: true,
      code: 'ok',
      summary: '连接正常 · 鉴权通过（v2.5.0 · 9ms）',
      detail: '已连通 http://melo.example.local',
      suggestion: null,
      cors_config_snippet: null,
      http_status: 200,
      server_version: '2.5.0',
      latency_ms: 9,
      auth_required: true,
      cors_ok: true,
    })

    renderPanel()
    const testCardBtn = await screen.findByRole('button', {
      name: '测试 家庭 NAS',
    })
    fireEvent.click(testCardBtn)

    await screen.findByText('连接正常 · 鉴权通过（v2.5.0 · 9ms）')
    expect(useDesktopOfflineStore.getState().offlineMode).toBe(false)
    expect(useDesktopOfflineStore.getState().connectionDiagnostic).toBeNull()
  })

  it('从远端模式切回本机独立模式时，自动退出 remote-daemon 回到 desktop-native 并刷新原生声卡', async () => {
    usePlayerStore.setState({ outputTarget: 'remote-daemon' })
    mockSetConnectionMode.mockResolvedValue({
      ...samplePrefs,
      connection_mode: 'local',
      active_profile_id: null,
    })

    renderPanel()
    const localBtn = await screen.findByRole('button', {
      name: '本机独立模式',
    })
    fireEvent.click(localBtn)

    await waitFor(() => {
      expect(mockSetConnectionMode).toHaveBeenCalledWith('local', null)
      expect(usePlayerStore.getState().outputTarget).toBe('desktop-native')
      expect(mockRefreshNativeDevice).toHaveBeenCalled()
    })
  })

  it('展示缓存列表 Pinned/Auto LRU 与原档无损/转码副本徽章，并支持快速切换自动缓存模式', async () => {
    mockListOfflineTracks.mockResolvedValue(sampleOfflineTracks)
    const onNotify = vi.fn()

    renderPanel(onNotify)

    await screen.findByText('Pinned 固定离线')
    expect(screen.getByText('Auto LRU')).toBeTruthy()
    expect(screen.getByText('原档无损')).toBeTruthy()
    expect(screen.getByText('转码副本')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '仅手动固定' }))
    await waitFor(() => {
      expect(mockSetAutoCacheMode).toHaveBeenCalledWith('srv-nas', 'manual')
    })
  })

  it('支持显式打开迁移向导、预览无损/转码拆分并执行远端缓存到本地曲库迁移', async () => {
    mockListOfflineTracks.mockResolvedValue(sampleOfflineTracks)
    mockPickMusicFolder.mockResolvedValue('/music/local-library')
    mockMigrateOfflineCache.mockResolvedValue({
      migrated_count: 2,
      skipped_count: 0,
      failed_count: 0,
      lossless_count: 1,
      transcoded_count: 1,
      total_bytes: 35 * 1024 * 1024,
      target_dir: '/music/local-library',
      errors: [],
    })
    const onNotify = vi.fn()

    renderPanel(onNotify)

    const migrateButtons = await screen.findAllByRole('button', {
      name: '迁移到本地曲库',
    })
    const firstMigrateBtn = migrateButtons[0]
    expect(firstMigrateBtn).toBeDefined()
    if (firstMigrateBtn) {
      fireEvent.click(firstMigrateBtn)
    }

    // 默认仅迁移已固定 Pinned（1 首原档无损、0 首转码副本）
    await screen.findByText('原档无损 1 首')
    expect(screen.getByText('转码副本 0 首')).toBeTruthy()

    // 切换为全部缓存 + 硬链接（同盘秒迁）
    fireEvent.click(screen.getByRole('button', { name: '全部缓存' }))
    expect(screen.getByText('原档无损 1 首')).toBeTruthy()
    expect(screen.getByText('转码副本 1 首')).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: '硬链接（同盘秒迁）' }))
    fireEvent.click(screen.getByRole('button', { name: '选择目标目录' }))
    await waitFor(() => {
      expect(
        (
          screen.getByPlaceholderText(
            '点击右侧按钮选择本地曲库目录',
          ) as HTMLInputElement
        ).value,
      ).toBe('/music/local-library')
    })

    fireEvent.click(screen.getByRole('button', { name: '开始迁移' }))
    await waitFor(() => {
      expect(mockMigrateOfflineCache).toHaveBeenCalledWith({
        profile_id: 'srv-nas',
        scope: 'all_cached',
        mode: 'hardlink',
        target_dir: '/music/local-library',
        prefer_original_when_online: false,
      })
    })
    await screen.findByText(/迁移完成：成功 2 首/)
    expect(
      screen.getByRole('button', { name: '切换至本机模式并扫描本地曲库' }),
    ).toBeTruthy()
  })
})
