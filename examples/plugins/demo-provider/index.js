// @ts-check
/// <reference path="../../../docs/plugins/melo-plugin.d.ts" />

/**
 * Melo v2 合规示例插件：展示 5 类扩展点的纯逻辑与标准返回结构。
 * 如需发起网络请求，可调用 `await melo.http.fetch("https://demo.melo.invalid/...")`。
 */
globalThis.meloPlugin = {
  async searchTracks(req) {
    melo.log('info', `demo-provider searchTracks: ${req.query}`)
    return {
      tracks: [
        {
          id: 'demo-track-1',
          title: `${req.query} (Demo Mix)`,
          artist: req.artist || 'Melo Demo Ensemble',
          album: req.album || 'Demo Sessions',
          duration_seconds: 185.0,
          track_number: 1,
          year: 2026,
          genre: 'Instrumental',
          available_qualities: ['flac', '320k'],
        },
      ],
    }
  },

  async resolveStream(req) {
    return {
      url: `https://demo.melo.invalid/streams/${encodeURIComponent(req.track_id)}.flac`,
      format: 'flac',
      bitrate_kbps: 1411,
      sample_rate: 44100,
      quality: req.preferred_quality || 'lossless',
    }
  },

  async searchLyrics(req) {
    return {
      candidates: [
        {
          id: 'demo-lrc-1',
          title: req.title,
          artist: req.artist || 'Melo Demo Ensemble',
          synced_lyrics: `[00:00.00]${req.title}\n[00:05.20]Sample synced lyric line`,
          plain_lyrics: `${req.title}\nSample synced lyric line`,
        },
      ],
    }
  },

  async scrapeMetadata(req) {
    return {
      candidates: [
        {
          title: req.title,
          artist: req.artist || 'Melo Demo Ensemble',
          album: req.album || 'Demo Sessions',
          year: 2026,
          genre: 'Instrumental',
          track_number: 1,
          confidence: 0.95,
        },
      ],
    }
  },

  async scrobble(req) {
    melo.log('info', `scrobble ${req.event}: ${req.artist} - ${req.title}`)
    return {
      accepted: true,
      message: `recorded ${req.event}`,
    }
  },

  async importPlaylist(req) {
    return {
      name: `Imported Demo Playlist (${req.url_or_id})`,
      description: 'Imported via demo-provider plugin',
      tracks: [
        {
          id: 'demo-track-1',
          title: 'Opening Theme',
          artist: 'Melo Demo Ensemble',
          album: 'Demo Sessions',
          duration_seconds: 185.0,
          track_number: 1,
        },
      ],
    }
  },
}
