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
  let componentRead: { key: string; promise: Promise<CatalogSnapshot> } | undefined;
  return {
    async games(request: GameCatalogRequest): Promise<GameCatalogSnapshot> {
      return parseGameCatalog(await invoke("list_game_catalog", { request }));
    },
    components(
      request: ComponentCatalogRequest,
    ): Promise<CatalogSnapshot> {
      const key = JSON.stringify(request);
      if (componentRead?.key === key) return componentRead.promise;
      const promise = invoke("query_component_catalog", { request }).then((value) => {
        const result = parseComponentCatalog(value);
        if (result.game_version !== request.game_version)
          throw new Error("组件目录返回了不匹配的游戏版本");
        return result;
      }).finally(() => {
        if (componentRead?.promise === promise) componentRead = undefined;
      });
      componentRead = { key, promise };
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
