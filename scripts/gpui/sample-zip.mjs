// Small, uncompressed ZIPs for isolated replay inputs. All names are test constants.
import { crc32 } from "node:zlib";
const u16 = (n) => {
  const b = Buffer.alloc(2);
  b.writeUInt16LE(n);
  return b;
};
const u32 = (n) => {
  const b = Buffer.alloc(4);
  b.writeUInt32LE(n);
  return b;
};
function zip(data) {
  const local = [],
    central = [];
  let offset = 0;
  for (const [file, value] of Object.entries(data)) {
    const name = Buffer.from(file),
      content = Buffer.from(value);
    const meta = [
      u16(20),
      u16(2048),
      u16(0),
      u32(0),
      u32(crc32(content)),
      u32(content.length),
      u32(content.length),
      u16(name.length),
      u16(0),
    ];
    const entry = Buffer.concat([u32(0x04034b50), ...meta, name, content]);
    central.push(
      Buffer.concat([
        u32(0x02014b50),
        u16(20),
        ...meta,
        u16(0),
        u16(0),
        u16(0),
        u32(0),
        u32(offset),
        name,
      ]),
    );
    offset += entry.length;
    local.push(entry);
  }
  const index = Buffer.concat(central);
  return Buffer.concat([
    ...local,
    index,
    u32(0x06054b50),
    u32(0),
    u16(central.length),
    u16(central.length),
    u32(index.length),
    u32(offset),
    u16(0),
  ]);
}
export { u16, u32, zip };
