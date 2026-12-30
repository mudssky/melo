/**
 * 离线自包含示例插件：不依赖外网，完整演示 Melo v2 宿主桥接与两阶段刮削契约。
 */
async function ensureSessionId() {
  const cached = await melo.cache.get('mock_session_id')
  if (cached) return cached
  const sid = melo.crypto.uuid()
  await melo.cache.set('mock_session_id', sid, 3600)
  return sid
}

async function scrapeMetadata(req) {
  const sid = await ensureSessionId()
  const token = melo.config.get('api_token')
  const digest = melo.crypto.md5(`${req.title || ''}|${req.artist || ''}`)
  melo.log(
    'info',
    `mock-scraper search sid=${sid} digest=${digest} token=${token || 'guest'}`,
  )

  return {
    candidates: [
      {
        external_id: `mock-${digest.slice(0, 8)}`,
        title: req.title,
        artist: req.artist || 'Mock Artist',
        album: req.album || 'Mock Album',
        album_artist: req.artist || 'Mock Artist',
        year: 2025,
        release_date: '2025-05-01',
        genre: 'Pop',
        track_number: 1,
        disc_number: 1,
        duration_seconds: 210,
        composer: 'Mock Composer',
        lyricist: 'Mock Lyricist',
        language: 'zh',
        confidence: 0.92,
      },
    ],
  }
}

async function searchLyrics(req) {
  const style = melo.config.get('lyrics_style') || 'krc'
  const id = req.external_id || 'mock-fallback'
  const verbatim =
    style === 'yrc'
      ? '[1000,2000](1000,500,0)示(1500,500,0)例(2000,500,0)歌(2500,500,0)词'
      : '[1000,2000]<0,500,0>示<500,500,0>例<1000,500,0>歌<1500,500,0>词'

  return {
    candidates: [
      {
        id,
        title: req.title,
        artist: req.artist || 'Mock Artist',
        format: style,
        verbatim_lyrics: verbatim,
        synced_lyrics: '[00:01.00]示例歌词',
        translated_lyrics: '[00:01.00]Sample Lyrics',
      },
    ],
  }
}

module.exports = {
  scrapeMetadata,
  searchLyrics,
}
