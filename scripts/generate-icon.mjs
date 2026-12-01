// Dibuja el ícono del agente y lo guarda como app/icons/icon.ico (16, 32, 48 y 256 px) y como
// los PNG del paquete de la Microsoft Store (app/msix/Assets/).
// PLACEHOLDER: el mismo "SL" dorado de la PWA (shibals-web/scripts/generate-icons.mjs), hasta
// que se elija el logo. Sin dependencias: rasteriza con funciones de distancia y escribe PNG e
// ICO a mano (un ICO puede llevar PNG adentro desde Windows Vista).
// Uso: node scripts/generate-icon.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { deflateSync } from 'node:zlib';

const OUT = new URL('../app/icons/', import.meta.url);
const MSIX_ASSETS = new URL('../app/msix/Assets/', import.meta.url);
/** Los logos que pide el manifiesto MSIX, con su tamaño. */
const MSIX_LOGOS = { 'Square44x44Logo.png': 44, 'Square150x150Logo.png': 150, 'StoreLogo.png': 50 };
/** Fondo casi negro de la PWA. */
const BG = [11, 13, 18];
/** Brillo frío detrás de las letras. */
const GLOW = [34, 48, 70];
/** Acento dorado de la PWA (placeholder). */
const ACCENT = [200, 170, 110];
/** Aro: el acento apagado. */
const RING = [110, 94, 62];
/** Grosor del trazo de las letras. */
const STROKE = 0.035;
/** Tamaños que lleva el ICO. */
const SIZES = [16, 32, 48, 256];

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});

function crc32(buffer) {
  let c = 0xffffffff;
  for (const byte of buffer) c = CRC_TABLE[(c ^ byte) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}

function chunk(type, data) {
  const length = Buffer.alloc(4);
  length.writeUInt32BE(data.length);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body));
  return Buffer.concat([length, body, crc]);
}

function png(size, pixels) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(size, 0);
  header.writeUInt32BE(size, 4);
  header[8] = 8;
  header[9] = 6;
  const raw = Buffer.alloc(size * (size * 4 + 1));
  for (let y = 0; y < size; y++) {
    raw[y * (size * 4 + 1)] = 0;
    pixels.copy(raw, y * (size * 4 + 1) + 1, y * size * 4, (y + 1) * size * 4);
  }
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const clamp = (v) => Math.min(1, Math.max(0, v));

function roundedBox(x, y, cx, cy, hw, hh, r) {
  const qx = Math.abs(x - cx) - hw + r;
  const qy = Math.abs(y - cy) - hh + r;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
}

function stroke(x, y, x0, y0, x1, y1) {
  const hw = (x1 - x0) / 2 + STROKE;
  const hh = (y1 - y0) / 2 + STROKE;
  return roundedBox(x, y, (x0 + x1) / 2, (y0 + y1) / 2, hw, hh, STROKE * 0.6);
}

function glyph(x, y) {
  const top = 0.335;
  const middle = 0.5;
  const bottom = 0.665;
  const hook = 0.05;
  const s = Math.min(
    stroke(x, y, 0.435, top, 0.435, top + hook),
    stroke(x, y, 0.255, bottom - hook, 0.255, bottom),
    stroke(x, y, 0.255, top, 0.435, top),
    stroke(x, y, 0.255, top, 0.255, middle),
    stroke(x, y, 0.255, middle, 0.435, middle),
    stroke(x, y, 0.435, middle, 0.435, bottom),
    stroke(x, y, 0.255, bottom, 0.435, bottom),
  );
  const l = Math.min(
    stroke(x, y, 0.565, top, 0.565, bottom),
    stroke(x, y, 0.565, bottom, 0.745, bottom),
  );
  return Math.min(s, l);
}

function shade(x, y) {
  if (roundedBox(x, y, 0.5, 0.5, 0.5, 0.5, 0.22) > 0) return null;
  const center = Math.hypot(x - 0.5, y - 0.5);
  if (glyph(x, y) < 0) return mix(ACCENT, [240, 220, 170], clamp(0.5 - y) * 0.8);
  if (Math.abs(center - 0.36) < 0.012) return RING;
  return mix(BG, GLOW, clamp(0.45 - center) * 1.2);
}

function render(size) {
  const pixels = Buffer.alloc(size * size * 4);
  const samples = 4;
  for (let py = 0; py < size; py++) {
    for (let px = 0; px < size; px++) {
      let [r, g, b, a] = [0, 0, 0, 0];
      for (let sy = 0; sy < samples; sy++) {
        for (let sx = 0; sx < samples; sx++) {
          const color = shade((px + (sx + 0.5) / samples) / size, (py + (sy + 0.5) / samples) / size);
          if (color === null) continue;
          r += color[0];
          g += color[1];
          b += color[2];
          a += 255;
        }
      }
      const n = samples * samples;
      const i = (py * size + px) * 4;
      const coverage = a / n / 255;
      pixels[i] = coverage === 0 ? 0 : Math.round(r / (n * coverage));
      pixels[i + 1] = coverage === 0 ? 0 : Math.round(g / (n * coverage));
      pixels[i + 2] = coverage === 0 ? 0 : Math.round(b / (n * coverage));
      pixels[i + 3] = Math.round(a / n);
    }
  }
  return png(size, pixels);
}

/** ICO con una entrada PNG por tamaño. */
function ico(images) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  let offset = 6 + 16 * images.length;
  const entries = images.map(({ size, data }) => {
    const entry = Buffer.alloc(16);
    entry[0] = size >= 256 ? 0 : size;
    entry[1] = size >= 256 ? 0 : size;
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(data.length, 8);
    entry.writeUInt32LE(offset, 12);
    offset += data.length;
    return entry;
  });
  return Buffer.concat([header, ...entries, ...images.map(({ data }) => data)]);
}

mkdirSync(OUT, { recursive: true });
writeFileSync(new URL('icon.ico', OUT), ico(SIZES.map((size) => ({ size, data: render(size) }))));
console.log('app/icons/icon.ico');
mkdirSync(MSIX_ASSETS, { recursive: true });
for (const [name, size] of Object.entries(MSIX_LOGOS)) {
  writeFileSync(new URL(name, MSIX_ASSETS), render(size));
  console.log(`app/msix/Assets/${name}`);
}
