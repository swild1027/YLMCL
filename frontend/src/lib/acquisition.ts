// Consumer mirror of crates/ylmcl-contract/src/acquisition.rs (contract v2).
// These types describe wire shapes, not implemented service capabilities.
import type { DownloadCategory } from "./downloadCenter";
export type AcquisitionCategory =
  "game" | "mod" | "modpack" | "shader_pack" | "resource_pack" | "data_pack";
export const categoryToWire: Record<
  Exclude<DownloadCategory, "tasks">,
  AcquisitionCategory
> = {
  game: "game",
  mod: "mod",
  modpack: "modpack",
  shader: "shader_pack",
  resourcepack: "resource_pack",
  datapack: "data_pack",
};
export type Availability =
  | "supported"
  | "not_released_for_game_version"
  | "not_adapted"
  | "source_restricted"
  | "combination_conflict"
  | "compatibility_unknown";
export interface CategoryCapability {
  category: AcquisitionCategory;
  availability:
    | "first_slice"
    | "extension_pending"
    | "unsupported_by_source"
    | "source_restricted";
  extension?: string;
  filter_dimensions?: string[];
}
export interface ComponentCatalogEntry {
  id: string;
  display_name: string;
  game_version: string;
  group?: string;
  versions?: string[];
  version_details?: {
    version: string;
    published_at?: string;
    release_channel?: string;
  }[];
  source_id: string;
  availability: Availability;
  installable?: boolean;
  note?: string;
}
export interface CatalogSnapshot {
  game_version: string;
  source_id: string;
  as_of?: string;
  categories: CategoryCapability[];
  components: ComponentCatalogEntry[];
  failures?: AcquisitionError[];
  empty_reason?: string;
}
export interface PageRequest {
  offset?: number;
  limit?: number;
}
export interface PageInfo {
  offset: number;
  limit: number;
  total?: number;
  has_more?: boolean;
}
export type ResourceSource = "modrinth-v2" | "curseforge-v1";

export interface ResourceQuery {
  source?: ResourceSource;
  category: AcquisitionCategory;
  search?: string;
  game_version?: string;
  loader?: string;
  page?: PageRequest;
}
export interface ResourceProject {
  source_id: ResourceSource;
  project_id: string;
  title: string;
  localized_title?: string;
  icon_url?: string;
  project_url?: string;
  mcmod_url?: string;
  downloads?: number;
  updated_at?: string;
  summary?: string;
  game_versions?: string[];
  loaders?: string[];
  categories?: string[];
}
export interface ResourceFilesResponse {
  source_id: string;
  project_id: string;
  game_version: string;
  loader?: string;
  available_loaders?: string[];
  page: PageInfo;
  files: ResourceFile[];
  failures?: AcquisitionError[];
  empty_reason?: string;
}
export interface ResourceQueryResult {
  category: AcquisitionCategory;
  page: PageInfo;
  items: ResourceProject[];
  empty_reason?: string;
}
export interface ResourceFile {
  source_id: ResourceSource;
  project_id: string;
  version_id: string;
  file_id: string;
  file_name: string;
  version_name?: string;
  version_number?: string;
  published_at?: string;
  downloads?: number;
  game_versions?: string[];
  loaders?: string[];
  release_channel?: string;
  checksum?: { algorithm: string; value: string };
  size_bytes?: number;
  dependencies?: {
    project_id: string;
    file_id?: string;
    kind: "required" | "optional" | "incompatible" | "embedded";
  }[];
  availability: Availability;
}
export type InstallTarget =
  | { kind: "new_instance"; name: string }
  | { kind: "existing_instance"; instance_id: string }
  | { kind: "world"; instance_id: string; world_id: string }
  | { kind: "files_only" };
export interface ResourceFileRef {
  source_id: string;
  project_id: string;
  file_id: string;
}
export interface ChangePreview {
  target: InstallTarget;
  files: ResourceFileRef[];
  required_dependencies?: ResourceFileRef[];
  optional_dependencies?: ResourceFileRef[];
  conflicts?: string[];
  fingerprint: string;
  status: "ready" | "needs_choice" | "stale";
}
export interface AcquisitionTaskRef {
  job_id: string;
  kind: "create_and_install" | "install_into_instance" | "import_modpack";
  dedupe_key: string;
  resume_of?: string;
  target: InstallTarget;
}
export type FailureReason =
  | "no_target_selected"
  | "target_changed"
  | "no_compatible_file"
  | "not_released_for_game_version"
  | "not_adapted"
  | "source_restricted"
  | "combination_conflict"
  | "compatibility_unknown"
  | "dependency_missing"
  | "dependency_conflict"
  | "checksum_mismatch"
  | "install_busy"
  | "duplicate_submission"
  | "create_succeeded_install_failed"
  | "category_extension_pending"
  | "catalog_unavailable"
  | "catalog_response_invalid";
export interface AcquisitionError {
  code: string;
  reason: FailureReason;
  message: string;
  retryable: boolean;
  task?: AcquisitionTaskRef;
}
export interface AcquisitionSamples {
  contract_version: 2;
  catalog: CatalogSnapshot;
  query: ResourceQuery;
  query_result: ResourceQueryResult;
  empty_result: ResourceQueryResult;
  file: ResourceFile;
  preview: ChangePreview;
  task: AcquisitionTaskRef;
  errors: AcquisitionError[];
}
export const availabilityLabel: Record<Availability, string> = {
  supported: "已支持",
  not_released_for_game_version: "此游戏版本无发行",
  not_adapted: "尚未适配",
  source_restricted: "来源受限",
  combination_conflict: "组合冲突",
  compatibility_unknown: "兼容性未知",
};
// This is a local presentation guard, never authorization to submit.
export function previewCanSubmit(p: ChangePreview): boolean {
  return (
    p.status === "ready" &&
    p.files.length > 0 &&
    (p.conflicts?.length ?? 0) === 0
  );
}
export interface ComponentSelection {
  gameVersion: string;
  componentId: string;
  componentVersion: string;
}
export function selectGameVersion(
  selection: ComponentSelection,
  version: string,
): ComponentSelection {
  return selection.gameVersion === version
    ? selection
    : { gameVersion: version, componentId: "", componentVersion: "" };
}
export function canTryComponent(entry: ComponentCatalogEntry): boolean {
  if (entry.availability === "supported") return entry.installable ?? true;
  if (entry.availability === "compatibility_unknown")
    return entry.installable === true;
  return false;
}
export function selectComponent(
  selection: ComponentSelection,
  entry: ComponentCatalogEntry,
  version: string,
): ComponentSelection {
  if (
    entry.game_version !== selection.gameVersion ||
    !canTryComponent(entry) ||
    !entry.versions?.includes(version)
  )
    return { ...selection, componentId: "", componentVersion: "" };
  return { ...selection, componentId: entry.id, componentVersion: version };
}

// Runtime shape checks for the frozen samples. They do not establish service
// availability or replace backend validation and authorization.
type Check = (value: unknown) => boolean;
const str: Check = (value) => typeof value === "string";
const bool: Check = (value) => typeof value === "boolean";
const uint: Check = (value) =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= 0;
const oneOf =
  (...values: string[]): Check =>
  (value) =>
    typeof value === "string" && values.includes(value);
const array =
  (check: Check): Check =>
  (value) =>
    Array.isArray(value) && value.every(check);
const object =
  (
    required: Record<string, Check>,
    optional: Record<string, Check> = {},
  ): Check =>
  (value) => {
    if (!value || typeof value !== "object" || Array.isArray(value))
      return false;
    const row = value as Record<string, unknown>;
    return (
      Object.entries(required).every(([key, check]) => check(row[key])) &&
      Object.entries(optional).every(
        ([key, check]) => row[key] === undefined || check(row[key]),
      )
    );
  };
const category = oneOf(
  "game",
  "mod",
  "modpack",
  "shader_pack",
  "resource_pack",
  "data_pack",
);
const availability = oneOf(
  "supported",
  "not_released_for_game_version",
  "not_adapted",
  "source_restricted",
  "combination_conflict",
  "compatibility_unknown",
);
const stringArray = array(str);
const capability = object(
  {
    category,
    availability: oneOf(
      "first_slice",
      "extension_pending",
      "unsupported_by_source",
      "source_restricted",
    ),
  },
  { extension: str, filter_dimensions: stringArray },
);
const component = object(
  {
    id: str,
    display_name: str,
    game_version: str,
    source_id: str,
    availability,
  },
  {
    group: str,
    versions: stringArray,
    version_details: array(
      object({ version: str }, { published_at: str, release_channel: str }),
    ),
    installable: bool,
    note: str,
  },
);
const catalog = object(
  {
    game_version: str,
    source_id: str,
    categories: array(capability),
    components: array(component),
  },
  { as_of: str, failures: array((value) => error(value)), empty_reason: str },
);
const pageRequest = object({}, { offset: uint, limit: uint });
const pageInfo = object(
  { offset: uint, limit: uint },
  { total: uint, has_more: bool },
);
const project = object(
  { source_id: str, project_id: str, title: str },
  { summary: str, game_versions: stringArray, loaders: stringArray },
);
const result = object(
  { category, page: pageInfo, items: array(project) },
  { empty_reason: str },
);
const ref = object({ source_id: str, project_id: str, file_id: str });
const target: Check = (value) =>
  object({ kind: oneOf("new_instance"), name: str })(value) ||
  object({ kind: oneOf("existing_instance"), instance_id: str })(value) ||
  object({ kind: oneOf("world"), instance_id: str, world_id: str })(value) ||
  object({ kind: oneOf("files_only") })(value);
const task = object(
  {
    job_id: str,
    kind: oneOf(
      "create_and_install",
      "install_into_instance",
      "import_modpack",
    ),
    dedupe_key: str,
    target,
  },
  { resume_of: str },
);
const preview = object(
  {
    target,
    files: array(ref),
    fingerprint: str,
    status: oneOf("ready", "needs_choice", "stale"),
  },
  {
    required_dependencies: array(ref),
    optional_dependencies: array(ref),
    conflicts: stringArray,
  },
);
const failure = oneOf(
  "no_target_selected",
  "target_changed",
  "no_compatible_file",
  "not_released_for_game_version",
  "not_adapted",
  "source_restricted",
  "combination_conflict",
  "compatibility_unknown",
  "dependency_missing",
  "dependency_conflict",
  "checksum_mismatch",
  "install_busy",
  "duplicate_submission",
  "create_succeeded_install_failed",
  "category_extension_pending",
  "catalog_unavailable",
  "catalog_response_invalid",
);
const error = object(
  { code: str, reason: failure, message: str, retryable: bool },
  { task },
);
const file = object(
  {
    source_id: str,
    project_id: str,
    version_id: str,
    file_id: str,
    file_name: str,
    checksum: object({ algorithm: str, value: str }),
    availability,
  },
  {
    game_versions: stringArray,
    loaders: stringArray,
    release_channel: str,
    size_bytes: uint,
    dependencies: array(
      object(
        {
          project_id: str,
          kind: oneOf("required", "optional", "incompatible", "embedded"),
        },
        { file_id: str },
      ),
    ),
  },
);
const sampleShape = object({
  contract_version: (value) => value === 2,
  catalog,
  query: object(
    { category },
    { search: str, game_version: str, loader: str, page: pageRequest },
  ),
  query_result: result,
  empty_result: result,
  file,
  preview,
  task,
  errors: array(error),
});
export function parseAcquisitionSamples(value: unknown): AcquisitionSamples {
  if (!sampleShape(value)) throw new Error("2A 样本形状与已冻结契约不一致");
  const samples = value as AcquisitionSamples;
  for (const entry of samples.catalog.components) validateComponent(entry);
  if (
    samples.catalog.components.some(
      (entry) => entry.game_version !== samples.catalog.game_version,
    )
  )
    throw new Error("组件目录混入不同游戏版本");
  return samples;
}

export interface GameCatalogRequest {
  channel?: "release" | "snapshot" | "historical" | "unknown";
  limit?: number;
}
export interface ComponentCatalogRequest {
  game_version: string;
  component_ids?: string[];
}
export interface GameCatalogSnapshot {
  source_id: string;
  as_of?: string;
  latest_release?: string;
  latest_snapshot?: string;
  empty_reason?: string;
  versions: {
    id: string;
    channel: "release" | "snapshot" | "historical" | "unknown";
    released?: string;
  }[];
}
export function parseGameCatalog(value: unknown): GameCatalogSnapshot {
  const game = object(
    {
      source_id: str,
      versions: array(
        object(
          {
            id: str,
            channel: oneOf("release", "snapshot", "historical", "unknown"),
          },
          { released: str },
        ),
      ),
    },
    {
      as_of: str,
      latest_release: str,
      latest_snapshot: str,
      empty_reason: str,
    },
  );
  if (!game(value)) throw new Error("游戏版本目录响应格式无效");
  const snapshot = value as GameCatalogSnapshot;
  if (
    !snapshot.source_id.trim() ||
    snapshot.versions.some((v) => !v.id.trim()) ||
    new Set(snapshot.versions.map((v) => v.id)).size !==
      snapshot.versions.length
  )
    throw new Error("游戏版本目录包含无效或重复的标识");
  if (!snapshot.versions.length && !snapshot.empty_reason?.trim())
    throw new Error("游戏版本目录为空且未提供原因");
  return snapshot;
}
function validateComponent(entry: ComponentCatalogEntry): void {
  if (!entry.id.trim() || !entry.source_id.trim())
    throw new Error("组件目录包含无效标识");
  if (
    entry.installable === true &&
    entry.availability !== "supported" &&
    entry.availability !== "compatibility_unknown"
  )
    throw new Error("组件状态与安装能力矛盾");
  if (entry.availability === "supported" && !entry.versions?.length)
    throw new Error("组件声明已支持但没有具体版本");
}
export function parseComponentCatalog(value: unknown): CatalogSnapshot {
  if (!catalog(value)) throw new Error("组件目录响应格式无效");
  const result = value as CatalogSnapshot;
  if (
    !result.game_version.trim() ||
    !result.source_id.trim() ||
    new Set(result.categories.map((c) => c.category)).size !==
      result.categories.length
  )
    throw new Error("组件目录包含无效或重复的标识");
  result.components.forEach(validateComponent);
  if (result.components.some((c) => c.game_version !== result.game_version))
    throw new Error("组件目录混入不同游戏版本");
  if (
    !result.components.length &&
    !result.failures?.length &&
    !result.empty_reason?.trim()
  )
    throw new Error("组件目录为空且未提供原因");
  return result;
}
