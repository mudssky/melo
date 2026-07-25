import { Navigate, Route, Routes } from 'react-router-dom'

import { AppShell } from './AppShell'
import { LibraryPage, PlaylistsPage, SettingsPage } from './pages'

/**
 * 应用路由表：BrowserRouter 友好的占位路由。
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
            <Navigate to="/library" replace />
          </AppShell>
        }
      />
      <Route
        path="/library"
        element={
          <AppShell>
            <LibraryPage />
          </AppShell>
        }
      />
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
      <Route path="*" element={<Navigate to="/library" replace />} />
    </Routes>
  )
}
