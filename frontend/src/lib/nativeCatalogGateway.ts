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
  return {
    async games(request: GameCatalogRequest): Promise<GameCatalogSnapshot> {
      return parseGameCatalog(await invoke("list_game_catalog", { request }));
    },
    async components(
      request: ComponentCatalogRequest,
    ): Promise<CatalogSnapshot> {
      const result = parseComponentCatalog(
        await invoke("query_component_catalog", { request }),
      );
      if (result.game_version !== request.game_version)
        throw new Error("组件目录返回了不匹配的游戏版本");
      return result;
    },
  };
}
export const nativeCatalogGateway = createCatalogGateway(
  async (command, args) => {
    const { invoke } = await import("@tauri-apps/api/core");
    return invoke(command, args);
  },
);
