import grass from "../assets/covers/Grass.png";
import mycelium from "../assets/covers/mycelium.png";
import sand from "../assets/covers/sand.png";
import dirt from "../assets/covers/dirt.png";
import endStone from "../assets/covers/end_stone.png";
import forge from "../assets/covers/Anvil.png";
import neoforge from "../assets/covers/NeoForge.png";
import fabric from "../assets/covers/Fabric.png";
import quilt from "../assets/covers/Quilt.png";
import craftingTable from "../assets/covers/crafting_table.png";
import redstone from "../assets/covers/RedstoneBlock.png";

export const blockImages = { grass, mycelium, sand, dirt, endStone };
const loaders = new Map(Object.entries({ forge, neoforge, fabric, quilt }));

export function coverImage(loader: string | undefined, broken: boolean) {
  return broken ? redstone : loaders.get(loader ?? "") ?? craftingTable;
}
