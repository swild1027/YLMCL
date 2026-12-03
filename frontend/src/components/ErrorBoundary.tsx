import { Component, type ReactNode } from "react";
export default class ErrorBoundary extends Component<
  { children: ReactNode; fallback?: ReactNode },
  { error: boolean }
> {
  state = { error: false };
  static getDerivedStateFromError() {
    return { error: true };
  }
  render() {
    if (!this.state.error) return this.props.children;
    return this.props.fallback ?? (
      <div className="empty-state">
        <h2>这个页面没有正常打开</h2>
        <p>你的本地配置仍然保留，可以重新加载后继续。</p>
        <button className="button" onClick={() => window.location.reload()}>
          重新加载
        </button>
      </div>
    );
  }
}
