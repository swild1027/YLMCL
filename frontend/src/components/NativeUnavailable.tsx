import "../pages/secondary.css";

const reasons: Record<string, string> = {
  instances: "真实实例的创建、配置和持久化服务尚未接入。",
  resources: "资源搜索与安装服务尚未接入。",
  downloads:
    "真实任务列表尚未接入。当前可在安装服务页按任务 ID 查询、订阅和请求取消。",
  java: "独立的 Java 环境页尚未接入；当前可在实例运行配置中指定 Java 路径，实例详情展示已观测主版本。",
  tools: "真实实例的备份、恢复与诊断服务尚未接入。",
  settings: "真实设置的读取与保存服务尚未接入。",
};

export default function NativeUnavailable({
  route,
  title,
}: {
  route: string;
  title: string;
}) {
  return (
    <section className="secondary-page" aria-label={title}>
      <header className="secondary-header">
        <div>
          <h1>{title}</h1>
          <p className="secondary-intro">真实模式 · 待接入</p>
        </div>
      </header>
      <p>{reasons[route]}</p>
      <p className="secondary-intro">
        当前可用的是版本目录、安装请求、任务状态和取消。演示工作区与真实模式独立。
      </p>
      <a className="button" href="#home">
        前往真实安装服务
      </a>
    </section>
  );
}
