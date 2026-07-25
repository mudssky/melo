import { Navigate, Route, Routes } from 'react-router-dom'

import {
  AlbumsPage,
  ArtistsPage,
  LibraryLayout,
  SearchPage,
  SongsPage,
} from '@/features/library'

import { AppShell } from './AppShell'
import { PlaylistsPage, SettingsPage } from './pages'

/**
 * 应用路由表。
 *
 * Library 使用 nested routes：songs / artists / albums / search。
 *
 * @returns 路由树
 */
export function AppRoutes() {
  return (
    <Routes>
      <Route
        path="/"
        element={
          <AppShell>
            <Navigate to="/library/songs" replace />
          </AppShell>
        }
      />
      <Route
        path="/library"
        element={
          <AppShell>
            <LibraryLayout />
          </AppShell>
        }
      >
        <Route index element={<Navigate to="songs" replace />} />
        <Route path="songs" element={<SongsPage />} />
        <Route path="artists" element={<ArtistsPage />} />
        <Route path="albums" element={<AlbumsPage />} />
        <Route path="search" element={<SearchPage />} />
      </Route>
      <Route
        path="/playlists"
        element={
          <AppShell>
            <PlaylistsPage />
          </AppShell>
        }
      />
      <Route
        path="/settings"
        element={
          <AppShell>
            <SettingsPage />
          </AppShell>
        }
      />
      <Route path="*" element={<Navigate to="/library/songs" replace />} />
    </Routes>
  )
}
