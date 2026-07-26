#!/usr/bin/env node
/**
 * Melo HTTP 验收冒烟（Node ≥18）：与 smoke-playback.sh 同语义。
 * 默认安静（不调用 /api/player/play）。失败 process.exit(1)。
 */
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const __dirname = dirname(fileURLToPath(import.meta.url))

/**
 * 解析 KEY=VALUE 形式的 env 文件（忽略注释与空行）。
 *
 * @param {string} filePath 文件路径
 * @returns {Record<string, string>}
 */
function loadEnvFile(filePath) {
  /** @type {Record<string, string>} */
  const out = {}
  if (!existsSync(filePath)) {
    return out
  }
  const text = readFileSync(filePath, 'utf8')
  for (const rawLine of text.split(/\r?\n/)) {
    const line = rawLine.trim()
    if (!line || line.startsWith('#')) {
      continue
    }
    const eq = line.indexOf('=')
    if (eq <= 0) {
      continue
    }
    const key = line.slice(0, eq).trim()
    let value = line.slice(eq + 1).trim()
    if (
      (value.startsWith('"') && value.endsWith('"')) ||
      (value.startsWith("'") && value.endsWith("'"))
    ) {
      value = value.slice(1, -1)
    }
    out[key] = value
  }
  return out
}

const fileEnv = loadEnvFile(join(__dirname, 'fixtures.env'))
for (const [key, value] of Object.entries(fileEnv)) {
  if (process.env[key] === undefined) {
    process.env[key] = value
  }
}

let stepName = 'init'

/**
 * 打印失败并退出。
 *
 * @param {string} message 错误信息
 * @returns {never}
 */
function fail(message) {
  console.error(`FAIL [STEP ${stepName}] ${message}`)
  process.exit(1)
}

/**
 * 标记步骤。
 *
 * @param {string} name 步骤名
 * @returns {void}
 */
function logStep(name) {
  stepName = name
  console.log(`STEP ${name}`)
}

const baseUrl = (process.env.MELO_BASE_URL || 'http://127.0.0.1:38123').replace(
  /\/$/,
  '',
)
const songId = process.env.MELO_SONG_ID || ''
const songId2 = process.env.MELO_SONG_ID_2 || ''
const songPath = process.env.MELO_SONG_PATH || 'smoke-fixture'
const songPath2 = process.env.MELO_SONG_PATH_2 || 'smoke-fixture-2'
const songTitle = process.env.MELO_SONG_TITLE || 'smoke-a'
const songTitle2 = process.env.MELO_SONG_TITLE_2 || 'smoke-b'
const allowRemote = process.env.MELO_SMOKE_ALLOW_REMOTE === '1'
const apiToken = process.env.MELO_API_TOKEN || ''

/** @type {URL} */
let parsed
try {
  parsed = new URL(baseUrl)
} catch {
  fail(`invalid MELO_BASE_URL: ${baseUrl}`)
}

const host = (parsed.hostname || '').toLowerCase()
const loopback =
  host === 'localhost' || host === '127.0.0.1' || host === '::1' || host === ''
if (!loopback && !allowRemote) {
  fail(
    `refusing non-loopback host '${host}' (set MELO_SMOKE_ALLOW_REMOTE=1 to override)`,
  )
}
if (!loopback && allowRemote) {
  console.warn(`WARN: remote smoke allowed for host=${host}`)
}

if (!songId) {
  fail('MELO_SONG_ID is required (see scripts/acceptance/README.md)')
}

/**
 * 调用 Melo HTTP API 并解包 envelope。
 *
 * @param {string} method HTTP 方法
 * @param {string} path API 路径
 * @param {unknown} [body] JSON body
 * @returns {Promise<unknown>} data 字段
 */
async function api(method, path, body) {
  /** @type {Record<string, string>} */
  const headers = { Accept: 'application/json' }
  if (apiToken) {
    headers.Authorization = `Bearer ${apiToken}`
  }
  /** @type {RequestInit} */
  const init = { method, headers }
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json'
    init.body = JSON.stringify(body)
  }
  let response
  try {
    response = await fetch(`${baseUrl}${path}`, init)
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error)
    fail(`network error ${method} ${path}: ${message}`)
  }
  const text = await response.text()
  /** @type {unknown} */
  let json
  try {
    json = JSON.parse(text)
  } catch {
    fail(
      `HTTP ${response.status} ${method} ${path} non-json body=${text.slice(0, 400)}`,
    )
  }
  const envelope =
    /** @type {{ code?: number, msg?: string, data?: unknown }} */ (json)
  if (!response.ok || envelope.code !== 0) {
    fail(
      `HTTP ${response.status} code=${envelope.code} ${method} ${path} msg=${envelope.msg ?? ''} body=${text.slice(0, 400)}`,
    )
  }
  return envelope.data
}

async function main() {
  logStep('1-health')
  const health = /** @type {{ status?: string, instance_id?: string }} */ (
    await api('GET', '/api/system/health')
  )
  if (!health?.status || !health?.instance_id) {
    fail(`health missing status/instance_id: ${JSON.stringify(health)}`)
  }

  logStep('2-queue-clear')
  const cleared = /** @type {{ queue_len?: number }} */ (
    await api('POST', '/api/queue/clear', {})
  )
  if (Number(cleared?.queue_len) !== 0) {
    fail(`queue not empty after clear: ${JSON.stringify(cleared)}`)
  }

  logStep('3-queue-add')
  /** @type {Array<{ song_id: number, path: string, title: string }>} */
  const items = [
    {
      song_id: Number(songId),
      path: songPath,
      title: songTitle,
    },
  ]
  if (songId2) {
    items.push({
      song_id: Number(songId2),
      path: songPath2,
      title: songTitle2,
    })
  }
  const added = /** @type {{ queue_len?: number }} */ (
    await api('POST', '/api/queue/add', { items })
  )
  if (Number(added?.queue_len) < 1) {
    fail(`queue add queue_len<1: ${JSON.stringify(added)}`)
  }

  logStep('4-queue-select')
  const selected =
    /** @type {{ current_song?: unknown, queue_index?: number, playback_state?: string }} */ (
      await api('POST', '/api/queue/select', { index: 0 })
    )
  if (selected?.current_song == null && selected?.queue_index == null) {
    fail(`select did not set current: ${JSON.stringify(selected)}`)
  }
  // 不要求 playing

  if (songId2) {
    logStep('5-skip-next')
    const skipped =
      /** @type {{ current_song?: unknown, queue_index?: number }} */ (
        await api('POST', '/api/player/skip-next', {})
      )
    if (skipped?.current_song == null && skipped?.queue_index == null) {
      fail(`skip-next lost current: ${JSON.stringify(skipped)}`)
    }
  } else {
    console.log('SKIP 5-skip-next (MELO_SONG_ID_2 not set)')
  }

  logStep('6-player-mode')
  const mode =
    /** @type {{ repeat_mode?: string, shuffle_enabled?: boolean }} */ (
      await api('POST', '/api/player/mode', {
        repeat_mode: 'all',
        shuffle_enabled: false,
      })
    )
  if (mode?.repeat_mode == null || mode?.shuffle_enabled !== false) {
    fail(`mode fields not echoed: ${JSON.stringify(mode)}`)
  }

  logStep('7-player-status')
  const status = /** @type {Record<string, unknown>} */ (
    await api('GET', '/api/player/status')
  )
  for (const key of [
    'queue_len',
    'repeat_mode',
    'shuffle_enabled',
    'playback_state',
    'backend_name',
  ]) {
    if (!(key in status)) {
      fail(`status missing ${key}: ${JSON.stringify(status)}`)
    }
  }
  if (Number(status.queue_len) < 1) {
    fail(`status queue_len<1: ${JSON.stringify(status)}`)
  }

  console.log(`OK acceptance smoke-playback finished against ${baseUrl}`)
}

main().catch((error) => {
  const message = error instanceof Error ? error.message : String(error)
  fail(message)
})
