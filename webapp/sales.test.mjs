// node webapp/sales.test.mjs
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
vm.runInThisContext(readFileSync(new URL('../web/sales.js', import.meta.url), 'utf8'));
const S = globalThis.SalesReport;
const load = (text) => { const rows = S.parseCsv(text); const g = S.guess(rows); return { rows, g, assets: S.aggregate(rows, g) }; };

{ // one row per sale, summary lines above the header, quoted commas, repeated asset
  const { g, assets } = load('\uFEFFReport for December\r\nTotal,3\r\nDate,Asset ID,Title,Original file name,Royalty\r\n2026-12-01,11,"Red apple, wooden table",apple.jpg,$0.33\r\n2026-12-02,11,"Red apple, wooden table",apple.jpg,$1.10\r\n2026-12-02,12,"Say ""hi""",hi.eps,$0.33\r\n');
  assert.equal(g.header, 2); assert.equal(g.kind, 'sales'); assert.equal(g.map.sales, -1);
  assert.deepEqual(assets, [{ t: 'Red apple, wooden table', f: 'apple.jpg', k: [], n: 2 }, { t: 'Say "hi"', f: 'hi.eps', k: [], n: 1 }]);
}
{ // totals per asset, semicolons, thousands, unsold rows dropped
  const { assets } = load('Name;Downloads;Tags\nSunset beach;1.234;"sunset, beach"\nCity;0;city\nForest;12;forest');
  assert.deepEqual(assets.map(a => a.n), [1234, 12]); assert.deepEqual(assets[0].k, ['sunset', 'beach']);
}
{ // money in "Sales" is not a count: each row is one sale
  const { g, assets } = load('Title,Sales,Date\nA cat,0.33,x\nA cat,2.40,y\n'); assert.equal(g.map.sales, -1); assert.equal(assets[0].n, 2);
}
{ // no recognisable header: nothing is guessed, manual mapping works
  const rows = S.parseCsv('foo,Blue sky,3\nbar,Green hill,1\n'); const g = S.guess(rows); assert.equal(g.header, -1); assert.equal(S.aggregate(rows, g).length, 0);
  assert.deepEqual(S.aggregate(rows, { ...g, map: { ...g.map, title: 1, sales: 2 } }).map(a => a.n), [3, 1]);
}
{ // an upload CSV is a catalogue: supplies keywords, never counts as sales
  const cat = load('Filename,Title,Keywords,Category\napple.eps,Red apple,"apple, fruit",7\nzzz.jpg,Never sold,"dust",1\n'); assert.equal(cat.g.kind, 'catalog');
  const rep = load('Original name,Date\napple.jpg,x\napple.jpg,y\nlost.jpg,z\n');
  const l = S.learn([{ kind: 'sales', assets: rep.assets }, { kind: 'catalog', assets: cat.assets }]);
  assert.deepEqual(l.assets, [{ t: 'Red apple', f: 'apple.jpg', k: ['apple', 'fruit'], n: 2 }]);
  assert.equal(S.examples(l, '', 6, 'APPLE.eps').titles.length, 0); assert.equal(l.untitled, 1); assert.equal(l.sales, 2);
}
{ // same asset in two portals adds up; common-but-weak words rank below words that sell
  const mk = (t, k, n) => ({ t, f: '', k, n });
  const l = S.learn([{ kind: 'sales', assets: [mk('Gold frame', ['gold', 'design'], 50), mk('Gold ring', ['gold', 'design'], 40), mk('Plain a', ['design'], 1), mk('Plain b', ['design'], 1), mk('Plain c', ['design', 'dull'], 1), mk('Plain d', ['design', 'dull'], 1)] }, { kind: 'sales', assets: [mk('gold  FRAME', [], 5)] }]);
  assert.equal(l.assets[0].n, 55); assert.equal(l.terms[0].w, 'gold'); assert(!l.terms.some(x => x.w === 'dull'));
  assert.equal(S.examples(l, 'plain_c_final.jpg').titles.length, 6); assert(S.examples(l, 'plain-thing.eps').titles[0].startsWith('Plain')); assert.equal(S.examples(l, 'IMG_1234').titles[0], 'Gold frame');
}
assert.equal(S.decode(new Uint8Array([0x63, 0x61, 0x66, 0xe9])), 'café');
assert.equal(S.decode(new Uint8Array([0xff, 0xfe, 0x61, 0])), 'a');
assert.throws(() => S.decode(new Uint8Array([0x50, 0x4b, 3, 4])), /xlsx/);
assert.deepEqual(S.parseCsv(''), []);
console.log('laporan penjualan: semua test lulus');
