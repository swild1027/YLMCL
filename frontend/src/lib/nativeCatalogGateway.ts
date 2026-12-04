import {
  parseComponentCatalog,
  parseGameCatalog,
  type CatalogSnapshot,
  type GameCatalogSnapshot,
  type GameCatalogRequest,
  type ComponentCatalogRequest,
} from "./acquisition";

export type CatalogInvoke = (
  command: string,
  args: { request: object },
) => Promise<unknown>;
export function createCatalogGateway(invoke: CatalogInvoke) {
  const reads = new Map<
    string,
    { key: string; promise: Promise<CatalogSnapshot> }
  >();
  const recent = new Map<
    string,
    { until: number; snapshot: CatalogSnapshot }
  >();
  return {
    async games(request: GameCatalogRequest): Promise<GameCatalogSnapshot> {
      return parseGameCatalog(await invoke("list_game_catalog", { request }));
    },
    components(
      request: ComponentCatalogRequest,
      refresh = false,
    ): Promise<CatalogSnapshot> {
      const key = JSON.stringify(request);
      const lane = request.component_ids?.join(",") ?? "";
      const cached = recent.get(key);
      if (!refresh && cached && cached.until > Date.now())
        return Promise.resolve(cached.snapshot);
      const pending = reads.get(lane);
      if (pending?.key === key) return pending.promise;
      const promise = invoke("query_component_catalog", { request })
        .then((value) => {
          const result = parseComponentCatalog(value);
          if (result.game_version !== request.game_version)
            throw new Error("组件目录返回了不匹配的游戏版本");
          if (
            !result.failures?.length &&
            reads.get(lane)?.promise === promise
          ) {
            recent.delete(key);
            recent.set(key, {
              until: Date.now() + 5 * 60_000,
              snapshot: result,
            });
            if (recent.size > 36) recent.delete(recent.keys().next().value!);
          }
          return result;
        })
        .finally(() => {
          if (reads.get(lane)?.promise === promise) reads.delete(lane);
        });
      reads.set(lane, { key, promise });
      return promise;
    },
  };
}
export const nativeCatalogGateway = createCatalogGateway(
  async (command, args) => {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke(command, args);
  },
);
