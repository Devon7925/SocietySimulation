// How things look. Nothing here knows any particular good, trade or building:
// every colour, glyph and shape is derived from the seeds the codex carries
// (a good's Glyph, a building type's six style bytes) and from the kinds the
// engine knows (building classes, kinds of ground, activities).

export const hsl = (h, s, l, a = 1) => `hsla(${((h % 360) + 360) % 360},${s}%,${l}%,${a})`;

/** A small stable hash of numbers, 0..1. */
export function hash(...xs) {
  let h = 2166136261 >>> 0;
  for (const x of xs) { h ^= (x | 0) + 0x9e3779b9; h = Math.imul(h ^ (h >>> 15), 0x85ebca6b) >>> 0; h ^= h >>> 13; }
  return (h >>> 0) / 4294967296;
}

// Building classes are the engine's kinds; each has a family of shapes, and the style bytes vary it.
export const CLASSES = ['dwelling', 'lodging', 'works', 'ground', 'venue', 'store', 'hall', 'infra'];
const CLASS_HUE = { dwelling: 28, lodging: 330, works: 12, ground: 85, venue: 285, store: 45, hall: 210, infra: 175 };

const typeLooks = new Map();
/** The look of a building type: fill, roof, edge and mark, from its class and style seeds. */
export function buildingLook(type) {
  if (!type) return { fill: '#777', roof: '#555', edge: '#333', mark: 0, pattern: 0, ground: false, hue: 0 };
  let l = typeLooks.get(type.id);
  if (l && l.name === type.name) return l;
  const st = type.style || [0, 0, 0, 0, 0, 0];
  const cls = type.class || 'works';
  const base = CLASS_HUE[cls] ?? 0;
  const hue = base + ((st[1] / 255) - 0.5) * 50;
  const sat = cls === 'ground' ? 30 + (st[2] / 255) * 25 : 18 + (st[2] / 255) * 34;
  const light = cls === 'ground' ? 30 + (st[3] / 255) * 12 : 42 + (st[3] / 255) * 18;
  l = {
    name: type.name, cls, hue,
    fill: hsl(hue, sat, light),
    roof: hsl(hue + ((st[0] / 255) - 0.5) * 40, sat + 8, light - 14),
    edge: hsl(hue, sat, light - 26),
    light: hsl(hue, sat + 10, light + 18),
    roofKind: st[0] % 4,   // 0 flat, 1 ridge along x, 2 ridge along y, 3 hipped
    mark: st[4] % 8,       // ornament glyph
    pattern: st[5] % 4,    // rows for worked ground, panes for lodgings...
    ground: cls === 'ground',
  };
  typeLooks.set(type.id, l);
  return l;
}

/** Draw a building at screen rect (x, y, w, h) with `s` pixels a tile. Detail rises with size. */
export function drawBuilding(ctx, look, x, y, w, h, s, storeys = 1, cond = 1) {
  if (look.ground) {
    ctx.fillStyle = look.fill;
    ctx.fillRect(x, y, w, h);
    if (s >= 4) {
      ctx.strokeStyle = look.edge; ctx.lineWidth = Math.max(1, s * 0.08);
      ctx.beginPath();
      const step = Math.max(3, s * (0.5 + look.pattern * 0.25));
      if (look.pattern % 2 === 0) { for (let yy = y + step / 2; yy < y + h; yy += step) { ctx.moveTo(x + 1, yy); ctx.lineTo(x + w - 1, yy); } }
      else { for (let xx = x + step / 2; xx < x + w; xx += step) { ctx.moveTo(xx, y + 1); ctx.lineTo(xx, y + h - 1); } }
      ctx.stroke();
    }
    return;
  }
  const inset = Math.min(w, h) > 6 ? Math.max(1, s * 0.12) : 0;
  const bx = x + inset, by = y + inset, bw = w - 2 * inset, bh = h - 2 * inset;
  if (s >= 3 && storeys > 1) {
    // A shadow that grows with height.
    ctx.fillStyle = 'rgba(0,0,0,0.28)';
    const d = Math.min(s * 0.35 * storeys, s * 1.6);
    ctx.fillRect(bx + d * 0.6, by + d * 0.6, bw, bh);
  }
  ctx.fillStyle = look.fill;
  ctx.fillRect(bx, by, bw, bh);
  if (s < 3) return;
  // Roof.
  ctx.fillStyle = look.roof;
  if (look.cls === 'infra') {
    const r = Math.min(bw, bh) / 2;
    ctx.beginPath(); ctx.arc(bx + bw / 2, by + bh / 2, r * 0.8, 0, Math.PI * 2); ctx.fill();
  } else if (look.roofKind === 1 || look.roofKind === 2) {
    const alongX = look.roofKind === 1 ? bw >= bh : bw < bh;
    if (alongX) { ctx.fillRect(bx, by, bw, bh / 2); } else { ctx.fillRect(bx, by, bw / 2, bh); }
    ctx.strokeStyle = look.light; ctx.lineWidth = Math.max(1, s * 0.06);
    ctx.beginPath();
    if (alongX) { ctx.moveTo(bx, by + bh / 2); ctx.lineTo(bx + bw, by + bh / 2); } else { ctx.moveTo(bx + bw / 2, by); ctx.lineTo(bx + bw / 2, by + bh); }
    ctx.stroke();
  } else if (look.roofKind === 3) {
    const m = Math.min(bw, bh) * 0.28;
    ctx.fillRect(bx + m, by + m, bw - 2 * m, bh - 2 * m);
  }
  // Classes that take customers or hold offices wear a border.
  if (look.cls === 'hall' || look.cls === 'venue' || look.cls === 'lodging') {
    ctx.strokeStyle = look.cls === 'hall' ? look.light : look.edge; ctx.lineWidth = Math.max(1, s * 0.12);
    ctx.strokeRect(bx + ctx.lineWidth / 2, by + ctx.lineWidth / 2, bw - ctx.lineWidth, bh - ctx.lineWidth);
  } else {
    ctx.strokeStyle = look.edge; ctx.lineWidth = 1;
    ctx.strokeRect(bx + 0.5, by + 0.5, bw - 1, bh - 1);
  }
  if (cond < 0.5) { ctx.fillStyle = `rgba(30,20,10,${(0.5 - cond) * 1.2})`; ctx.fillRect(bx, by, bw, bh); }
  if (s >= 7) drawMark(ctx, look.mark, bx + bw / 2, by + bh / 2, Math.min(bw, bh, s * 2.2) * 0.3, look.light);
}

/** One of eight small ornaments, centred at (x, y) with radius r. */
export function drawMark(ctx, mark, x, y, r, colour) {
  ctx.save();
  ctx.fillStyle = colour; ctx.strokeStyle = colour; ctx.lineWidth = Math.max(1, r * 0.3);
  ctx.beginPath();
  switch (mark) {
    case 0: ctx.arc(x, y, r * 0.45, 0, Math.PI * 2); ctx.fill(); break;
    case 1: ctx.moveTo(x - r, y); ctx.lineTo(x + r, y); ctx.moveTo(x, y - r); ctx.lineTo(x, y + r); ctx.stroke(); break;
    case 2: ctx.arc(x, y, r * 0.7, 0, Math.PI * 2); ctx.stroke(); break;
    case 3: ctx.moveTo(x, y - r); ctx.lineTo(x + r, y + r * 0.8); ctx.lineTo(x - r, y + r * 0.8); ctx.closePath(); ctx.fill(); break;
    case 4: ctx.moveTo(x, y - r); ctx.lineTo(x + r, y); ctx.lineTo(x, y + r); ctx.lineTo(x - r, y); ctx.closePath(); ctx.fill(); break;
    case 5: ctx.moveTo(x - r, y - r); ctx.lineTo(x + r, y + r); ctx.moveTo(x + r, y - r); ctx.lineTo(x - r, y + r); ctx.stroke(); break;
    case 6: ctx.rect(x - r * 0.6, y - r * 0.6, r * 1.2, r * 1.2); ctx.fill(); break;
    default: ctx.moveTo(x - r, y + r * 0.5); ctx.lineTo(x, y - r * 0.6); ctx.lineTo(x + r, y + r * 0.5); ctx.stroke(); break;
  }
  ctx.restore();
}

// ------------------------------------------------------------ glyphs for goods and resources

const glyphCache = new Map();
/** A data URL for a good's (or resource's) procedural icon, from its Glyph seeds. */
export function glyphURL(glyph, size = 18) {
  if (!glyph) return '';
  const key = `${glyph.shape}|${glyph.hue}|${glyph.tone}|${glyph.mark}|${size}`;
  let url = glyphCache.get(key);
  if (url) return url;
  const c = document.createElement('canvas');
  const dpr = 2;
  c.width = c.height = size * dpr;
  const ctx = c.getContext('2d');
  ctx.scale(dpr, dpr);
  drawGlyph(ctx, glyph, size / 2, size / 2, size * 0.44);
  url = c.toDataURL();
  glyphCache.set(key, url);
  return url;
}

export function glyphColour(glyph) {
  if (!glyph) return '#888';
  const tone = glyph.tone / 255;
  return hsl(glyph.hue, 35 + tone * 40, 42 + (1 - tone) * 22);
}

export function drawGlyph(ctx, g, x, y, r) {
  const fill = glyphColour(g);
  const dark = hsl(g.hue, 30, 18);
  const shape = g.shape >= 200 ? (g.shape - 200) % 7 : g.shape % 7;
  ctx.fillStyle = fill; ctx.strokeStyle = dark; ctx.lineWidth = Math.max(1, r * 0.14);
  ctx.beginPath();
  const poly = (n, rot = -Math.PI / 2, rr = r) => { for (let i = 0; i < n; i++) { const a = rot + (i / n) * Math.PI * 2; const px = x + Math.cos(a) * rr, py = y + Math.sin(a) * rr; if (i) ctx.lineTo(px, py); else ctx.moveTo(px, py); } ctx.closePath(); };
  switch (shape) {
    case 0: ctx.arc(x, y, r * 0.9, 0, Math.PI * 2); break;
    case 1: ctx.rect(x - r * 0.8, y - r * 0.8, r * 1.6, r * 1.6); break;
    case 2: poly(4, 0, r); break;
    case 3: poly(3, -Math.PI / 2, r); break;
    case 4: poly(6, 0, r * 0.95); break;
    case 5: ctx.moveTo(x, y - r); ctx.quadraticCurveTo(x + r, y + r * 0.2, x, y + r); ctx.quadraticCurveTo(x - r, y + r * 0.2, x, y - r); break;
    default: poly(5, -Math.PI / 2, r * 0.95); break;
  }
  ctx.fill(); ctx.stroke();
  if (g.shape >= 200) { ctx.strokeStyle = hsl(g.hue, 20, 85, 0.7); ctx.setLineDash([r * 0.2, r * 0.2]); ctx.stroke(); ctx.setLineDash([]); }
  drawMark(ctx, g.mark % 8, x, y, r * 0.42, hsl(g.hue, 20, 92, 0.9));
}

// ------------------------------------------------------------ terrain and activities

/** RGB of a map tile from its ground kind and height (-128..127). */
export function groundRGB(ground, height) {
  const h = height / 127;
  switch (ground) {
    case 1: { const d = Math.max(0, -h); return [28 - d * 12, 62 - d * 22, 92 - d * 20]; }       // water
    case 2: return [58 + h * 20, 78 + h * 18, 62 + h * 10];                                      // wet
    case 3: return [104 + h * 30, 98 + h * 26, 86 + h * 20];                                     // rough
    case 4: return [36 + h * 18, 64 + h * 20, 40 + h * 10];                                      // cover
    default: return [78 + h * 34, 96 + h * 30, 62 + h * 18];                                      // open
  }
}
export function roadRGB(q) { const t = q / 255; return [120 + t * 70, 110 + t * 66, 94 + t * 60]; }

// Activities are the engine's fixed kinds (ACTIVITY_NAMES); colours by what sort of thing they are.
export const ACTIVITY_COLOURS = {
  idle: '#b8b4a8', travel: '#f0efec', sleep: '#5866a8', practice: '#e0a84a', work: '#4fc47a', gig: '#8ad65a', shop: '#e6d25a', seek: '#c99be0',
  patrol: '#5ab4f0', attend: '#7f9cf5', vote: '#4c8cff', protest: '#ff6a3d', rebel: '#ff2d2d', campaign: '#f07ad0', corvee: '#a08060', jailed: '#777777', crime: '#d63b8a', leaving: '#999999', tend: '#6fa83a',
};
/** Practices are most of what people do; on the map they are coloured by the want each mostly answers. */
export const WANT_COLOURS = {
  rest: '#5866a8', sustenance: '#e0a84a', company: '#f08fb8', diversion: '#b07df0', health: '#5ad6c8', comfort: '#c98a5a', safety: '#8fa0b8', standing: '#e8e070', other: '#d0b080',
};
/** The legend key of a person record: the activity's name, or for a practice "p:<want>". */
export function activityKey(acts, code, flags, practiceWant) {
  const a = acts[code] || 'idle';
  if (a !== 'practice') return a;
  const p = (flags >> 8) - 1;
  return 'p:' + ((p >= 0 && practiceWant[p]) || 'other');
}
export function keyColour(k) { return k.startsWith('p:') ? WANT_COLOURS[k.slice(2)] || WANT_COLOURS.other : ACTIVITY_COLOURS[k] || '#fff'; }
export function keyLabel(k) { return k.startsWith('p:') ? (k === 'p:rest' ? 'resting' : `for ${k.slice(2)}`) : k; }
export function keyWords(k) { return k.startsWith('p:') ? (k === 'p:rest' ? 'asleep or resting' : `at a practice, for ${k.slice(2)}`) : ACTIVITY_WORDS[k] || k; }
/** The want each practice mostly answers, by practice id. */
export function practiceWants(codex) {
  return (codex.practices || []).map((p) => (p.yields && p.yields.length ? p.yields.slice().sort((a, b) => b[1] - a[1])[0][0] : 'other'));
}
export const ACTIVITY_WORDS = {
  idle: 'at leisure', travel: 'walking', sleep: 'asleep', practice: 'at a pastime or meal', work: 'at work', gig: 'on a gig', shop: 'shopping', seek: 'looking for work or a roof',
  patrol: 'on patrol', attend: 'attending', vote: 'voting', protest: 'protesting', rebel: 'in revolt', campaign: 'campaigning', corvee: 'at public labour', jailed: 'locked up', crime: 'up to no good', leaving: 'leaving town', tend: 'working for their own house',
};

/** A distinct colour for an index (districts, zones, owners), well spread on the wheel. */
export function indexColour(i, s = 55, l = 52, a = 1) { return hsl((i * 137.508) % 360, s, l, a); }

/** A ramp from cool to hot, t in 0..1. */
export function heat(t, a = 0.7) {
  t = Math.max(0, Math.min(1, t));
  return hsl(220 - t * 220, 70, 35 + t * 20, a);
}
