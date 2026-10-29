// Reproducible local icon: a pixel Y, drawn from rectangles, with no asset downloads.
import { writeFileSync } from 'node:fs';
import { deflateSync } from 'node:zlib';

const size = 64;
const pixels = Buffer.alloc(size * (size * 4 + 1));
const rects = [[14, 14, 8, 12], [42, 14, 8, 12], [20, 24, 8, 8], [36, 24, 8, 8], [27, 30, 10, 21]];
for (let y = 0; y < size; y++) {
  for (let x = 0; x < size; x++) {
    const on = rects.some(([left, top, width, height]) => x >= left && x < left + width && y >= top && y < top + height);
    const offset = y * (size * 4 + 1) + 1 + x * 4;
    pixels.set(on ? [182, 216, 150, 255] : [25, 27, 29, 255], offset);
  }
}
function crc32(bytes) {
  let crc = 0xffffffff;
  for (const byte of bytes) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(kind, data) {
  const name = Buffer.from(kind);
  const result = Buffer.alloc(12 + data.length);
  result.writeUInt32BE(data.length);
  name.copy(result, 4);
  data.copy(result, 8);
  result.writeUInt32BE(crc32(Buffer.concat([name, data])), 8 + data.length);
  return result;
}
const header = Buffer.alloc(13);
header.writeUInt32BE(size);
header.writeUInt32BE(size, 4);
header[8] = 8;
header[9] = 6;
const png = Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header), chunk('IDAT', deflateSync(pixels)), chunk('IEND', Buffer.alloc(0))]);
writeFileSync(new URL('./icon.png', import.meta.url), png);
const ico = Buffer.alloc(22);
ico.writeUInt16LE(1, 2);
ico.writeUInt16LE(1, 4);
ico[6] = size;
ico[7] = size;
ico.writeUInt16LE(1, 10);
ico.writeUInt16LE(32, 12);
ico.writeUInt32LE(png.length, 14);
ico.writeUInt32LE(22, 18);
writeFileSync(new URL('./icon.ico', import.meta.url), Buffer.concat([ico, png]));
