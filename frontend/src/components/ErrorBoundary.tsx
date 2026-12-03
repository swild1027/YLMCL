import { Component, type ReactNode } from "react";
export default class ErrorBoundary extends Component<
  { children: ReactNode; fallback?: ReactNode; view?: string },
  { error: boolean }
> {
  state = { error: false };
  static getDerivedStateFromError() {
    return { error: true };
  }
  componentDidUpdate(previous: Readonly<typeof this.props>) {
    if (this.state.error && previous.view !== this.props.view) this.setState({ error: false });
  }
  render() {
    if (!this.state.error) return this.props.children;
    return this.props.fallback ?? (
      <div className="empty-state">
        <h2>这个页面没有正常打开</h2>
        <p>你的本地配置仍然保留，可以重新加载后继续。</p>
        {this.props.view && this.props.view !== "home" && <a className="button" href="#home">返回开始游戏</a>}
        <button className="button" onClick={() => window.location.reload()}>
          重新加载
        </button>
      </div>
    );
  }
}
