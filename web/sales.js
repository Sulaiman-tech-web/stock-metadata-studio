'use strict';
// Reads the sales reports contributors download from stock portals and works out what sells.
// The portals don't document their columns, so they are recognised by header name and can be
// corrected by hand in the UI. No DOM here: webapp/sales.test.mjs runs this file in Node.
(function (root) {
  const MAX_ASSETS = 500; // kept per file, best sellers first
  const FIELDS = ['title', 'filename', 'id', 'keywords', 'sales'];
  const HEADERS = {
    title: [/^(asset |content |file |image |media |video |resource )?(title|judul)$/, /^(asset|content|image|resource) name$/, /^(name|nama)$/, /^(asset |image )?(description|deskripsi)$/],
    filename: [/^original (file ?)?name$/, /^(original )?file ?name$/, /^nama (file|berkas)( asli)?$/],
    id: [/^(asset|image|content|file|media|photo|video|item|resource)( id| number|id)$/, /^id( aset| konten)?$/],
    keywords: [/^(key ?words?|tags?|kata kunci)$/],
    sales: [/^(total |number of |no\.? of |# ?(of )?|jumlah )?(downloads?|sales|sold|licen[sc]es|units|unduhan|penjualan|terjual)( count)?$/, /^(quantity|qty|jumlah|count)$/],
  };
  const SALE_HINT = /(date|tanggal|royalt|earning|revenue|commission|pendapatan|komisi|payout|licen[sc]e type)/; // one row = one sale
  const STOP = new Set('a an and are as at by for from in into is it its of on or over the to under up with without yang dan di ke dari untuk dengan pada atau'.split(' '));

  const norm = (s) => String(s ?? '').normalize('NFKC').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
  const stem = (s) => String(s ?? '').trim().toLowerCase().replace(/^.*[\\/]/, '').replace(/\.[a-z0-9]{2,5}$/, '');
  const headerKey = (s) => String(s ?? '').toLowerCase().replace(/[_\-:]+/g, ' ').replace(/\s+/g, ' ').trim();
  const words = (s) => norm(s).split(' ').filter(w => w.length > 2 && !STOP.has(w) && !/^\d+$/.test(w));

  /** Report bytes → text. Excel's "Unicode text" is UTF-16; old exports are Windows-1252. */
  function decode(bytes) {
    if (bytes[0] === 0x50 && bytes[1] === 0x4b) throw new Error('Ini file Excel (.xlsx). Buka di Excel/Sheets, lalu simpan sebagai CSV.');
    if (bytes[0] === 0xff && bytes[1] === 0xfe) return new TextDecoder('utf-16le').decode(bytes);
    if (bytes[0] === 0xfe && bytes[1] === 0xff) return new TextDecoder('utf-16be').decode(bytes);
    try { return new TextDecoder('utf-8', { fatal: true }).decode(bytes); } catch { return new TextDecoder('windows-1252').decode(bytes); }
  }

  function splitRows(text, delim) {
    const rows = []; let row = [], cell = '', quoted = false;
    const endRow = () => { row.push(cell); if (row.some(c => c.trim())) rows.push(row.map(c => c.trim())); row = []; cell = ''; };
    for (let i = 0; i < text.length; i++) {
      const c = text[i];
      if (quoted) { if (c !== '"') cell += c; else if (text[i + 1] === '"') { cell += '"'; i++; } else quoted = false; }
      else if (c === '"' && !cell.trim()) { quoted = true; cell = ''; }
      else if (c === delim) { row.push(cell); cell = ''; }
      else if (c === '\n' || c === '\r') { if (c === '\r' && text[i + 1] === '\n') i++; endRow(); }
      else cell += c;
    }
    endRow();
    return rows;
  }
  function parseCsv(text) {
    text = text.replace(/^\uFEFF/, '');
    const sep = text.match(/^sep=(.)\r?\n/i);
    if (sep) return splitRows(text.slice(sep[0].length), sep[1]);
    // The right delimiter gives the most rows with the same (>1) number of cells.
    const sample = text.slice(0, 20000); let best = ',', bestScore = 0;
    for (const d of [',', ';', '\t']) {
      const widths = new Map(); for (const r of splitRows(sample, d)) if (r.length > 1) widths.set(r.length, (widths.get(r.length) || 0) + 1);
      const score = Math.max(0, ...[...widths].map(([w, n]) => n * 100 + w));
      if (score > bestScore) { best = d; bestScore = score; }
    }
    return splitRows(text, best);
  }

  /** "1,234" / "1.234" / "12" → number; anything that is not a whole count → null. */
  function count(s) {
    s = String(s ?? '').trim();
    if (/^\d{1,3}([.,\s]\d{3})+$/.test(s)) return +s.replace(/\D/g, '');
    return /^\d+([.,]0+)?$/.test(s) ? parseInt(s, 10) : null;
  }

  const matchField = (field, cell) => HEADERS[field].findIndex(re => re.test(headerKey(cell)));
  /** Finds the header row (reports often start with a few summary lines) and the columns. */
  function guess(rows) {
    let header = -1, hits = 0;
    rows.slice(0, 15).forEach((r, i) => { const n = r.filter(c => SALE_HINT.test(headerKey(c)) || FIELDS.some(f => matchField(f, c) >= 0)).length; if (n > hits && r.length > 1) { hits = n; header = i; } });
    const width = Math.max(0, ...rows.slice(0, 50).map(r => r.length));
    const map = { title: -1, filename: -1, id: -1, keywords: -1, sales: -1 };
    if (header < 0) return { header, map, width, kind: 'sales' };
    for (const f of FIELDS) {
      let rank = Infinity;
      rows[header].forEach((c, i) => {
        const m = matchField(f, c); if (m < 0 || m >= rank) return;
        // "Sales" may hold money: only a column of whole numbers is a count.
        if (f === 'sales' && !rows.slice(header + 1, header + 200).every(r => !r[i] || count(r[i]) !== null)) return;
        rank = m; map[f] = i;
      });
    }
    const perSale = rows[header].some(c => SALE_HINT.test(headerKey(c)));
    return { header, map, width, kind: map.sales >= 0 || perSale || map.keywords < 0 ? 'sales' : 'catalog' };
  }

  /** One entry per asset: {t: title, f: filename, k: keywords, n: sales}. A catalogue has n = 0. */
  function aggregate(rows, { header, map, kind }) {
    const at = (r, f) => (map[f] >= 0 ? r[map[f]] || '' : ''); const byKey = new Map();
    for (const r of rows.slice(header + 1)) {
      const t = at(r, 'title').slice(0, 200), f = at(r, 'filename').slice(0, 200), id = at(r, 'id');
      const key = id ? 'i' + id : f ? 'f' + stem(f) : norm(t) ? 't' + norm(t) : '';
      if (!key || (!t && !f)) continue;
      const n = kind === 'catalog' ? 0 : map.sales >= 0 ? count(at(r, 'sales')) || 0 : 1;
      let a = byKey.get(key); if (!a) byKey.set(key, a = { t: '', f: '', k: [], n: 0 });
      a.t ||= t; a.f ||= f; a.n += n;
      if (!a.k.length) a.k = [...new Set(at(r, 'keywords').split(/[,;|]/).map(s => s.trim().toLowerCase()).filter(Boolean))].slice(0, 50);
    }
    const all = [...byKey.values()].filter(a => kind === 'catalog' || a.n > 0).sort((a, b) => b.n - a.n);
    return kind === 'catalog' ? all.slice(0, 5000) : all.slice(0, MAX_ASSETS);
  }

  /** Joins all sales files; titles and keywords they lack come from `known` assets ({t, f, k}). */
  function learn(sources, known = []) {
    const byFile = new Map(), byTitle = new Map();
    for (const a of [...known, ...sources.filter(s => s.kind === 'catalog').flatMap(s => s.assets)]) {
      if (a.f && !byFile.get(stem(a.f))?.k.length) byFile.set(stem(a.f), a);
      if (a.t && !byTitle.get(norm(a.t))?.k.length) byTitle.set(norm(a.t), a);
    }
    const merged = new Map(); let untitled = 0;
    for (const a of sources.filter(s => s.kind === 'sales').flatMap(s => s.assets)) {
      const hit = (a.f && byFile.get(stem(a.f))) || (a.t && byTitle.get(norm(a.t))) || null;
      const t = a.t || hit?.t || ''; if (!norm(t)) { untitled++; continue; }
      const m = merged.get(norm(t)) || { t, f: '', k: [], n: 0 };
      m.n += a.n; m.f ||= a.f || hit?.f || ''; if (!m.k.length) m.k = a.k.length ? a.k : hit?.k || []; merged.set(norm(t), m);
    }
    const assets = [...merged.values()].sort((a, b) => b.n - a.n);
    const sales = assets.reduce((s, a) => s + a.n, 0), mean = assets.length ? sales / assets.length : 0;
    // Average sales of the assets that carry a term, pulled towards the overall average when only
    // a few do. Plain totals would just list the words used most often.
    const terms = new Map();
    for (const a of assets) for (const w of new Set(a.k.length ? a.k : words(a.t))) { const x = terms.get(w) || { w, c: 0, n: 0 }; x.c++; x.n += a.n; terms.set(w, x); }
    const top = [...terms.values()].filter(x => x.c >= 2).map(x => ({ ...x, lift: mean ? (x.n + 3 * mean) / (x.c + 3) / mean : 0 }))
      .filter(x => x.lift >= 1).sort((a, b) => b.lift - a.lift || b.c - a.c).slice(0, 25);
    return { assets, sales, untitled, withKeywords: assets.filter(a => a.k.length).length, terms: top };
  }

  /** What to show the AI for one asset: best sellers about the same thing first, then the rest.
   *  The asset itself is left out, or the AI would be told not to reuse its own title. */
  function examples(learned, context, max = 6, self = '') {
    const ctx = new Set(words(context));
    const near = (a) => new Set([...words(a.t), ...a.k.flatMap(words)].filter(w => ctx.has(w))).size;
    return { titles: learned.assets.filter(a => !self || stem(a.f) !== stem(self)).map(a => ({ a, s: ctx.size ? near(a) : 0 })).sort((x, y) => y.s - x.s || y.a.n - x.a.n).slice(0, max).map(x => x.a.t), keywords: learned.terms.map(x => x.w) };
  }

  root.SalesReport = { FIELDS, decode, parseCsv, guess, aggregate, learn, examples, norm, stem };
})(globalThis);
