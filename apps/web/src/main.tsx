import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { App } from './App'
import { AppMotionProvider } from './components/MotionPrimitives'
import { DesktopLyricsWindow } from './features/player/DesktopLyricsWindow'
import './styles/tokens.css'

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 15_000,
      retry: 1,
    },
  },
})

const windowKind = new URLSearchParams(window.location.search).get('window')

const rootEl = document.getElementById('root')
if (rootEl) {
  createRoot(rootEl).render(
    <StrictMode>
      <AppMotionProvider>
        {windowKind === 'desktop-lyrics' ? (
          <DesktopLyricsWindow />
        ) : (
          <QueryClientProvider client={queryClient}>
            <App />
          </QueryClientProvider>
        )}
      </AppMotionProvider>
    </StrictMode>,
  )
}
