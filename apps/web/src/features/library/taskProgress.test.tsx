import { cleanup, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  isRuntimeTaskActive,
  isRuntimeTaskTerminal,
  parseTuiActiveTask,
  type RuntimeTaskSnapshot,
  runtimeTaskPhaseLabel,
  runtimeTaskProgressPercent,
} from '@/api/tasks'
import { TaskProgressBannerView } from '@/features/library/TaskProgressBanner'

afterEach(() => {
  cleanup()
  vi.restoreAllMocks()
})

/**
 * 构造测试快照。
 *
 * @param overrides 覆盖字段
 * @returns 快照
 */
function makeTask(
  overrides: Partial<RuntimeTaskSnapshot> = {},
): RuntimeTaskSnapshot {
  return {
    task_id: 'task-1',
    kind: 'library_scan',
    phase: 'indexing',
    source_label: '/music',
    discovered_count: 10,
    indexed_count: 4,
    queued_count: 1,
    current_item_name: 'a.flac',
    last_error: null,
    ...overrides,
  }
}

describe('runtime task helpers', () => {
  it('phase 标签与 active/terminal', () => {
    expect(runtimeTaskPhaseLabel('discovering')).toContain('发现')
    expect(runtimeTaskPhaseLabel('failed')).toBe('失败')
    expect(isRuntimeTaskActive('indexing')).toBe(true)
    expect(isRuntimeTaskActive('completed')).toBe(false)
    expect(isRuntimeTaskTerminal('failed')).toBe(true)
  })

  it('progress percent', () => {
    expect(runtimeTaskProgressPercent(makeTask())).toBe(40)
    expect(
      runtimeTaskProgressPercent(
        makeTask({ discovered_count: 0, phase: 'discovering' }),
      ),
    ).toBeNull()
    expect(
      runtimeTaskProgressPercent(
        makeTask({ discovered_count: 0, phase: 'completed' }),
      ),
    ).toBe(100)
  })

  it('parseTuiActiveTask 提取 active_task', () => {
    const raw = JSON.stringify({
      player: {},
      active_task: makeTask({ phase: 'prewarming', indexed_count: 2 }),
    })
    const task = parseTuiActiveTask(raw)
    expect(task?.phase).toBe('prewarming')
    expect(task?.indexed_count).toBe(2)
    expect(parseTuiActiveTask(JSON.stringify({ active_task: null }))).toBeNull()
    expect(parseTuiActiveTask('not-json')).toBeUndefined()
  })
})

describe('TaskProgressBannerView', () => {
  it('渲染 indexing 进度', () => {
    render(
      <TaskProgressBannerView
        task={makeTask()}
        visible
        onDismiss={() => undefined}
      />,
    )
    expect(screen.getByTestId('task-progress-banner')).toHaveAttribute(
      'data-phase',
      'indexing',
    )
    expect(screen.getByTestId('task-progress-counts')).toHaveTextContent(
      '已索引 4',
    )
    expect(screen.getByTestId('task-progress-counts')).toHaveTextContent('40%')
    expect(screen.getByText(/当前：a.flac/)).toBeInTheDocument()
    expect(screen.getByTestId('task-progress-dismiss')).toBeInTheDocument()
  })

  it('Failed 展示错误并可 dismiss', async () => {
    const user = userEvent.setup()
    const onDismiss = vi.fn()
    render(
      <TaskProgressBannerView
        task={makeTask({
          phase: 'failed',
          last_error: 'scan_path_denied',
        })}
        visible
        onDismiss={onDismiss}
      />,
    )
    expect(screen.getByTestId('task-progress-error')).toHaveTextContent(
      'scan_path_denied',
    )
    await user.click(screen.getByTestId('task-progress-dismiss'))
    expect(onDismiss).toHaveBeenCalled()
  })

  it('Completed 可关闭；不可见时不渲染', () => {
    const { rerender } = render(
      <TaskProgressBannerView
        task={makeTask({ phase: 'completed', indexed_count: 10 })}
        visible
        onDismiss={() => undefined}
      />,
    )
    expect(screen.getByTestId('task-progress-banner')).toHaveAttribute(
      'data-phase',
      'completed',
    )
    expect(screen.getByTestId('task-progress-dismiss')).toBeInTheDocument()

    rerender(
      <TaskProgressBannerView
        task={makeTask({ phase: 'completed' })}
        visible={false}
        onDismiss={() => undefined}
      />,
    )
    expect(screen.queryByTestId('task-progress-banner')).not.toBeInTheDocument()
  })

  it('queryError 悬浮 toast 可关闭', async () => {
    const user = userEvent.setup()
    const onDismiss = vi.fn()
    render(
      <TaskProgressBannerView
        task={null}
        visible={false}
        onDismiss={onDismiss}
        queryError="HTTP 404"
      />,
    )
    expect(screen.getByTestId('task-progress-banner')).toHaveAttribute(
      'data-phase',
      'query-error',
    )
    expect(screen.getByTestId('task-progress-toast-host')).toBeInTheDocument()
    await user.click(screen.getByTestId('task-progress-dismiss'))
    expect(onDismiss).toHaveBeenCalled()
  })
})
