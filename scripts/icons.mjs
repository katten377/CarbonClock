import { deflateSync, crc32 } from "node:zlib";
import { mkdirSync, writeFileSync } from "node:fs";
const path = "src-tauri/icons/";
mkdirSync(path, { recursive: true });
const u = (n) => {
  const a = Buffer.alloc(4);
  a.writeUInt32BE(n);
  return a;
};
function chunk(key, data) {
  const v = Buffer.concat([Buffer.from(key), data]);
  return Buffer.concat([u(data.length), v, u(crc32(v))]);
}
function png(n, mode) {
  const pix = [];
  const line = (x, y, a, b, c, d, w) => {
    const t = Math.max(
      0,
      Math.min(
        1,
        ((x - a) * (c - a) + (y - b) * (d - b)) / ((c - a) ** 2 + (d - b) ** 2),
      ),
    );
    return Math.hypot(x - a - (c - a) * t, y - b - (d - b) * t) < w;
  };
  for (let j = 0; j < n; j++) {
    pix.push(0);
    for (let i = 0; i < n; i++) {
      let count = 0,
        ink = 0;
      for (let k = 0; k < 16; k++) {
        const x = ((i + ((k % 4) + 0.5) / 4) / n) * 32 - 16,
          y = ((j + (Math.floor(k / 4) + 0.5) / 4) / n) * 32 - 16;
        if (
          Math.hypot(
            Math.max(0, Math.abs(x) - 8),
            Math.max(0, Math.abs(y) - 8),
          ) > 7.9
        )
          continue;
        count++;
        const r = Math.hypot(x, y);
        let lit = r > 9.7 && r < 13.1 && Math.abs(Math.atan2(y, x)) > 0.51;
        if (mode === "eye")
          lit ||=
            r < 2.6 ||
            (Math.abs(Math.abs(y) - 5 * Math.cos(x * 0.162)) < 1.4 &&
              Math.abs(x) < 10);
        else if (mode === "pause")
          lit ||= Math.abs(Math.abs(x) - 3.2) < 1.65 && Math.abs(y) < 5.5;
        else if (mode === "off") lit ||= line(x, y, -6, 6, 7, -7, 1.65);
        else
          lit ||= line(x, y, 0, -6, 0, 0, 1.7) || line(x, y, 0, 0, 6, 3, 1.7);
        if (lit) ink++;
      }
      const f = ink / (count || 1);
      pix.push(
        ...[25, 27, 30].map((b, q) =>
          Math.round(
            b +
              f * ((mode === "off" ? [191, 196, 202] : [245, 228, 76])[q] - b),
          ),
        ),
        Math.round((count * 255) / 16),
      );
    }
  }
  return Buffer.concat([
    Buffer.from("89504e470d0a1a0a", "hex"),
    chunk("IHDR", Buffer.concat([u(n), u(n), Buffer.from([8, 6, 0, 0, 0])])),
    chunk("IDAT", deflateSync(Buffer.from(pix))),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}
for (const name of ["icon"])
  writeFileSync(path + name + ".png", png(name === "icon" ? 256 : 64, name));
const sizes = [16, 20, 24, 32, 48, 64, 128, 256];
let header = Buffer.alloc(6 + 16 * sizes.length),
  offset = header.length;
header[2] = 1;
header[4] = sizes.length;
const images = sizes.map((n, i) => {
  const b = png(n),
    p = 6 + i * 16;
  header[p] = header[p + 1] = n % 256;
  header[p + 4] = 1;
  header[p + 6] = 32;
  header.writeUInt32LE(b.length, p + 8);
  header.writeUInt32LE(offset, p + 12);
  offset += b.length;
  return b;
});
writeFileSync(path + "icon.ico", Buffer.concat([header, ...images]));

// Tray artwork has a separate transparent generator; main icon remains unchanged.
await import("./tray-icons.mjs");
