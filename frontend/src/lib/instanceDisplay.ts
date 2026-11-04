// ARCH-BOUNDARY(instance display): Presentation-only formatting of contract
// InstanceSummary facts. This module must not infer a loader, Java match or
// support status from version names; unknown optional facts stay explicit.
import type {
  InstanceSource,
  InstanceSummary,
  IsolationPolicy,
} from "./nativeInstancesGateway";

type InstanceComponent = InstanceSummary["components"][number];
type InstanceJava = NonNullable<InstanceSummary["java"]>;

export function describeInstanceSource(source: InstanceSource): string {
  const parts = [`${source.kind} · ${source.id}`];
  if (source.adapter) parts.push(`适配器 ${source.adapter}`);
  if (source.note) parts.push(source.note);
  return parts.join(" · ");
}

export function describeInstanceComponent(component: InstanceComponent): string {
  return component.source
    ? `${component.id}: ${component.version}（${component.source}）`
    : `${component.id}: ${component.version}`;
}

export function describeInstanceComponents(
  components: InstanceComponent[],
): string {
  if (!components.length) return "无组件记录";
  return components.map(describeInstanceComponent).join(" · ");
}

export function describeInstanceInstallState(
  instance: Pick<InstanceSummary, "installed" | "install_revision">,
): string {
  const marker = instance.installed
    ? "后端检测到安装标记"
    : "尚无安装标记";
  return `${marker} · 安装修订 ${instance.install_revision}`;
}

export function describeInstanceJava(java?: InstanceJava): string {
  if (!java) return "未指定";
  return java.major === undefined
    ? `主版本未观测 · ${java.path}`
    : `主版本 ${java.major} · ${java.path}`;
}

/** Wire order of the five policies; the select uses the same order. */
export const ISOLATION_POLICIES: readonly IsolationPolicy[] = [
  "off",
  "mod_capable",
  "non_release",
  "mod_capable_or_non_release",
  "all",
];

const ISOLATION_POLICY_LABELS: Record<IsolationPolicy, string> = {
  off: "关闭（可写目录共享根目录）",
  mod_capable: "仅可安装 Mod 的版本",
  non_release: "仅非正式版",
  mod_capable_or_non_release: "可安装 Mod 或非正式版",
  all: "全部版本隔离",
};

/** An omitted policy is inheritance, not an off policy. */
export function describeIsolationPolicy(policy?: IsolationPolicy): string {
  return policy ? ISOLATION_POLICY_LABELS[policy] : "继承启动器默认";
}

/** The resolved decision, or an explicit unknown; never inferred from disk. */
export function describeEffectiveIsolation(effective?: boolean): string {
  if (effective === undefined) return "未决定（首次安装时记录）";
  return effective ? "已隔离（可写目录独立）" : "共享（可写目录与根目录共用）";
}
