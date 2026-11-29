// The town's geometry as the browser needs it: which tiles can be walked on,
// paths between doors, where people stand inside a place, and which ward each
// tile lies in. Built once from the simulation's `static` reply.
import { hash32, clamp } from './util.js';

export const T = { GRASS: 0, ROAD: 1, WATER: 2, TREE: 3, FIELD: 4, BUILDING: 5, PLAZA: 6, PARK: 7 };

// Walking cost per tile kind (Infinity = cannot be crossed). Roads are quickest.
const COST = [1.8, 1, Infinity, Infinity, 3, Infinity, 1, 1.3];
const NB = [[1, 0, 1], [-1, 0, 1], [0, 1, 1], [0, -1, 1], [1, 1, 1.42], [1, -1, 1.42], [-1, 1, 1.42], [-1, -1, 1.42]];

/** Places drawn as open ground rather than as a walled building. */
export const OPEN_KINDS = new Set(['plaza', 'park', 'forest', 'street', 'gate', 'market']);
/** Pseudo-places that stand for "somewhere out of doors". */
export const AREA_KINDS = new Set(['street', 'gate', 'forest']);

class Heap {
  constructor() { this.n = []; this.f = []; }
  get size() { return this.n.length; }
  push(node, f) {
    const { n, f: fs } = this;
    let i = n.length;
    n.push(node); fs.push(f);
    while (i > 0) {
      const p = (i - 1) >> 1;
      if (fs[p] <= fs[i]) break;
      [n[p], n[i]] = [n[i], n[p]]; [fs[p], fs[i]] = [fs[i], fs[p]];
      i = p;
    }
  }
  pop() {
    const { n, f: fs } = this;
    const top = n[0];
    const ln = n.pop(); const lf = fs.pop();
    if (n.length) {
      n[0] = ln; fs[0] = lf;
      let i = 0;
      for (;;) {
        const l = 2 * i + 1, r = l + 1;
        let m = i;
        if (l < n.length && fs[l] < fs[m]) m = l;
        if (r < n.length && fs[r] < fs[m]) m = r;
        if (m === i) break;
        [n[m], n[i]] = [n[i], n[m]]; [fs[m], fs[i]] = [fs[i], fs[m]];
        i = m;
      }
    }
    return top;
  }
}

export class TownMap {
  constructor(statics) {
    const map = statics.map || { w: 1, h: 1, tiles: [0] };
    this.w = map.w;
    this.h = map.h;
    this.tiles = Uint8Array.from(map.tiles || []);
    this.places = new Map();
    this.placeList = [];
    for (const p of statics.places || []) {
      const [x, y, w, h] = p.rect || [0, 0, 1, 1];
      const place = {
        id: p.id, kind: p.kind, name: p.name, ward: p.ward,
        x, y, w, h,
        door: { x: p.door ? p.door[0] : x, y: p.door ? p.door[1] : y },
        field: p.field ? { x: p.field[0], y: p.field[1], w: p.field[2], h: p.field[3] } : null,
        open: OPEN_KINDS.has(p.kind),
      };
      place.threshold = this._threshold(place);
      this.places.set(place.id, place);
      this.placeList.push(place);
    }
    this.wards = (statics.wards || []).map((w, i) => ({ id: w.id, name: w.name, index: i }));
    this._g = new Float32Array(this.w * this.h);
    this._came = new Int32Array(this.w * this.h);
    this._stamp = new Int32Array(this.w * this.h);
    this._stampId = 0;
    this._paths = new Map();
    this._spots = new Map();
    this._claims = new Map();
    this.wardOf = this._wardTiles();
  }

  idx(x, y) { return y * this.w + x; }
  inside(x, y) { return x >= 0 && y >= 0 && x < this.w && y < this.h; }
  tile(x, y) { return this.inside(x, y) ? this.tiles[y * this.w + x] : T.GRASS; }
  walkable(x, y) { return this.inside(x, y) && COST[this.tiles[y * this.w + x]] !== Infinity; }

  /** The point on a building's wall nearest its door: where people step in and out. */
  _threshold(p) {
    const cx = clamp(p.door.x + 0.5, p.x + 0.5, p.x + p.w - 0.5);
    const cy = clamp(p.door.y + 0.5, p.y + 0.5, p.y + p.h - 0.5);
    let side = 'none';
    if (p.door.y >= p.y + p.h) side = 'bottom';
    else if (p.door.y < p.y) side = 'top';
    else if (p.door.x >= p.x + p.w) side = 'right';
    else if (p.door.x < p.x) side = 'left';
    return { x: cx, y: cy, side };
  }

  /**
   * The simulation says which ward each place is in, not where the lines run.
   * Here each tile joins the ward whose places are, taken together, nearest:
   * the middle of each ward's buildings is found, and the ground divided between them.
   */
  _wardTiles() {
    const out = new Int16Array(this.w * this.h).fill(-1);
    const acc = new Map();
    for (const p of this.placeList) {
      if (p.kind === 'forest' || p.kind === 'plaza' || p.kind === 'street' || p.kind === 'gate') continue;
      const a = acc.get(p.ward) || { x: 0, y: 0, n: 0 };
      a.x += p.x + p.w / 2; a.y += p.y + p.h / 2; a.n++;
      acc.set(p.ward, a);
    }
    const centres = Array.from(acc, ([ward, a]) => [a.x / a.n, a.y / a.n, ward]);
    if (!centres.length) return out;
    for (let y = 0; y < this.h; y++) {
      for (let x = 0; x < this.w; x++) {
        let best = Infinity, ward = -1;
        for (const c of centres) {
          const d = (c[0] - x - 0.5) ** 2 + (c[1] - y - 0.5) ** 2;
          if (d < best) { best = d; ward = c[2]; }
        }
        out[y * this.w + x] = ward;
      }
    }
    return out;
  }

  /** A* over the tile grid; returns tile-centre points from start to goal. */
  findPath(sx, sy, gx, gy) {
    sx = clamp(Math.floor(sx), 0, this.w - 1); sy = clamp(Math.floor(sy), 0, this.h - 1);
    gx = clamp(Math.floor(gx), 0, this.w - 1); gy = clamp(Math.floor(gy), 0, this.h - 1);
    const W = this.w;
    const start = sy * W + sx, goal = gy * W + gx;
    if (start === goal) return [{ x: sx + 0.5, y: sy + 0.5 }];
    const key = start * 65536 + goal;
    const hit = this._paths.get(key);
    if (hit) return hit;
    const { tiles, _g: g, _came: came, _stamp: stamp } = this;
    const id = ++this._stampId;
    const heap = new Heap();
    g[start] = 0; stamp[start] = id; came[start] = -1;
    heap.push(start, 0);
    let found = false;
    while (heap.size) {
      const cur = heap.pop();
      if (cur === goal) { found = true; break; }
      const cx = cur % W, cy = (cur / W) | 0;
      for (const [dx, dy, dc] of NB) {
        const nx = cx + dx, ny = cy + dy;
        if (nx < 0 || ny < 0 || nx >= W || ny >= this.h) continue;
        const ni = ny * W + nx;
        let c = COST[tiles[ni]];
        if (c === Infinity) { if (ni !== goal) continue; c = 1; }
        // No squeezing diagonally between two blocked tiles.
        if (dx && dy && (COST[tiles[cy * W + nx]] === Infinity || COST[tiles[ny * W + cx]] === Infinity)) continue;
        const ng = g[cur] + c * dc;
        if (stamp[ni] !== id || ng < g[ni]) {
          g[ni] = ng; stamp[ni] = id; came[ni] = cur;
          heap.push(ni, ng + Math.hypot(nx - gx, ny - gy));
        }
      }
    }
    let path;
    if (found) {
      path = [];
      for (let c = goal; c !== -1; c = came[c]) path.push({ x: (c % W) + 0.5, y: ((c / W) | 0) + 0.5 });
      path.reverse();
    } else {
      // Unreachable: cut straight across rather than strand the walker.
      path = [{ x: sx + 0.5, y: sy + 0.5 }, { x: gx + 0.5, y: gy + 0.5 }];
    }
    if (this._paths.size > 4000) this._paths.clear();
    this._paths.set(key, path);
    return path;
  }

  /** Candidate standing spots for a place (cached), in tile coordinates. */
  spots(place, zone = 'main') {
    const key = place.id + ':' + zone;
    let list = this._spots.get(key);
    if (list) return list;
    list = [];
    if (zone === 'field' && place.field) {
      const f = place.field;
      for (let y = f.y; y < f.y + f.h; y++) for (let x = f.x; x < f.x + f.w; x++) if (this.tile(x, y) === T.FIELD) list.push({ x: x + 0.5, y: y + 0.5 });
    } else if (zone === 'cell') {
      // The cells drawn behind the bars: the right-hand third of the building.
      for (let j = 0; j < 4; j++) for (let i = 0; i < 2; i++) {
        list.push({ x: place.x + place.w * 0.72 + i * place.w * 0.14, y: place.y + 0.7 + (j * (place.h - 1.4)) / 3 });
      }
    } else if (place.kind === 'street') {
      // Anywhere on the roads of the street's ward, nearest the middle of the ward first.
      for (let y = 0; y < this.h; y++) for (let x = 0; x < this.w; x++) {
        const t = this.tiles[y * this.w + x];
        if ((t === T.ROAD || t === T.PLAZA) && this.wardOf[y * this.w + x] === place.ward && Math.hypot(x - place.door.x, y - place.door.y) < 22) list.push({ x: x + 0.5, y: y + 0.5 });
      }
    } else if (place.kind === 'forest') {
      for (let y = place.y; y < place.y + place.h; y++) for (let x = place.x; x < place.x + place.w; x++) {
        if (this.walkable(x, y) && this.tile(x, y) !== T.ROAD && Math.hypot(x - place.door.x, y - place.door.y) < 12) list.push({ x: x + 0.5, y: y + 0.5 });
      }
    } else if (place.kind === 'gate') {
      for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) if (this.walkable(place.door.x + dx, place.door.y + dy)) list.push({ x: place.door.x + dx + 0.5, y: place.door.y + dy + 0.5 });
    } else if (place.kind === 'plaza' || place.kind === 'park') {
      for (let y = place.y; y < place.y + place.h; y++) for (let x = place.x; x < place.x + place.w; x++) {
        if (!this.walkable(x, y)) continue;
        // Not on the well in the middle of the plaza.
        if (place.kind === 'plaza' && Math.hypot(x + 0.5 - (place.x + place.w / 2), y + 0.5 - (place.y + place.h / 2)) < 1.1) continue;
        list.push({ x: x + 0.3, y: y + 0.35 }, { x: x + 0.75, y: y + 0.7 });
      }
    } else {
      // A building: a grid of spots inside the walls.
      const m = place.kind === 'market' ? 0.5 : 0.75;
      const nx = Math.max(1, Math.floor((place.w - 2 * m) / 0.62) + 1);
      const ny = Math.max(1, Math.floor((place.h - 2 * m) / 0.62) + 1);
      for (let j = 0; j < ny; j++) for (let i = 0; i < nx; i++) {
        list.push({
          x: place.x + m + (nx === 1 ? (place.w - 2 * m) / 2 : (i * (place.w - 2 * m)) / (nx - 1)),
          y: place.y + m + (ny === 1 ? (place.h - 2 * m) / 2 : (j * (place.h - 2 * m)) / (ny - 1)),
        });
      }
    }
    if (!list.length) list.push({ x: place.door.x + 0.5, y: place.door.y + 0.5 });
    // A fixed shuffle, so neighbours in the list are not neighbours on the floor.
    for (let i = list.length - 1; i > 0; i--) {
      const j = hash32(place.id, i, 77) % (i + 1);
      [list[i], list[j]] = [list[j], list[i]];
    }
    this._spots.set(key, list);
    return list;
  }

  /** Does this person already hold a spot here for this epoch? */
  holds(personId, place, zone, epoch) {
    const claims = this._claims.get(place.id + ':' + zone);
    const claim = claims && claims.get(personId);
    return Boolean(claim && claim.epoch === epoch);
  }

  /**
   * The spot a person keeps at a place. Stable for as long as they are known
   * there; two people never share one while both are present.
   * `epoch` lets people who are out and about drift from spot to spot.
   */
  spotFor(personId, place, zone, epoch, occupied) {
    const list = this.spots(place, zone);
    const key = place.id + ':' + zone;
    let claims = this._claims.get(key);
    if (!claims) { claims = new Map(); this._claims.set(key, claims); }
    const claim = claims.get(personId);
    const n = list.length;
    if (claim && claim.epoch === epoch && !(occupied && occupied.has(key + ':' + claim.ix))) {
      if (occupied) occupied.add(key + ':' + claim.ix);
      return list[claim.ix];
    }
    let ix = hash32(personId, place.id, epoch) % n;
    if (epoch !== 0 && claim) {
      // Drifting: prefer a spot near the last one, so strolls are short.
      const from = list[claim.ix];
      let best = ix, bestD = Infinity;
      for (let k = 0; k < 6; k++) {
        const c = hash32(personId, epoch, k) % n;
        const d = Math.hypot(list[c].x - from.x, list[c].y - from.y);
        if (d > 1.5 && d < bestD) { bestD = d; best = c; }
      }
      ix = best;
    }
    if (occupied) {
      for (let k = 0; k < n && occupied.has(key + ':' + ix); k++) ix = (ix + 1) % n;
      occupied.add(key + ':' + ix);
    }
    claims.set(personId, { ix, epoch });
    return list[ix];
  }

  /** The place whose footprint (or field) covers a tile, smallest first. */
  placeAt(tx, ty) {
    let best = null, bestArea = Infinity;
    for (const p of this.placeList) {
      if (p.kind === 'street') continue;
      const inRect = tx >= p.x && ty >= p.y && tx < p.x + p.w && ty < p.y + p.h;
      const f = p.field;
      const inField = f && tx >= f.x && ty >= f.y && tx < f.x + f.w && ty < f.y + f.h;
      if (!inRect && !inField) continue;
      const area = p.w * p.h;
      if (area < bestArea) { best = p; bestArea = area; }
    }
    return best;
  }

  /** Is this point inside a walled building's footprint? */
  indoors(place, x, y) {
    return !place.open && x >= place.x && y >= place.y && x <= place.x + place.w && y <= place.y + place.h;
  }

  /**
   * The line someone walks from one point to another: out through the door of
   * the building they are in, along the tiles, in through the door of the
   * building they are bound for.
   */
  route(from, fromPlace, to, toPlace) {
    const pts = [{ x: from.x, y: from.y }];
    let start = from;
    if (fromPlace && this.indoors(fromPlace, from.x, from.y)) {
      if (toPlace === fromPlace && this.indoors(toPlace, to.x, to.y)) { pts.push({ x: to.x, y: to.y }); return polyline(pts); }
      pts.push({ x: fromPlace.threshold.x, y: fromPlace.threshold.y });
      start = { x: fromPlace.door.x + 0.5, y: fromPlace.door.y + 0.5 };
      pts.push(start);
    }
    let goal = to;
    const tail = [];
    if (toPlace && this.indoors(toPlace, to.x, to.y)) {
      goal = { x: toPlace.door.x + 0.5, y: toPlace.door.y + 0.5 };
      tail.push({ x: toPlace.threshold.x, y: toPlace.threshold.y });
    }
    tail.push({ x: to.x, y: to.y });
    const tiles = this.findPath(start.x, start.y, goal.x, goal.y);
    // Skip the first and last tile centres when the true endpoints already lie within them.
    for (let i = 1; i < tiles.length - 1; i++) pts.push(tiles[i]);
    if (tiles.length > 1 && goal !== to) pts.push(tiles[tiles.length - 1]);
    for (const p of tail) pts.push(p);
    return polyline(pts);
  }
}

/** A polyline with cumulative lengths, for moving along at an even pace. */
export function polyline(points) {
  const pts = [points[0]];
  for (let i = 1; i < points.length; i++) {
    const a = pts[pts.length - 1], b = points[i];
    if (Math.abs(a.x - b.x) > 1e-4 || Math.abs(a.y - b.y) > 1e-4) pts.push(b);
  }
  const cum = [0];
  for (let i = 1; i < pts.length; i++) cum.push(cum[i - 1] + Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y));
  return { pts, cum, length: cum[cum.length - 1] };
}

/** The point a fraction `u` (0..1) of the way along a polyline. */
export function along(line, u, out) {
  const { pts, cum, length } = line;
  out = out || { x: 0, y: 0 };
  if (pts.length === 1 || length === 0 || u <= 0) { out.x = pts[0].x; out.y = pts[0].y; return out; }
  if (u >= 1) { out.x = pts[pts.length - 1].x; out.y = pts[pts.length - 1].y; return out; }
  const d = u * length;
  let lo = 0, hi = cum.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if (cum[mid] <= d) lo = mid; else hi = mid;
  }
  const seg = cum[hi] - cum[lo];
  const t = seg > 0 ? (d - cum[lo]) / seg : 0;
  out.x = pts[lo].x + (pts[hi].x - pts[lo].x) * t;
  out.y = pts[lo].y + (pts[hi].y - pts[lo].y) * t;
  return out;
}
