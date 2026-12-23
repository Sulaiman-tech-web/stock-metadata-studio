// Decoder check without a browser: node webapp/video/test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import createDecoder from './pkg/decoder.js';

async function extract(data) {
  const d = await createDecoder({
    readAt(ptr, size, pos) {
      const part = data.subarray(pos, pos + size);
      d.HEAPU8.set(part, ptr);
      return part.length;
    },
  });
  const failed = d._extract(data.length, 1024, 8000);
  const width = d._width(), height = d._height(), at = d._pixels();
  return {
    failed, width, height, rotation: d._rotate(), codec: d.UTF8ToString(d._codec()), error: d.UTF8ToString(d._error()),
    px: failed ? null : (x, y) => [...d.HEAPU8.subarray(at + (y * width + x) * 4, at + (y * width + x) * 4 + 4)],
  };
}
const file = (name) => readFileSync(new URL(`./testdata/${name}`, import.meta.url));

// 10-bit HEVC whose only keyframe is black: a later, visible frame must be picked.
let r = await extract(file('hevc10-fade.mov'));
assert.equal(r.failed, 0, r.error);
assert.deepEqual([r.codec, r.width, r.height, r.rotation], ['hevc', 320, 180, 0]);
assert.ok(r.px(5, 90)[0] > 200, `kolom merah terlalu gelap: ${r.px(5, 90)}`);

// Animation on an empty white background: the artwork (nested boxes) is complete only near the end.
r = await extract(file('hevc-late.mov'));
assert.equal(r.failed, 0, r.error);
assert.ok(r.px(90, 90)[2] > 200 && r.px(90, 90)[0] < 60, `gambar belum lengkap: ${r.px(90, 90)}`);

// Phone clip stored sideways.
r = await extract(file('hevc-rotated.mov'));
assert.equal(r.failed, 0, r.error);
assert.equal(r.rotation, 270);

// White artwork on transparency stays visible (dark backdrop).
r = await extract(file('prores4444-alpha.mov'));
assert.equal(r.failed, 0, r.error);
assert.equal(r.codec, 'prores');
assert.ok(r.px(80, 45)[0] > 240 && r.px(5, 5)[0] < 60, `${r.px(80, 45)} / ${r.px(5, 5)}`);

// Damaged files give an error, not a crash.
for (const bad of [file('hevc10-fade.mov').subarray(0, 3000), Buffer.alloc(5000, 7), Buffer.from('x')]) {
  r = await extract(bad);
  assert.ok(r.failed && r.error, 'file rusak harus ditolak');
}
console.log('decoder video: semua test lulus');
