// The town view: a canvas that draws the generated map, its buildings, the
// overlays and the people, pans and zooms, and follows someone if asked.
//
// Scale: the ground is one cached image a pixel a tile; the buildings are a
// second cached image at a few pixels a tile, used when zoomed out; zoomed in,
// only the buildings in view are drawn, from a grid index. People come as the
// worker's flat Int32Array (eight numbers each) for the viewport alone; each
// is drawn where its walk puts it at this moment, eased between frames.
import { buildingLook, drawBuilding, groundRGB, roadRGB, ACTIVITY_COLOURS, hash, indexColour, heat, hsl, activityKey, keyColour, practiceWants } from './look.js';

const CELL = 16; // tiles per cell of the building index

export class TownMap {
  constructor(canvas, { onPick, onView, onHover } = {}) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d');
    this.onPick = onPick || (() => {});
    this.onView = onView || (() => {});
    this.onHover = onHover || (() => {});
    this.st = null;
    this.scale = 4;          // pixels a tile (CSS pixels)
    this.cx = 0; this.cy = 0; // tile at the centre of the view
    this.people = new Int32Array(0);
    this.frame = null;
    this.displaySlot = 0;
    this.rate = 0;            // slots a second, as the worker reports
    this.posX = new Float32Array(0); this.posY = new Float32Array(0); this.posStamp = new Uint32Array(0);
    this.stamp = 1;
    this.following = null;    // person id the camera keeps on
    this.coverRight = 0;      // screen pixels hidden on the right by a panel
    this.selected = null;     // person id ringed
    this.selectedPlace = null;
    this.overlay = 'none';
    this.overlayOpt = {};
    this.layers = null;
    this.overlayCanvas = null;
    this.lastView = '';
    this.hidden = new Set(); // activity names not drawn
    this.frameTimes = [];
    this.attach();
    const loop = (t) => { this.draw(t); requestAnimationFrame(loop); };
    requestAnimationFrame(loop);
  }

  // ------------------------------------------------------------ data
  setStatic(st) {
    this.st = st;
    const { w, h } = st.map;
    this.W = w; this.H = h;
    const types = st.codex.buildings;
    this.practiceWant = practiceWants(st.codex);
    this.types = types;
    // Places: positions, rects and doors.
    const n = st.places.length;
    this.placeX = new Float32Array(n); this.placeY = new Float32Array(n);
    this.doorX = new Float32Array(n); this.doorY = new Float32Array(n);
    this.placeRect = new Float32Array(n * 4);
    this.placeKind = new Array(n);
    const parcelOf = new Map(st.parcels.map((p) => [p.id, p]));
    const buildingOfPlace = new Map();
    for (const b of st.buildings) buildingOfPlace.set(b.place, b);
    this.buildingOfPlace = buildingOfPlace;
    for (const p of st.places) {
      const i = p.id;
      this.placeX[i] = p.pos[0] + 0.5; this.placeY[i] = p.pos[1] + 0.5;
      this.placeKind[i] = p.kind;
      const r = p.rect;
      const b = buildingOfPlace.get(p.id);
      const rr = b ? b.rect : r;
      this.placeRect.set([rr[0], rr[1], rr[2], rr[3]], i * 4);
      const par = b ? parcelOf.get(b.parcel) : null;
      if (par) { this.doorX[i] = par.door[0] + 0.5; this.doorY[i] = par.door[1] + 0.5; }
      else { this.doorX[i] = this.placeX[i]; this.doorY[i] = this.placeY[i]; }
    }
    // Grid index of buildings and parcels.
    this.gw = Math.ceil(w / CELL); this.gh = Math.ceil(h / CELL);
    this.grid = Array.from({ length: this.gw * this.gh }, () => []);
    this.pgrid = Array.from({ length: this.gw * this.gh }, () => []);
    for (const b of st.buildings) this.index(this.grid, b, b.rect);
    for (const p of st.parcels) this.index(this.pgrid, p, p.rect);
    this.buildingById = new Map(st.buildings.map((b) => [b.id, b]));
    this.parcelById = parcelOf;
    this.buildBase();
    this.buildTown();
    this.overlayCanvas = null;
    if (this.layers) this.buildOverlay();
    this.fit();
  }

  index(grid, item, r) {
    const x0 = Math.max(0, Math.floor(r[0] / CELL)), y0 = Math.max(0, Math.floor(r[1] / CELL));
    const x1 = Math.min(this.gw - 1, Math.floor((r[0] + r[2] - 1) / CELL)), y1 = Math.min(this.gh - 1, Math.floor((r[1] + r[3] - 1) / CELL));
    for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) grid[y * this.gw + x].push(item);
  }

  /** Ground, water and roads: one pixel a tile. */
  buildBase() {
    const { w, h, height, ground, road } = this.st.map;
    const c = document.createElement('canvas');
    c.width = w; c.height = h;
    const ctx = c.getContext('2d');
    const img = ctx.createImageData(w, h);
    for (let i = 0; i < w * h; i++) {
      let [r, g, b] = road[i] ? roadRGB(road[i]) : groundRGB(ground[i], height[i]);
      // A touch of relief: lighter facing the morning.
      if (!road[i] && ground[i] !== 1 && i % w > 0 && i >= w) { const d = (height[i] - height[i - 1 - w]) * 0.6; r += d; g += d; b += d; }
      img.data[i * 4] = r; img.data[i * 4 + 1] = g; img.data[i * 4 + 2] = b; img.data[i * 4 + 3] = 255;
    }
    ctx.putImageData(img, 0, 0);
    this.base = c;
  }

  /** Buildings at a few pixels a tile, for the zoomed-out view. */
  buildTown() {
    const k = Math.max(2, Math.min(8, Math.floor(3200 / Math.max(this.W, this.H))));
    this.townK = k;
    const c = document.createElement('canvas');
    c.width = this.W * k; c.height = this.H * k;
    const ctx = c.getContext('2d');
    // Parcels, faintly, so the plots read.
    ctx.fillStyle = 'rgba(0,0,0,0.10)';
    for (const p of this.st.parcels) { if (p.building == null) ctx.fillRect(p.rect[0] * k + 0.5, p.rect[1] * k + 0.5, p.rect[2] * k - 1, p.rect[3] * k - 1); }
    for (const b of this.st.buildings) {
      const look = buildingLook(this.types[b.type]);
      drawBuilding(ctx, look, b.rect[0] * k, b.rect[1] * k, b.rect[2] * k, b.rect[3] * k, k, b.storeys);
    }
    this.town = c;
    this.townMips = mips(c, k);
  }

  setLayers(layers) { this.layers = layers; if (this.st) this.buildOverlay(); }
  setOverlay(name, opt = {}) { this.overlay = name; this.overlayOpt = opt; if (this.st) this.buildOverlay(); }

  /** The overlay's image at the town layer's resolution, from the latest layers. */
  buildOverlay() {
    this.overlayCanvas = null;
    this.legend = null;
    const L = this.layers;
    if (!L || this.overlay === 'none') return;
    const k = this.townK;
    const c = document.createElement('canvas');
    c.width = this.W * k; c.height = this.H * k;
    const ctx = c.getContext('2d');
    const P = L.parcels;
    const parcels = this.st.parcels;
    const fill = (i, colour) => { const r = parcels[i].rect; ctx.fillStyle = colour; ctx.fillRect(r[0] * k, r[1] * k, r[2] * k, r[3] * k); };
    const districts = new Map(L.districts.map((d) => [d.id, d]));
    const leafIndex = new Map(L.districts.filter((d) => d.lowest).map((d, i) => [d.id, i]));
    switch (this.overlay) {
      case 'districts': {
        for (let i = 0; i < parcels.length; i++) fill(i, indexColour(leafIndex.get(P.district[i]) ?? 0, 60, 50, 0.45));
        // Borders: where a parcel's district differs from its neighbour's, drawn on the tile grid.
        this.legend = L.districts.filter((d) => d.lowest).map((d) => ({ colour: indexColour(leafIndex.get(d.id), 60, 50), label: d.name }));
        break;
      }
      case 'zoning': {
        for (let i = 0; i < parcels.length; i++) if (P.zone[i]) fill(i, indexColour(P.zone[i] * 3 + 1, 65, 50, 0.5));
        this.legend = L.zones.map((z, i) => i === 0 ? { colour: 'transparent', label: 'no zone: anything may be built' } : { colour: indexColour(i * 3 + 1, 65, 50), label: z });
        break;
      }
      case 'value': {
        const vals = P.land_value.filter((v) => v > 0).sort((a, b) => a - b);
        const lo = vals[Math.floor(vals.length * 0.05)] || 0, hi = vals[Math.floor(vals.length * 0.95)] || 1;
        for (let i = 0; i < parcels.length; i++) fill(i, heat((P.land_value[i] - lo) / Math.max(1e-6, hi - lo), 0.6));
        this.legend = [{ colour: heat(0), label: `${lo.toFixed(1)} a tile or less` }, { colour: heat(0.5), label: `${((lo + hi) / 2).toFixed(1)}` }, { colour: heat(1), label: `${hi.toFixed(1)} a tile or more` }];
        break;
      }
      case 'disorder': {
        const max = Math.max(0.05, ...L.districts.filter((d) => d.lowest).map((d) => d.disorder));
        for (let i = 0; i < parcels.length; i++) { const d = districts.get(P.district[i]); fill(i, heat((d ? d.disorder : 0) / max, 0.55)); }
        this.legend = L.districts.filter((d) => d.lowest).map((d) => ({ colour: heat(d.disorder / max), label: `${d.name}: ${(d.disorder * 100).toFixed(0)}` }));
        break;
      }
      case 'ownership': {
        const kinds = ['transparent', null, null, 'hsla(45,80%,55%,0.65)'];
        for (let i = 0; i < parcels.length; i++) {
          const kd = P.owner_kind[i];
          if (kd === 0) continue;
          if (kd === 1) fill(i, hsl(200 + hash(P.owner[i]) * 60, 45, 40 + hash(P.owner[i], 7) * 25, 0.55));
          else if (kd === 2) fill(i, hsl(330 + hash(P.owner[i]) * 60, 55, 45 + hash(P.owner[i], 3) * 20, 0.6));
          else fill(i, kinds[3]);
        }
        this.legend = [{ colour: hsl(215, 45, 50), label: 'households (each a shade)' }, { colour: hsl(350, 55, 52), label: 'firms (each a shade)' }, { colour: 'hsl(45,80%,55%)', label: 'the state' }, { colour: 'transparent', label: 'nobody’s' }];
        break;
      }
      case 'vacancy': {
        for (let i = 0; i < parcels.length; i++) {
          if (P.for_sale[i]) { fill(i, 'hsla(45,90%,55%,0.65)'); continue; }
          if (P.units[i] > 0) fill(i, heat(P.vacant[i] / P.units[i], 0.5));
        }
        this.legend = [{ colour: heat(0), label: 'all units taken' }, { colour: heat(1), label: 'all units empty' }, { colour: 'hsl(45,90%,55%)', label: 'for sale' }];
        break;
      }
      case 'hazard': {
        const hz = this.overlayOpt.hazard;
        ctx.lineWidth = Math.max(1, k * 0.4);
        const shown = [];
        for (const wk of L.works) {
          const shields = wk.serves.filter((e) => e.effect === 'shield' && (hz == null || e.hazard === hz));
          const others = wk.serves.filter((e) => e.effect !== 'shield');
          if (hz != null && !shields.length) continue;
          const [x, y, w, h] = wk.rect;
          const cx = (x + w / 2) * k, cy = (y + h / 2) * k;
          const colour = shields.length ? 'hsla(185,80%,55%,' : 'hsla(120,60%,55%,';
          if (wk.reach > 0) {
            ctx.fillStyle = colour + `${0.10 + 0.12 * wk.condition})`;
            ctx.strokeStyle = colour + '0.8)';
            ctx.beginPath(); ctx.arc(cx, cy, wk.reach * k, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
          } else {
            ctx.strokeStyle = colour + '0.9)'; ctx.strokeRect(x * k, y * k, w * k, h * k);
          }
          shown.push(wk);
          void others;
        }
        for (const s of L.strikes) {
          if (hz != null && s.hazard !== hz) continue;
          ctx.fillStyle = 'hsla(0,85%,55%,0.25)'; ctx.strokeStyle = 'hsla(0,85%,60%,0.9)';
          ctx.beginPath(); ctx.arc((s.centre[0] + 0.5) * k, (s.centre[1] + 0.5) * k, (s.reach || Math.max(this.W, this.H)) * k, 0, Math.PI * 2); ctx.fill(); ctx.stroke();
        }
        this.legend = [{ colour: 'hsl(185,80%,55%)', label: `works that blunt ${hz == null ? 'a hazard' : 'it'} (${shown.length}), ringed by their reach` }, { colour: 'hsl(120,60%,55%)', label: 'other works serving those near' }, { colour: 'hsl(0,85%,55%)', label: 'where it is striking now' }];
        break;
      }
    }
    this.overlayCanvas = c;
    this.overlayMips = mips(c, k);
  }

  setFrame(frame, people, perf) {
    this.frame = frame;
    this.people = people;
    if (perf) this.rate = perf.speed > 0 ? Math.max(0, perf.slotsPerSec) : 0;
    if (this.displaySlot === 0 || Math.abs(frame.slot - this.displaySlot) > 8) this.displaySlot = frame.slot;
    let maxId = 0;
    for (let i = 0; i < people.length; i += 8) if (people[i] > maxId) maxId = people[i];
    if (maxId >= this.posX.length) {
      const grow = (a, T) => { const b = new T(Math.max(maxId + 1, a.length * 2)); b.set(a); return b; };
      this.posX = grow(this.posX, Float32Array); this.posY = grow(this.posY, Float32Array); this.posStamp = grow(this.posStamp, Uint32Array);
    }
  }

  // ------------------------------------------------------------ geometry of the people
  /** Where person (record i of the current frame) is at this moment, in tiles. */
  target(i, slot, out) {
    const P = this.people;
    const id = P[i], place = P[i + 1], from = P[i + 4], to = P[i + 5];
    if (from >= 0 && to >= 0 && from < this.placeX.length && to < this.placeX.length) {
      const dep = P[i + 6], arr = P[i + 7];
      const t = arr > dep ? Math.max(0, Math.min(1, (slot - dep) / (arr - dep))) : 1;
      const ax = this.doorX[from], ay = this.doorY[from], bx = this.doorX[to], by = this.doorY[to];
      // Along the grid: across then down, or down then across, as the walker's id has it.
      const xFirst = (id & 1) === 0;
      const mx = xFirst ? bx : ax, my = xFirst ? ay : by;
      const l1 = Math.abs(mx - ax) + Math.abs(my - ay), l2 = Math.abs(bx - mx) + Math.abs(by - my);
      const d = t * (l1 + l2);
      if (d <= l1 || l2 === 0) { const u = l1 ? d / l1 : 1; out[0] = ax + (mx - ax) * u; out[1] = ay + (my - ay) * u; }
      else { const u = (d - l1) / l2; out[0] = mx + (bx - mx) * u; out[1] = my + (by - my) * u; }
      // Keep walkers off the exact centre line of the road.
      out[0] += (hash(id, 1) - 0.5) * 0.5; out[1] += (hash(id, 2) - 0.5) * 0.5;
      return;
    }
    if (place < 0 || place >= this.placeX.length) { out[0] = -1; out[1] = -1; return; }
    const r = this.placeRect;
    const j = place * 4;
    const kind = this.placeKind[place];
    if ((kind === 'building' || kind === 'square' || kind === 'green') && r[j + 2] > 0) {
      out[0] = r[j] + 0.2 + hash(id, place) * Math.max(0.2, r[j + 2] - 0.4);
      out[1] = r[j + 1] + 0.2 + hash(place, id, 9) * Math.max(0.2, r[j + 3] - 0.4);
    } else {
      const a = hash(id, 3) * Math.PI * 2, rad = 0.5 + hash(id, 4) * 2.2;
      out[0] = this.placeX[place] + Math.cos(a) * rad; out[1] = this.placeY[place] + Math.sin(a) * rad;
    }
  }

  /** Where a person is drawn now (after easing), or null if not in the current frame. */
  positionOf(id) {
    if (id == null || id >= this.posX.length || this.posStamp[id] !== this.stamp) return null;
    return [this.posX[id], this.posY[id]];
  }

  // ------------------------------------------------------------ view
  fit() {
    const { clientWidth: cw, clientHeight: ch } = this.canvas;
    this.cx = this.W / 2; this.cy = this.H / 2;
    if (this.st.map.centre) { this.cx = (this.st.map.centre[0] + this.W / 2) / 2; this.cy = (this.st.map.centre[1] + this.H / 2) / 2; }
    this.scale = Math.max(0.5, Math.min(cw / this.W, ch / this.H) * 0.98);
    this.sendView(true);
  }
  zoomTo(x, y, scale) { this.cx = x; this.cy = y; if (scale) this.scale = scale; this.sendView(true); }
  toScreen(x, y) { const { clientWidth: cw, clientHeight: ch } = this.canvas; return [(x - this.cx) * this.scale + cw / 2, (y - this.cy) * this.scale + ch / 2]; }
  toTile(sx, sy) { const { clientWidth: cw, clientHeight: ch } = this.canvas; return [(sx - cw / 2) / this.scale + this.cx, (sy - ch / 2) / this.scale + this.cy]; }
  viewRect(margin = 0) {
    const { clientWidth: cw, clientHeight: ch } = this.canvas;
    const w = cw / this.scale, h = ch / this.scale;
    return [this.cx - w / 2 - margin * w, this.cy - h / 2 - margin * h, w * (1 + 2 * margin), h * (1 + 2 * margin)];
  }
  sendView(force) {
    if (!this.st) return;
    const r = this.viewRect(0.15).map((v) => Math.round(v));
    // The whole town in view: ask for everyone with a rect that covers the map.
    const rect = [Math.max(-2, r[0]), Math.max(-2, r[1]), Math.min(this.W + 4, r[2]), Math.min(this.H + 4, r[3])];
    const key = rect.join(',') + '|' + this.following;
    if (!force && key === this.lastView) return;
    this.lastView = key;
    this.onView(rect, this.following);
  }

  attach() {
    const c = this.canvas;
    let drag = null;
    c.addEventListener('pointerdown', (e) => { c.setPointerCapture(e.pointerId); drag = { x: e.clientX, y: e.clientY, cx: this.cx, cy: this.cy, moved: false }; });
    c.addEventListener('pointermove', (e) => {
      const rect = c.getBoundingClientRect();
      if (drag) {
        const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
        if (Math.abs(dx) + Math.abs(dy) > 4) drag.moved = true;
        if (drag.moved) {
          if (this.following != null) this.following = null;
          this.cx = drag.cx - dx / this.scale; this.cy = drag.cy - dy / this.scale;
          this.clamp();
          this.sendView();
        }
      } else {
        this.hover = [e.clientX - rect.left, e.clientY - rect.top];
      }
    });
    c.addEventListener('pointerleave', () => { this.hover = null; this.onHover(null); });
    c.addEventListener('pointerup', (e) => {
      const rect = c.getBoundingClientRect();
      if (drag && !drag.moved) this.pick(e.clientX - rect.left, e.clientY - rect.top);
      drag = null;
    });
    c.addEventListener('wheel', (e) => {
      e.preventDefault();
      const rect = c.getBoundingClientRect();
      const sx = e.clientX - rect.left, sy = e.clientY - rect.top;
      const [tx, ty] = this.toTile(sx, sy);
      const f = Math.exp(-e.deltaY * (e.deltaMode === 1 ? 0.05 : 0.0018));
      this.scale = Math.max(0.4, Math.min(48, this.scale * f));
      if (this.following == null) { const [nx, ny] = this.toTile(sx, sy); this.cx += tx - nx; this.cy += ty - ny; }
      this.clamp();
      this.sendView();
    }, { passive: false });
    c.addEventListener('dblclick', (e) => {
      const rect = c.getBoundingClientRect();
      const [tx, ty] = this.toTile(e.clientX - rect.left, e.clientY - rect.top);
      this.zoomTo(tx, ty, Math.min(48, this.scale * 2));
    });
    new ResizeObserver(() => this.resize()).observe(c);
  }

  clamp() {
    if (!this.st) return;
    this.cx = Math.max(-10, Math.min(this.W + 10, this.cx));
    this.cy = Math.max(-10, Math.min(this.H + 10, this.cy));
  }

  resize() {
    const dpr = window.devicePixelRatio || 1;
    const c = this.canvas;
    c.width = Math.round(c.clientWidth * dpr); c.height = Math.round(c.clientHeight * dpr);
    this.dpr = dpr;
    this.sendView(true);
  }

  /** The person nearest a screen point, if one is close enough; else the building or parcel there. */
  pick(sx, sy) {
    const found = this.personAt(sx, sy, 10);
    if (found != null) { this.onPick({ person: found }); return; }
    const [tx, ty] = this.toTile(sx, sy);
    const b = this.buildingAt(tx, ty);
    if (b) { this.onPick({ place: b.place, building: b.id, parcel: b.parcel }); return; }
    const p = this.parcelAt(tx, ty);
    if (p) { this.onPick({ parcel: p.id }); return; }
    this.onPick({ tile: [Math.floor(tx), Math.floor(ty)] });
  }

  personAt(sx, sy, radius) {
    let best = null, bestD = radius * radius;
    const P = this.people;
    for (let i = 0; i < P.length; i += 8) {
      const id = P[i];
      const p = this.positionOf(id);
      if (!p) continue;
      const [x, y] = this.toScreen(p[0], p[1]);
      const d = (x - sx) ** 2 + (y - sy) ** 2;
      if (d < bestD) { bestD = d; best = id; }
    }
    return best;
  }
  buildingAt(tx, ty) {
    const gx = Math.floor(tx / CELL), gy = Math.floor(ty / CELL);
    if (gx < 0 || gy < 0 || gx >= this.gw || gy >= this.gh) return null;
    return this.grid[gy * this.gw + gx].find((b) => tx >= b.rect[0] && ty >= b.rect[1] && tx < b.rect[0] + b.rect[2] && ty < b.rect[1] + b.rect[3]) || null;
  }
  parcelAt(tx, ty) {
    const gx = Math.floor(tx / CELL), gy = Math.floor(ty / CELL);
    if (gx < 0 || gy < 0 || gx >= this.gw || gy >= this.gh) return null;
    return this.pgrid[gy * this.gw + gx].find((p) => tx >= p.rect[0] && ty >= p.rect[1] && tx < p.rect[0] + p.rect[2] && ty < p.rect[1] + p.rect[3]) || null;
  }

  // ------------------------------------------------------------ drawing
  draw(t) {
    const ctx = this.ctx;
    const dt = this.lastT ? Math.min(0.1, (t - this.lastT) / 1000) : 0;
    this.lastT = t;
    if (!this.st || !this.canvas.width) return;
    const t0 = performance.now();
    const dpr = this.dpr || 1;
    const cw = this.canvas.clientWidth, ch = this.canvas.clientHeight;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.fillStyle = '#121a1f';
    ctx.fillRect(0, 0, cw, ch);
    // The clock between frames: chase the latest frame's slot at the rate the worker is stepping.
    if (this.frame) {
      const goal = this.frame.slot;
      if (this.rate > 0) this.displaySlot = Math.min(goal + 0.999, Math.max(goal - 3, this.displaySlot + dt * this.rate));
      else this.displaySlot += (goal - this.displaySlot) * Math.min(1, dt * 8);
    }
    // Follow camera: ease onto the followed person.
    if (this.following != null) {
      const p = this.positionOf(this.following);
      // Keep them in the middle of what is not covered by the inspector on the right.
      const off = (this.coverRight || 0) / 2 / this.scale;
      if (p) { const k = Math.min(1, dt * 4); this.cx += (p[0] + off - this.cx) * k; this.cy += (p[1] - this.cy) * k; this.sendView(); }
    }
    const s = this.scale;
    const [ox, oy] = this.toScreen(0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(this.base, ox, oy, this.W * s, this.H * s);
    const [vx, vy, vw, vh] = this.viewRect(0);
    if (s <= this.townK * 1.6) {
      ctx.imageSmoothingEnabled = s < this.townK;
      ctx.drawImage(pickMip(this.townMips, s), ox, oy, this.W * s, this.H * s);
    } else {
      this.drawBuildings(ctx, vx, vy, vw, vh, s);
    }
    if (this.overlayCanvas) {
      ctx.imageSmoothingEnabled = true;
      ctx.drawImage(pickMip(this.overlayMips, s), ox, oy, this.W * s, this.H * s);
    }
    if (this.selectedPlace != null && this.placeRect) {
      const j = this.selectedPlace * 4;
      const [x, y] = this.toScreen(this.placeRect[j], this.placeRect[j + 1]);
      ctx.strokeStyle = '#d8b25c'; ctx.lineWidth = 2;
      ctx.strokeRect(x - 1, y - 1, this.placeRect[j + 2] * s + 2, this.placeRect[j + 3] * s + 2);
    }
    this.drawPeople(ctx, dt, vx, vy, vw, vh, s);
    if (s >= 9) this.drawLabels(ctx, vx, vy, vw, vh, s);
    this.drawHover(ctx);
    const ms = performance.now() - t0;
    this.frameTimes.push(ms);
    if (this.frameTimes.length > 240) this.frameTimes.shift();
  }

  drawBuildings(ctx, vx, vy, vw, vh, s) {
    const x0 = Math.max(0, Math.floor(vx / CELL)), y0 = Math.max(0, Math.floor(vy / CELL));
    const x1 = Math.min(this.gw - 1, Math.floor((vx + vw) / CELL)), y1 = Math.min(this.gh - 1, Math.floor((vy + vh) / CELL));
    const seen = new Set();
    if (s >= 10) {
      ctx.strokeStyle = 'rgba(0,0,0,0.18)'; ctx.lineWidth = 1;
      for (let gy = y0; gy <= y1; gy++) for (let gx = x0; gx <= x1; gx++) for (const p of this.pgrid[gy * this.gw + gx]) {
        if (seen.has(p)) continue; seen.add(p);
        const [x, y] = this.toScreen(p.rect[0], p.rect[1]);
        ctx.strokeRect(x + 0.5, y + 0.5, p.rect[2] * s - 1, p.rect[3] * s - 1);
      }
      seen.clear();
    }
    for (let gy = y0; gy <= y1; gy++) for (let gx = x0; gx <= x1; gx++) for (const b of this.grid[gy * this.gw + gx]) {
      if (seen.has(b)) continue; seen.add(b);
      const [x, y] = this.toScreen(b.rect[0], b.rect[1]);
      drawBuilding(ctx, buildingLook(this.types[b.type]), x, y, b.rect[2] * s, b.rect[3] * s, s, b.storeys);
    }
  }

  drawLabels(ctx, vx, vy, vw, vh, s) {
    ctx.font = `${Math.min(13, 9 + s * 0.15)}px system-ui, sans-serif`;
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    const x0 = Math.max(0, Math.floor(vx / CELL)), y0 = Math.max(0, Math.floor(vy / CELL));
    const x1 = Math.min(this.gw - 1, Math.floor((vx + vw) / CELL)), y1 = Math.min(this.gh - 1, Math.floor((vy + vh) / CELL));
    const seen = new Set();
    for (let gy = y0; gy <= y1; gy++) for (let gx = x0; gx <= x1; gx++) for (const b of this.grid[gy * this.gw + gx]) {
      if (seen.has(b)) continue; seen.add(b);
      const wpx = b.rect[2] * s;
      if (wpx < 70 && s < 20) continue;
      const [x, y] = this.toScreen(b.rect[0] + b.rect[2] / 2, b.rect[1] + b.rect[3]);
      const text = b.name.length * 6 > wpx + 40 ? b.name.slice(0, Math.max(4, Math.floor((wpx + 40) / 6))) + '…' : b.name;
      ctx.fillStyle = 'rgba(0,0,0,0.55)';
      const tw = ctx.measureText(text).width;
      ctx.fillRect(x - tw / 2 - 3, y + 2, tw + 6, 14);
      ctx.fillStyle = '#eee'; ctx.fillText(text, x, y + 9);
    }
  }

  drawPeople(ctx, dt, vx, vy, vw, vh, s) {
    const P = this.people;
    if (!P.length) return;
    this.stamp++;
    const out = [0, 0];
    const k = 1 - Math.exp(-dt * 7);
    const slot = this.displaySlot;
    const size = Math.max(1.6, Math.min(7, s * 0.32));
    const buckets = new Map();
    const acts = this.st.activities;
    for (let i = 0; i < P.length; i += 8) {
      const id = P[i];
      this.target(i, slot, out);
      if (out[0] < 0) continue;
      let x = this.posX[id], y = this.posY[id];
      const fresh = this.posStamp[id] !== this.stamp - 1;
      if (fresh || Math.abs(x - out[0]) + Math.abs(y - out[1]) > 30) { x = out[0]; y = out[1]; }
      else { x += (out[0] - x) * k; y += (out[1] - y) * k; }
      this.posX[id] = x; this.posY[id] = y; this.posStamp[id] = this.stamp;
      if (x < vx - 1 || y < vy - 1 || x > vx + vw + 1 || y > vy + vh + 1) continue;
      const act = activityKey(acts, P[i + 2], P[i + 3], this.practiceWant);
      if (this.hidden.has(act)) continue;
      let b = buckets.get(act);
      if (!b) { b = []; buckets.set(act, b); }
      b.push(x, y, P[i + 3]);
    }
    for (const [act, b] of buckets) {
      ctx.fillStyle = keyColour(act);
      ctx.beginPath();
      for (let j = 0; j < b.length; j += 3) {
        const [sx, sy] = this.toScreen(b[j], b[j + 1]);
        const z = (b[j + 2] & 8) ? size * 0.7 : size;
        if (s >= 6) { ctx.moveTo(sx + z / 2, sy); ctx.arc(sx, sy, z / 2, 0, Math.PI * 2); } else ctx.rect(sx - z / 2, sy - z / 2, z, z);
      }
      ctx.fill();
    }
    if (s >= 6) {
      // Those who keep the peace wear a ring.
      ctx.strokeStyle = 'rgba(90,180,240,0.9)'; ctx.lineWidth = 1;
      ctx.beginPath();
      for (let i = 0; i < P.length; i += 8) {
        if (!(P[i + 3] & 32)) continue;
        const p = this.positionOf(P[i]);
        if (!p) continue;
        const [sx, sy] = this.toScreen(p[0], p[1]);
        ctx.moveTo(sx + size, sy); ctx.arc(sx, sy, size, 0, Math.PI * 2);
      }
      ctx.stroke();
    }
    for (const id of [this.selected, this.following]) {
      const p = this.positionOf(id);
      if (!p) continue;
      const [sx, sy] = this.toScreen(p[0], p[1]);
      ctx.strokeStyle = '#d8b25c'; ctx.lineWidth = 2;
      ctx.beginPath(); ctx.arc(sx, sy, size + 5, 0, Math.PI * 2); ctx.stroke();
    }
  }

  drawHover(ctx) {
    if (!this.hover) return;
    const [hx, hy] = this.hover;
    const id = this.personAt(hx, hy, 8);
    if (id !== this.hoverId) {
      this.hoverId = id;
      let place = null;
      if (id == null) { const [tx, ty] = this.toTile(hx, hy); const b = this.buildingAt(tx, ty); if (b) place = b; }
      this.onHover(id != null ? { person: id, record: this.recordOf(id) } : place ? { building: place } : null, hx, hy);
    }
  }

  recordOf(id) {
    const P = this.people;
    for (let i = 0; i < P.length; i += 8) if (P[i] === id) return Array.from(P.subarray(i, i + 8));
    return null;
  }

  /** Mean and worst of the last few seconds of draw times, in ms. */
  drawStats() {
    const a = this.frameTimes;
    if (!a.length) return { mean: 0, max: 0 };
    return { mean: a.reduce((x, y) => x + y, 0) / a.length, max: Math.max(...a) };
  }
}

/** Halvings of a layer drawn at k pixels a tile, so that a zoomed-out view scales down a small image, not a large one. */
function mips(c, k) {
  const out = [{ c, k }];
  let cur = c, kk = k;
  while (cur.width > 512 && kk > 0.5) {
    const n = document.createElement('canvas');
    n.width = Math.ceil(cur.width / 2); n.height = Math.ceil(cur.height / 2);
    const x = n.getContext('2d');
    x.imageSmoothingEnabled = true; x.imageSmoothingQuality = 'high';
    x.drawImage(cur, 0, 0, n.width, n.height);
    cur = n; kk /= 2;
    out.push({ c: n, k: kk });
  }
  return out;
}
/** The smallest level with at least as many pixels a tile as the screen shows. */
function pickMip(list, scale) {
  let best = list[0];
  for (const m of list) if (m.k >= scale) best = m;
  return best.c;
}
