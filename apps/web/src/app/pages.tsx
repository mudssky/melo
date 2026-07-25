// Library 业务页已迁至 features/library；保留 re-export 以防旧引用。
export {
  AlbumsPage,
  ArtistsPage,
  LibraryLayout as LibraryPage,
  SearchPage,
  SongsPage,
} from '@/features/library'

// 歌单页由 features/playlists 提供；保留 re-export 供路由与旧引用。
export {
  PlaylistDetailPage,
  PlaylistsPage,
} from '@/features/playlists'

export { SettingsPage } from '@/features/settings'
