import { describe, expect, it } from 'vitest'
import { formatConfigLocationSource } from './ServerConfigPanel'

describe('ServerConfigPanel helpers', () => {
  it('formats all config location sources into readable labels', () => {
    expect(formatConfigLocationSource('env_config_path')).toBe(
      'MELO_CONFIG_PATH',
    )
    expect(formatConfigLocationSource('env_config')).toBe('MELO_CONFIG')
    expect(formatConfigLocationSource('env_data_dir')).toBe('MELO_DATA_DIR')
    expect(formatConfigLocationSource('user_config_dir')).toBe('默认配置目录')
    expect(formatConfigLocationSource('explicit_path')).toBe('显式路径')
  })
})
