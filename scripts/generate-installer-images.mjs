// Dibuja las imágenes del asistente de instalación (NSIS) y las guarda en app/nsis/:
// header.bmp (150×57, arriba de cada paso) y sidebar.bmp (164×314, bienvenida y final).
// PLACEHOLDER: el "SL" dorado del ícono (scripts/generate-icon.mjs) y la palabra SHIBALS con
// trazos rectos, sobre el fondo de la PWA. El usuario puede reemplazar los dos BMP por otros del
// mismo tamaño (24 bits, sin compresión). Sin dependencias: rasteriza con funciones de distancia
// y escribe el BMP a mano.
// Uso: node scripts/generate-installer-images.mjs
import { mkdirSync, writeFileSync } from 'node:fs';

const OUT = new URL('../app/nsis/', import.meta.url);
/** Fondo casi negro de la PWA. */
const BG = [11, 13, 18];
/** Brillo frío detrás del logo. */
const GLOW = [34, 48, 70];
/** Acento dorado de la PWA (placeholder). */
const ACCENT = [200, 170, 110];
/** Aro: el acento apagado. */
const RING = [110, 94, 62];
/** Texto secundario. */
const MUTED = [154, 163, 181];

const mix = (a, b, t) => a.map((v, i) => v + (b[i] - v) * t);
const clamp = (v) => Math.min(1, Math.max(0, v));

function roundedBox(x, y, cx, cy, hw, hh, r) {
  const qx = Math.abs(x - cx) - hw + r;
  const qy = Math.abs(y - cy) - hh + r;
  return Math.hypot(Math.max(qx, 0), Math.max(qy, 0)) + Math.min(Math.max(qx, qy), 0) - r;
}

/** Un trazo recto de (x0, y0) a (x1, y1) con grosor `w`. */
function stroke(x, y, [x0, y0, x1, y1], w) {
  return roundedBox(x, y, (x0 + x1) / 2, (y0 + y1) / 2, (x1 - x0) / 2 + w, (y1 - y0) / 2 + w, w * 0.6);
}

/**
 * Letras con trazos rectos en una caja de 1×1 (x de 0 a 1, y de 0 arriba a 1 abajo), en el mismo
 * estilo de la S y la L del ícono.
 */
const LETTERS = {
  S: [
    [1, 0, 1, 0.15],
    [0, 0.85, 0, 1],
    [0, 0, 1, 0],
    [0, 0, 0, 0.5],
    [0, 0.5, 1, 0.5],
    [1, 0.5, 1, 1],
    [0, 1, 1, 1],
  ],
  H: [
    [0, 0, 0, 1],
    [1, 0, 1, 1],
    [0, 0.5, 1, 0.5],
  ],
  I: [[0.5, 0, 0.5, 1]],
  B: [
    [0, 0, 0, 1],
    [0, 0, 0.85, 0],
    [0, 0.5, 1, 0.5],
    [0, 1, 1, 1],
    [0.85, 0, 0.85, 0.5],
    [1, 0.5, 1, 1],
  ],
  A: [
    [0, 0, 0, 1],
    [1, 0, 1, 1],
    [0, 0, 1, 0],
    [0, 0.5, 1, 0.5],
  ],
  L: [
    [0, 0, 0, 1],
    [0, 1, 1, 1],
  ],
  O: [
    [0, 0, 0, 1],
    [1, 0, 1, 1],
    [0, 0, 1, 0],
    [0, 1, 1, 1],
  ],
  Y: [
    [0, 0, 0, 0.5],
    [1, 0, 1, 1],
    [0, 0.5, 1, 0.5],
    [0, 1, 1, 1],
  ],
};

/** Ancho de cada letra respecto de su alto (la I es angosta). */
const LETTER_WIDTH = { S: 0.62, H: 0.62, I: 0.0, B: 0.62, A: 0.62, L: 0.55, O: 0.62, Y: 0.62 };

/**
 * Distancia a una palabra escrita con `LETTERS`.
 *
 * @param word letras en mayúscula
 * @param left borde izquierdo
 * @param top borde de arriba
 * @param height alto de las letras
 * @param gap espacio entre letras
 */
function word(x, y, text, left, top, height, gap) {
  const w = height * 0.09;
  let cursor = left;
  let best = Infinity;
  for (const letter of text) {
    const width = LETTER_WIDTH[letter] * height;
    for (const [x0, y0, x1, y1] of LETTERS[letter]) {
      const segment = [cursor + x0 * width, top + y0 * height, cursor + x1 * width, top + y1 * height];
      best = Math.min(best, stroke(x, y, segment, w));
    }
    cursor += width + gap;
  }
  return best;
}

/** Ancho total de una palabra. */
function wordWidth(text, height, gap) {
  return [...text].reduce((sum, letter) => sum + LETTER_WIDTH[letter] * height, 0) + gap * (text.length - 1);
}

/** El logo "SL" del ícono dentro de un círculo, con centro (cx, cy) y radio r. */
function logo(x, y, cx, cy, r) {
  const u = (x - cx) / (2 * r) + 0.5;
  const v = (y - cy) / (2 * r) + 0.5;
  const scale = 2 * r;
  const s = 0.035;
  const segments = [
    [0.435, 0.335, 0.435, 0.385],
    [0.255, 0.615, 0.255, 0.665],
    [0.255, 0.335, 0.435, 0.335],
    [0.255, 0.335, 0.255, 0.5],
    [0.255, 0.5, 0.435, 0.5],
    [0.435, 0.5, 0.435, 0.665],
    [0.255, 0.665, 0.435, 0.665],
    [0.565, 0.335, 0.565, 0.665],
    [0.565, 0.665, 0.745, 0.665],
  ];
  const glyph = Math.min(...segments.map((segment) => stroke(u, v, segment, s))) * scale;
  const center = Math.hypot(u - 0.5, v - 0.5);
  if (glyph < 0) return mix(ACCENT, [240, 220, 170], clamp(0.5 - v) * 0.8);
  if (Math.abs(center - 0.36) < 0.012) return RING;
  if (center < 0.5) return mix(BG, GLOW, clamp(0.45 - center) * 1.2);
  return null;
}

/** La barra lateral: el logo grande arriba, SHIBALS y una línea dorada. */
function sidebar(x, y, width, height) {
  const fromLogo = logo(x, y, width / 2, 104, 70);
  if (fromLogo !== null) return fromLogo;
  const letters = 20;
  const gap = 7;
  const left = (width - wordWidth('SHIBALS', letters, gap)) / 2;
  if (word(x, y, 'SHIBALS', left, 196, letters, gap) < 0) return ACCENT;
  if (Math.abs(y - 236) < 1 && Math.abs(x - width / 2) < 28) return RING;
  if (word(x, y, 'LOBBY', (width - wordWidth('LOBBY', 10, 5)) / 2, 250, 10, 5) < 0) return MUTED;
  return mix(BG, GLOW, clamp(0.35 - Math.hypot(x / width - 0.5, y / height - 0.33)) * 0.9);
}

/** El encabezado: el logo chico a la izquierda y SHIBALS al lado. */
function header(x, y) {
  const fromLogo = logo(x, y, 30, 28.5, 24);
  if (fromLogo !== null) return fromLogo;
  if (word(x, y, 'SHIBALS', 62, 21, 15, 4.5) < 0) return ACCENT;
  return BG;
}

/** Rasteriza con 4×4 muestras por píxel. */
function render(width, height, shade) {
  const pixels = [];
  const samples = 4;
  for (let py = 0; py < height; py++) {
    const row = [];
    for (let px = 0; px < width; px++) {
      let sum = [0, 0, 0];
      for (let sy = 0; sy < samples; sy++) {
        for (let sx = 0; sx < samples; sx++) {
          const color = shade(px + (sx + 0.5) / samples, py + (sy + 0.5) / samples, width, height) ?? BG;
          sum = sum.map((v, i) => v + color[i]);
        }
      }
      row.push(sum.map((v) => Math.round(v / (samples * samples))));
    }
    pixels.push(row);
  }
  return pixels;
}

/** BMP de 24 bits sin compresión (lo que acepta NSIS), con las filas de abajo hacia arriba. */
function bmp(pixels) {
  const height = pixels.length;
  const width = pixels[0].length;
  const rowSize = Math.ceil((width * 3) / 4) * 4;
  const data = Buffer.alloc(rowSize * height);
  pixels.forEach((row, y) => {
    const offset = (height - 1 - y) * rowSize;
    row.forEach(([r, g, b], x) => {
      data[offset + x * 3] = b;
      data[offset + x * 3 + 1] = g;
      data[offset + x * 3 + 2] = r;
    });
  });
  const header = Buffer.alloc(54);
  header.write('BM', 0, 'ascii');
  header.writeUInt32LE(54 + data.length, 2);
  header.writeUInt32LE(54, 10);
  header.writeUInt32LE(40, 14);
  header.writeInt32LE(width, 18);
  header.writeInt32LE(height, 22);
  header.writeUInt16LE(1, 26);
  header.writeUInt16LE(24, 28);
  header.writeUInt32LE(data.length, 34);
  header.writeInt32LE(2835, 38);
  header.writeInt32LE(2835, 42);
  return Buffer.concat([header, data]);
}

mkdirSync(OUT, { recursive: true });
writeFileSync(new URL('header.bmp', OUT), bmp(render(150, 57, header)));
writeFileSync(new URL('sidebar.bmp', OUT), bmp(render(164, 314, sidebar)));
console.log('app/nsis/header.bmp, app/nsis/sidebar.bmp');
