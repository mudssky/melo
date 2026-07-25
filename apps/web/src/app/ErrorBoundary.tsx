import type { ErrorInfo, ReactNode } from 'react'
import { Component } from 'react'

type ErrorBoundaryProps = {
  /** 受保护的子树。 */
  children: ReactNode
}

type ErrorBoundaryState = {
  /** 捕获到的错误；无错误时为 null。 */
  error: Error | null
}

/**
 * 根级错误边界：渲染失败时展示降级文案，避免整页白屏。
 */
export class ErrorBoundary extends Component<
  ErrorBoundaryProps,
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { error: null }

  /**
   * 从子树错误派生 UI 状态。
   *
   * @param error 子组件抛出的错误
   * @returns 下一状态
   */
  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error }
  }

  /**
   * 记录错误详情（脚手架阶段仅 console）。
   *
   * @param error 错误对象
   * @param info React 组件栈
   */
  componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error('[melo-web] render error', error, info)
  }

  /**
   * @returns 正常子树或降级 UI
   */
  render() {
    if (this.state.error) {
      return (
        <div role="alert" style={{ padding: 24, color: 'var(--danger)' }}>
          <h1>页面出错了</h1>
          <p>{this.state.error.message}</p>
        </div>
      )
    }

    return this.props.children
  }
}
