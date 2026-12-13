// 生成 wink 的应用图标：一个 256x256 的 ICO（BMP 格式），外加 PNG 用的原始像素。
// 图案：靛蓝圆角方块，中间一个白色的「w」。
const fs = require('fs');
const zlib = require('zlib');

const SIZE = 256;
const BG = [0x63, 0x66, 0xf1];      // 靛蓝
const FG = [0xff, 0xff, 0xff];      // 白

// 画一个「w」：四段笔画，\ / \ / —— 每段是一根粗线。
// 用线段的距离来判断点是否在笔画上。
function distToSegment(px, py, x0, y0, x1, y1) {
  const dx = x1 - x0, dy = y1 - y0;
  const len2 = dx * dx + dy * dy;
  let t = len2 === 0 ? 0 : ((px - x0) * dx + (py - y0) * dy) / len2;
  t = Math.max(0, Math.min(1, t));
  const cx = x0 + t * dx, cy = y0 + t * dy;
  return Math.hypot(px - cx, py - cy);
}

function strokeMask(x, y) {
  const s = SIZE;
  const px = (x / s) * 100;
  const py = (y / s) * 100;
  // 「w」的四段：从左上下来，再上来，再下来，再上来
  const segs = [
    [22, 28, 33, 72],   // 左上竖笔，略向右下
    [33, 72, 50, 40],   // 上来
    [50, 40, 62, 72],   // 下去
    [62, 72, 78, 28],   // 右上收笔
  ];
  for (const [x0, y0, x1, y1] of segs) {
    if (distToSegment(px, py, x0, y0, x1, y1) < 4.2) return true;
  }
  return false;
}

// 圆角方块
function inRoundedSquare(x, y) {
  const s = SIZE;
  const r = 48;                     // 圆角半径
  const m = 8;                      // 边距
  const l = m, t = m, rr = s - m, b = s - m;
  if (x < l || x > rr || y < t || y > b) return false;
  const cx = Math.min(Math.max(x, l + r), rr - r);
  const cy = Math.min(Math.max(y, t + r), b - r);
  const dx = x - cx, dy = y - cy;
  return dx * dx + dy * dy <= r * r;
}

// RGBA 像素（PNG 用这个顺序）
const rgba = Buffer.alloc(SIZE * SIZE * 4);
for (let y = 0; y < SIZE; y++) {
  for (let x = 0; x < SIZE; x++) {
    const o = (y * SIZE + x) * 4;
    if (!inRoundedSquare(x, y)) {
      rgba[o] = 0; rgba[o + 1] = 0; rgba[o + 2] = 0; rgba[o + 3] = 0;
      continue;
    }
    const c = strokeMask(x, y) ? FG : BG;
    rgba[o] = c[0];      // R
    rgba[o + 1] = c[1];  // G
    rgba[o + 2] = c[2];  // B
    rgba[o + 3] = 0xff;  // A
  }
}

// BMP (DIB)：ICO 用 BGRA，底部朝上
function dibBytes() {
  const header = Buffer.alloc(40);
  header.writeUInt32LE(40, 0);        // biSize
  header.writeInt32LE(SIZE, 4);       // biWidth
  header.writeInt32LE(SIZE * 2, 8);   // biHeight（含 AND 掩码）
  header.writeUInt16LE(1, 12);        // biPlanes
  header.writeUInt16LE(32, 14);       // biBitCount
  header.writeUInt32LE(0, 16);        // BI_RGB
  header.writeUInt32LE(SIZE * SIZE * 4, 20); // biSizeImage

  const rowBytes = SIZE * 4;
  const body = Buffer.alloc(rowBytes * SIZE);
  for (let y = 0; y < SIZE; y++) {
    const src = (SIZE - 1 - y) * rowBytes;
    for (let x = 0; x < SIZE; x++) {
      const s = src + x * 4;
      const d = y * rowBytes + x * 4;
      body[d] = rgba[s + 2];      // B
      body[d + 1] = rgba[s + 1];  // G
      body[d + 2] = rgba[s];      // R
      body[d + 3] = rgba[s + 3];  // A
    }
  }
  const mask = Buffer.alloc((SIZE / 8) * SIZE);   // AND 掩码全 0（用 alpha）
  return Buffer.concat([header, body, mask]);
}

// ICO 容器
function ico(dib) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);   // 1 张图
  header.writeUInt16LE(1, 4);   // 1 个目录项
  const entry = Buffer.alloc(16);
  entry[0] = SIZE === 256 ? 0 : SIZE;
  entry[1] = SIZE === 256 ? 0 : SIZE;
  entry.writeUInt16LE(1, 4);    // 颜色平面
  entry.writeUInt16LE(32, 6);   // 位深
  entry.writeUInt32LE(dib.length, 8);
  entry.writeUInt32LE(22, 12);  // 偏移
  return Buffer.concat([header, entry, dib]);
}

// PNG
function png() {
  const raw = Buffer.alloc(SIZE * (SIZE * 4 + 1));
  for (let y = 0; y < SIZE; y++) {
    raw[y * (SIZE * 4 + 1)] = 0;   // filter type 0
    rgba.copy(raw, y * (SIZE * 4 + 1) + 1, y * SIZE * 4, (y + 1) * SIZE * 4);
  }
  const chunk = (type, data) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body) >>> 0);
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(SIZE, 0);
  ihdr.writeUInt32BE(SIZE, 4);
  ihdr[8] = 8;    // bit depth
  ihdr[9] = 6;    // RGBA
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk('IHDR', ihdr),
    chunk('IDAT', zlib.deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

let crcTable = null;
function crc32(buf) {
  if (!crcTable) {
    crcTable = new Int32Array(256);
    for (let n = 0; n < 256; n++) {
      let c = n;
      for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
      crcTable[n] = c;
    }
  }
  let c = -1;
  for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  return c ^ -1;
}

const out = process.argv[2] || '.';
fs.writeFileSync(`${out}/wink.ico`, ico(dibBytes()));
fs.writeFileSync(`${out}/wink.png`, png());
console.log('已生成 wink.ico 与 wink.png');
