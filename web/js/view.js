// The town on a canvas: ground and buildings cached as a picture, people
// animated on top. The simulation only says where each person is and, when
// they are walking, where from, where to and between which moments; this
// module turns that into smooth movement along the tiles.
import { clamp, hash32 } from './util.js';
import { TownMap, along, AREA_KINDS } from './townmap.js';
import { drawGround, drawFigure, skyTint, FLAG } from './draw.js';

const LAYER_TILE = 32; // pixels per tile in the cached ground picture
const WANDER = {
  // activity -> how many slots a person stays put before drifting to another spot nearby
  street: { patrol: 2, stroll: 2, beg: 4, campaign: 3, steal: 3, idle: 6, protest: 6, rebel: 2 },
  open: { stroll: 3, play: 2, forage: 3, work: 3, campaign: 3, beg: 5, rebel: 3 },
  field: { work: 4 },
};

export class TownView {
  constructor(canvas, hooks = {}) {
    this.canvas = canvas;
    this.ctx = canvas.getContext('2d');
    this.hooks = hooks;
    this.town = null;
    this.layers = [];
    this.people = new Map();
    this.order = [];
    this.frame = null;
    this.time = 0;          // the moment being drawn, in slots (fractional)
    this.animate = true;    // false at high speed: no easing, people jump
    this.cam = { x: 0, y: 0, z: 16 };
    this.followId = null;
    this.selected = null;   // { type: 'person' | 'place', id }
    this.playerId = null;   // the townsperson the player lives as
    this.hover = null;
    this.bubble = null;     // { id, text, until }: a thought shown over someone's head
    this.insets = { left: 0, right: 0 };
    this.cssW = 0; this.cssH = 0; this.dpr = 1;
    this.activities = [];
    this.perDay = 96;
    this._pos = { x: 0, y: 0 };
    this._wallLast = 0;
    this._bindInput();
  }

  // ------------------------------------------------------------- world

  setStatics(statics, keepCamera = false) {
    this.town = new TownMap(statics);
    this.activities = statics.activities || [];
    this.perDay = statics.slots_per_day || 96;
    this._buildLayers();
    this._wardCentres = null;
    this.people.clear();
    if (!keepCamera) this.fit();
  }

  _buildLayers() {
    const { w, h } = this.town;
    const base = document.createElement('canvas');
    base.width = w * LAYER_TILE; base.height = h * LAYER_TILE;
    drawGround(base.getContext('2d'), this.town, LAYER_TILE);
    this.layers = [{ canvas: base, tile: LAYER_TILE }];
    // Smaller copies for when the camera is far out, so the picture does not shimmer.
    let prev = base, tile = LAYER_TILE;
    while (tile > 8) {
      tile /= 2;
      const c = document.createElement('canvas');
      c.width = w * tile; c.height = h * tile;
      const cx = c.getContext('2d');
      cx.imageSmoothingQuality = 'high';
      cx.drawImage(prev, 0, 0, c.width, c.height);
      this.layers.push({ canvas: c, tile });
      prev = c;
    }
  }

  resize() {
    const r = this.canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    this.cssW = Math.max(1, r.width); this.cssH = Math.max(1, r.height); this.dpr = dpr;
    const W = Math.round(this.cssW * dpr), H = Math.round(this.cssH * dpr);
    if (this.canvas.width !== W || this.canvas.height !== H) { this.canvas.width = W; this.canvas.height = H; }
  }

  /** The part of the canvas not covered by panels. */
  visible() {
    let left = this.insets.left, right = this.cssW - this.insets.right;
    if (right - left < 160) { left = 0; right = this.cssW; }
    return { left, right, cx: (left + right) / 2, cy: this.cssH / 2, w: right - left, h: this.cssH };
  }

  fit() {
    if (!this.town) return;
    this.resize();
    const v = this.visible();
    this.cam.z = clamp(Math.min(v.w / this.town.w, v.h / this.town.h) * 0.98, this.minZoom(), 64);
    this.cam.x = this.town.w / 2; this.cam.y = this.town.h / 2;
  }
  minZoom() { return this.town ? Math.max(4, Math.min(this.cssW / this.town.w, this.cssH / this.town.h) * 0.6) : 4; }

  zoomBy(factor, sx, sy) {
    const v = this.visible();
    if (sx == null) { sx = v.cx; sy = v.cy; }
    const before = this.toWorld(sx, sy);
    this.cam.z = clamp(this.cam.z * factor, this.minZoom(), 64);
    if (this.followId == null) {
      this.cam.x = before.x - (sx - v.cx) / this.cam.z;
      this.cam.y = before.y - (sy - v.cy) / this.cam.z;
    }
    this._clampCam();
  }
  _clampCam() {
    if (!this.town) return;
    this.cam.x = clamp(this.cam.x, 0, this.town.w);
    this.cam.y = clamp(this.cam.y, 0, this.town.h);
  }
  toWorld(sx, sy) {
    const v = this.visible();
    return { x: this.cam.x + (sx - v.cx) / this.cam.z, y: this.cam.y + (sy - v.cy) / this.cam.z };
  }
  toScreen(x, y) {
    const v = this.visible();
    return { x: v.cx + (x - this.cam.x) * this.cam.z, y: v.cy + (y - this.cam.y) * this.cam.z };
  }

  /** Centre the camera on a point of the town (in tiles), zooming in if far out. */
  lookAt(x, y, minZoom = 0) {
    this.cam.x = x; this.cam.y = y;
    if (this.cam.z < minZoom) this.cam.z = minZoom;
    this._clampCam();
  }

  // ------------------------------------------------------------ frames

  actName(ix) { return this.activities[ix] || 'idle'; }

  _zone(place, act) {
    if (place.field && act === 'work') return 'field';
    // Prisoners are kept in the cells at the far end of the watch house.
    if (place.kind === 'watchhouse' && act === 'jailed') return 'cell';
    return 'main';
  }
  _epoch(place, zone, act, slot, id) {
    const table = zone === 'field' ? WANDER.field : place.kind === 'street' ? WANDER.street : place.open ? WANDER.open : null;
    const every = table && table[act];
    return every ? 1 + Math.floor((slot + (hash32(id, 5) % every)) / every) : 0;
  }

  /**
   * Take in a frame from the simulation. Row: [id, place, activity, from, to, depart, arrive, flags].
   * `snap` places everyone at once, with no easing (after loading, or when time has jumped).
   */
  setFrame(frame, snap = false) {
    if (!this.town || !frame) return;
    const prevSlot = this.frame ? this.frame.slot : frame.slot;
    if (Math.abs(frame.slot - prevSlot) > 2) snap = true;
    this.frame = frame;
    if (!this.animate) this.time = frame.slot;
    else if (snap) this.time = frame.slot - 1;
    const town = this.town;
    const seen = new Set();
    const occupied = new Set();
    const waiting = [];
    let unknown = false;
    for (const row of frame.people || []) {
      const id = row[0];
      let p = this.people.get(id);
      const fresh = !p;
      if (!p) {
        p = { id, x: 0, y: 0, tx: 0, ty: 0, walk: null, walkKey: '', local: null, at: -1, moving: false, flags: 0, act: 'idle', place: -1 };
        this.people.set(id, p);
      }
      seen.add(id);
      p.place = row[1];
      p.act = this.actName(row[2]);
      p.flags = row[7] | 0;
      const from = row[3], to = row[4], dep = row[5], arr = row[6];
      if (from >= 0 && to >= 0) {
        const key = `${from}>${to}@${dep}-${arr}`;
        if (p.walkKey !== key) {
          const a = town.places.get(from), b = town.places.get(to);
          if (!a || !b) { unknown = true; p.walk = null; p.walkKey = ''; continue; }
          const start = fresh || snap ? town.spotFor(id, a, 'main', 0) : { x: p.x, y: p.y };
          const startPlace = fresh || snap ? a : town.places.get(p.at) || a;
          const dest = town.spotFor(id, b, 'main', 0);
          p.walk = { line: town.route(start, startPlace, dest, b), dep, arr: Math.max(arr, dep + 1e-3), to };
          p.walkKey = key;
          p.local = null;
          p.tx = dest.x; p.ty = dest.y;
        }
        continue;
      }
      if (p.walk) { p.at = p.walk.to; p.walk = null; p.walkKey = ''; }
      const place = town.places.get(p.place);
      if (!place) { unknown = true; continue; }
      const zone = this._zone(place, p.act);
      const epoch = this._epoch(place, zone, p.act, frame.slot, id);
      const job = { p, place, zone, epoch, fresh };
      // Those who already hold a spot keep it; newcomers choose among what is left.
      if (town.holds(id, place, zone, epoch)) this._settle(job, occupied, snap);
      else waiting.push(job);
    }
    for (const job of waiting) this._settle(job, occupied, snap);
    for (const id of Array.from(this.people.keys())) if (!seen.has(id)) this.people.delete(id);
    this.order = Array.from(this.people.values());
    if (unknown && this.hooks.onUnknownPlace) this.hooks.onUnknownPlace();
  }

  _settle(job, occupied, snap) {
    const { p, place, zone, epoch, fresh } = job;
    const spot = this.town.spotFor(p.id, place, zone, epoch, occupied);
    const moved = Math.abs(spot.x - p.tx) > 0.01 || Math.abs(spot.y - p.ty) > 0.01;
    p.tx = spot.x; p.ty = spot.y;
    if (fresh || snap || !this.animate) {
      p.x = spot.x; p.y = spot.y; p.local = null;
    } else if (moved || (!p.local && (Math.abs(p.x - spot.x) > 0.05 || Math.abs(p.y - spot.y) > 0.05))) {
      // A short walk within or between places that the simulation does not count as travel.
      const line = this.town.route({ x: p.x, y: p.y }, this.town.places.get(p.at), spot, place);
      const dur = clamp(line.length / 9, 0.12, 1.6);
      p.local = { line, t0: this.time, t1: this.time + dur };
    }
    p.at = place.id;
  }

  /** Where everyone is at the moment `this.time`. */
  _advance() {
    const t = this.time;
    for (const p of this.order) {
      if (p.walk) {
        const u = clamp((t - p.walk.dep) / (p.walk.arr - p.walk.dep), 0, 1);
        along(p.walk.line, u, this._pos);
        p.moving = u > 0 && u < 1 && p.walk.line.length > 0.05;
        p.x = this._pos.x; p.y = this._pos.y;
      } else if (p.local) {
        const u = clamp((t - p.local.t0) / (p.local.t1 - p.local.t0), 0, 1);
        along(p.local.line, u, this._pos);
        p.x = this._pos.x; p.y = this._pos.y;
        p.moving = u < 1;
        if (u >= 1) p.local = null;
      } else {
        p.x = p.tx; p.y = p.ty; p.moving = false;
      }
    }
  }

  personPos(id) {
    const p = this.people.get(id);
    return p ? { x: p.x, y: p.y } : null;
  }

  // ------------------------------------------------------------ drawing

  draw(now) {
    const ctx = this.ctx;
    if (!this.town) return;
    this.resize();
    const dt = Math.min(0.1, (now - (this._wallLast || now)) / 1000);
    this._wallLast = now;
    this._advance();
    // Follow.
    if (this.followId != null) {
      const p = this.people.get(this.followId);
      if (p) {
        const k = this._snapFollow ? 1 : 1 - Math.exp(-dt * 7);
        this.cam.x += (p.x - this.cam.x) * k;
        this.cam.y += (p.y - 0.4 - this.cam.y) * k;
        this._snapFollow = false;
      }
    }
    const z = this.cam.z;
    const v = this.visible();
    const ox = v.cx - this.cam.x * z, oy = v.cy - this.cam.y * z;
    ctx.setTransform(this.dpr, 0, 0, this.dpr, 0, 0);
    ctx.fillStyle = '#0f100e';
    ctx.fillRect(0, 0, this.cssW, this.cssH);
    // Ground.
    let layer = this.layers[0];
    for (const l of this.layers) if (l.tile >= z) layer = l;
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = 'high';
    ctx.drawImage(layer.canvas, ox, oy, this.town.w * z, this.town.h * z);

    const hour = ((this.time % this.perDay) + this.perDay) % this.perDay / (this.perDay / 24);
    const sky = skyTint(hour);
    if (sky.d < 1) {
      ctx.globalCompositeOperation = 'multiply';
      ctx.fillStyle = sky.css;
      ctx.fillRect(ox, oy, this.town.w * z, this.town.h * z);
      ctx.globalCompositeOperation = 'source-over';
      this._windows(ctx, ox, oy, z, 1 - sky.d);
    }
    this._wardNames(ctx, ox, oy, z);
    this._selection(ctx, ox, oy, z);
    this._route(ctx, ox, oy, z);

    // People, nearest the bottom of the screen last.
    const list = this.order;
    list.sort((a, b) => a.y - b.y || a.id - b.id);
    const phase = now / 1000;
    const pad = z * 2;
    const who = { id: 0, flags: 0, asleep: false, moving: false, phase };
    for (const p of list) {
      const sx = ox + p.x * z, sy = oy + p.y * z;
      if (sx < -pad || sy < -pad || sx > this.cssW + pad || sy > this.cssH + pad) continue;
      who.id = p.id; who.flags = p.flags; who.moving = p.moving;
      who.asleep = p.act === 'sleep' && !p.moving;
      if (p.act === 'protest') who.flags |= FLAG.PROTEST;
      if (p.act === 'rebel') who.flags |= FLAG.REBEL;
      if (p.act === 'jailed') who.flags |= FLAG.JAILED;
      const isSel = this.selected && this.selected.type === 'person' && this.selected.id === p.id;
      if (isSel || p.id === this.playerId) this._ring(ctx, sx, sy, z, p.id === this.playerId && !isSel ? '#d8b25c' : '#f0efec', phase);
      drawFigure(ctx, sx, sy, z, who);
    }
    this._placeLabels(ctx, ox, oy, z);
    this._personLabels(ctx, ox, oy, z);
  }

  _ring(ctx, sx, sy, z, colour, phase) {
    const r = Math.max(6, z * 0.5) * (1 + Math.sin(phase * 3) * 0.05);
    ctx.save();
    ctx.strokeStyle = 'rgba(0,0,0,0.5)'; ctx.lineWidth = 4;
    ctx.beginPath(); ctx.ellipse(sx, sy, r, r * 0.45, 0, 0, 7); ctx.stroke();
    ctx.strokeStyle = colour; ctx.lineWidth = 2;
    ctx.beginPath(); ctx.ellipse(sx, sy, r, r * 0.45, 0, 0, 7); ctx.stroke();
    ctx.restore();
  }

  /** Warm light in buildings where someone is awake after dark. */
  _windows(ctx, ox, oy, z, dark) {
    const lit = new Map();
    for (const p of this.order) {
      if (p.walk || p.act === 'sleep') continue;
      const place = this.town.places.get(p.at);
      if (place && !place.open && this.town.indoors(place, p.x, p.y)) lit.set(place.id, place);
    }
    if (!lit.size) return;
    ctx.save();
    ctx.globalCompositeOperation = 'lighter';
    for (const place of lit.values()) {
      const cx = ox + (place.x + place.w / 2) * z, cy = oy + (place.y + place.h / 2) * z;
      const r = Math.max(place.w, place.h) * z * 0.75;
      const g = ctx.createRadialGradient(cx, cy, 0, cx, cy, r);
      g.addColorStop(0, `rgba(255,190,110,${0.42 * dark})`);
      g.addColorStop(0.55, `rgba(255,170,90,${0.2 * dark})`);
      g.addColorStop(1, 'rgba(255,160,80,0)');
      ctx.fillStyle = g;
      ctx.fillRect(cx - r, cy - r, r * 2, r * 2);
    }
    ctx.restore();
  }

  _wardNames(ctx, ox, oy, z) {
    if (z > 22 || !this.town.wards.length) return;
    if (!this._wardCentres) {
      const acc = new Map();
      const { w, h } = this.town;
      for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
        const id = this.town.wardOf[y * w + x];
        if (id < 0) continue;
        const a = acc.get(id) || { x: 0, y: 0, n: 0 };
        a.x += x + 0.5; a.y += y + 0.5; a.n++;
        acc.set(id, a);
      }
      this._wardCentres = this.town.wards.map((wd) => { const a = acc.get(wd.id); return a ? { name: wd.name, x: a.x / a.n, y: a.y / a.n } : null; }).filter(Boolean);
    }
    ctx.save();
    ctx.font = `600 ${clamp(z * 1.5, 12, 26)}px system-ui, sans-serif`;
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.fillStyle = 'rgba(250,246,232,0.36)';
    try { ctx.letterSpacing = '0.18em'; } catch { /* older browsers */ }
    for (const c of this._wardCentres) ctx.fillText(c.name.toUpperCase(), ox + c.x * z, oy + c.y * z);
    ctx.restore();
  }

  _selection(ctx, ox, oy, z) {
    const mark = (ref, colour, width) => {
      if (!ref || ref.type !== 'place') return;
      const p = this.town.places.get(ref.id);
      if (!p) return;
      ctx.save();
      ctx.strokeStyle = colour; ctx.lineWidth = width;
      ctx.setLineDash(AREA_KINDS.has(p.kind) ? [6, 5] : []);
      if (p.kind === 'street' || p.kind === 'gate') {
        ctx.beginPath(); ctx.arc(ox + (p.door.x + 0.5) * z, oy + (p.door.y + 0.5) * z, z * 1.2, 0, 7); ctx.stroke();
      } else {
        ctx.strokeRect(ox + p.x * z - 2, oy + p.y * z - 2, p.w * z + 4, p.h * z + 4);
        if (p.field) ctx.strokeRect(ox + p.field.x * z - 2, oy + p.field.y * z - 2, p.field.w * z + 4, p.field.h * z + 4);
      }
      ctx.restore();
    };
    if (this.hover && this.hover.type === 'place') mark(this.hover, 'rgba(240,239,236,0.45)', 1.5);
    mark(this.selected, '#f0efec', 2);
  }

  /** The way ahead for whoever is being followed. */
  _route(ctx, ox, oy, z) {
    const id = this.followId != null ? this.followId : this.selected && this.selected.type === 'person' ? this.selected.id : null;
    const p = id != null ? this.people.get(id) : null;
    if (!p || !p.walk || p.walk.line.length < 1) return;
    const { pts, cum, length } = p.walk.line;
    const done = clamp((this.time - p.walk.dep) / (p.walk.arr - p.walk.dep), 0, 1) * length;
    ctx.save();
    ctx.strokeStyle = 'rgba(240,239,236,0.55)';
    ctx.lineWidth = Math.max(1.5, z * 0.08);
    ctx.setLineDash([Math.max(2, z * 0.18), Math.max(4, z * 0.3)]);
    ctx.lineCap = 'round';
    ctx.beginPath();
    ctx.moveTo(ox + p.x * z, oy + p.y * z);
    for (let i = 1; i < pts.length; i++) if (cum[i] > done) ctx.lineTo(ox + pts[i].x * z, oy + pts[i].y * z);
    ctx.stroke();
    const end = pts[pts.length - 1];
    ctx.setLineDash([]);
    ctx.fillStyle = 'rgba(240,239,236,0.8)';
    ctx.beginPath(); ctx.arc(ox + end.x * z, oy + end.y * z, Math.max(2, z * 0.12), 0, 7); ctx.fill();
    ctx.restore();
  }

  _text(ctx, text, x, y, size, weight = 600, colour = '#f6f3ea') {
    ctx.font = `${weight} ${size}px system-ui, -apple-system, "Segoe UI", sans-serif`;
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    ctx.lineJoin = 'round';
    ctx.strokeStyle = 'rgba(16,15,12,0.85)'; ctx.lineWidth = 3.5;
    ctx.strokeText(text, x, y);
    ctx.fillStyle = colour;
    ctx.fillText(text, x, y);
  }

  _placeLabels(ctx, ox, oy, z) {
    const selId = this.selected && this.selected.type === 'place' ? this.selected.id : -1;
    const hovId = this.hover && this.hover.type === 'place' ? this.hover.id : -1;
    // Labels that would run into one already drawn are left out; the chosen place and the larger places go first.
    if (!this._labelOrder || this._labelOrderFor !== this.town) {
      this._labelOrder = this.town.placeList.slice().sort((a, b) => (a.kind === 'home') - (b.kind === 'home') || b.w * b.h - a.w * a.h);
      this._labelOrderFor = this.town;
    }
    const order = this._labelOrder.slice().sort((a, b) => (b.id === selId || b.id === hovId) - (a.id === selId || a.id === hovId));
    const placed = this._personLabelBoxes(ctx, ox, oy, z);
    for (const p of order) {
      const special = p.id === selId || p.id === hovId;
      if (p.kind === 'street') { if (!special) continue; }
      else if (p.kind === 'home') { if (z < 22 && !special) continue; }
      else if (z < 11 && !special) continue;
      let x = ox + (p.x + p.w / 2) * z, y = oy + p.y * z - 9;
      if (p.kind === 'forest') { x = ox + (p.door.x + 6) * z; y = oy + (p.y + 2.5) * z; }
      else if (p.open && p.kind !== 'market') y = oy + (p.y + p.h / 2) * z + (p.kind === 'plaza' ? z * 2.1 : 0);
      if (p.kind === 'gate' || p.kind === 'street') y = oy + p.door.y * z - 10;
      if (x < -80 || y < -20 || x > this.cssW + 80 || y > this.cssH + 20) continue;
      const size = p.kind === 'home' ? 10.5 : 11.5;
      ctx.font = `${special ? 700 : 600} ${size}px system-ui, -apple-system, "Segoe UI", sans-serif`;
      const half = ctx.measureText(p.name).width / 2 + 4;
      const box = [x - half, y - 8, x + half, y + 8];
      if (!special && placed.some((b) => box[0] < b[2] && box[2] > b[0] && box[1] < b[3] && box[3] > b[1])) continue;
      placed.push(box);
      this._text(ctx, p.name, x, y, size, special ? 700 : 600, p.kind === 'home' ? 'rgba(246,243,234,0.85)' : '#f6f3ea');
      if (p.field && z >= 14) this._text(ctx, 'its fields', ox + (p.field.x + p.field.w / 2) * z, oy + (p.field.y + p.field.h / 2) * z, 10, 500, 'rgba(246,243,234,0.7)');
    }
  }

  /** Names shown over people: whoever is selected, under the pointer, or the player's own person. */
  _personLabelList(ox, oy, z) {
    const ids = new Set();
    if (this.selected && this.selected.type === 'person') ids.add(this.selected.id);
    if (this.hover && this.hover.type === 'person') ids.add(this.hover.id);
    if (this.playerId != null) ids.add(this.playerId);
    const out = [];
    for (const id of ids) {
      const p = this.people.get(id);
      if (!p) continue;
      const name = this.hooks.nameOf ? this.hooks.nameOf(id) : '';
      if (!name) continue;
      const tall = z < 11 ? 8 : z * 0.78 * (p.flags & FLAG.CHILD ? 0.66 : 1) * (p.flags & (FLAG.PROTEST | FLAG.REBEL) ? 1.5 : 1);
      out.push({ text: id === this.playerId ? `${name} (you)` : name, x: ox + p.x * z, y: oy + p.y * z - tall - 12, you: id === this.playerId });
    }
    return out;
  }
  _personLabelBoxes(ctx, ox, oy, z) {
    ctx.font = '700 12px system-ui, -apple-system, "Segoe UI", sans-serif';
    return this._personLabelList(ox, oy, z).map((l) => { const half = ctx.measureText(l.text).width / 2 + 4; return [l.x - half, l.y - 9, l.x + half, l.y + 9]; });
  }
  _personLabels(ctx, ox, oy, z) {
    for (const l of this._personLabelList(ox, oy, z)) this._text(ctx, l.text, l.x, l.y, 12, 700, l.you ? '#f0d38a' : '#ffffff');
    this._bubble(ctx, ox, oy, z);
  }

  /** A passing thought, shown over the head of the person it belongs to. */
  _bubble(ctx, ox, oy, z) {
    const b = this.bubble;
    if (!b) return;
    const left = b.until - performance.now();
    const p = this.people.get(b.id);
    if (left <= 0 || !p || z < 14) { if (left <= 0) this.bubble = null; return; }
    // Wrap to two lines at most.
    ctx.font = 'italic 500 12px system-ui, -apple-system, "Segoe UI", sans-serif';
    const words = `“${b.text}”`.split(' ');
    const lines = [''];
    for (const w of words) {
      const t = lines[lines.length - 1] ? `${lines[lines.length - 1]} ${w}` : w;
      if (ctx.measureText(t).width > 230 && lines[lines.length - 1]) { if (lines.length === 2) { lines[1] = `${lines[1].replace(/[.,;]?$/, '')}…`; break; } lines.push(w); } else lines[lines.length - 1] = t;
    }
    const w = Math.max(...lines.map((l) => ctx.measureText(l).width)) + 18;
    const hgt = lines.length * 16 + 10;
    const tall = z * 0.78 * (p.flags & FLAG.CHILD ? 0.66 : 1) * (p.flags & (FLAG.PROTEST | FLAG.REBEL) ? 1.5 : 1);
    const x = ox + p.x * z, y = oy + p.y * z - tall - 26 - hgt;
    ctx.save();
    ctx.globalAlpha = Math.min(1, left / 600);
    ctx.fillStyle = 'rgba(20,19,17,0.92)';
    ctx.strokeStyle = 'rgba(240,239,236,0.35)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    const r = 8, x0 = x - w / 2;
    ctx.moveTo(x0 + r, y); ctx.arcTo(x0 + w, y, x0 + w, y + hgt, r); ctx.arcTo(x0 + w, y + hgt, x0, y + hgt, r);
    ctx.lineTo(x + 6, y + hgt); ctx.lineTo(x, y + hgt + 6); ctx.lineTo(x - 6, y + hgt);
    ctx.arcTo(x0, y + hgt, x0, y, r); ctx.arcTo(x0, y, x0 + w, y, r);
    ctx.closePath(); ctx.fill(); ctx.stroke();
    ctx.fillStyle = '#f0efec';
    ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
    lines.forEach((l, i) => ctx.fillText(l, x, y + 13 + i * 16));
    ctx.restore();
  }

  // -------------------------------------------------------------- input

  /** What lies under a point of the canvas: a person first, then a place. */
  pick(sx, sy) {
    if (!this.town) return null;
    const z = this.cam.z;
    const reach = Math.max(11, z * 0.55);
    let best = null, bestD = reach;
    for (const p of this.order) {
      const s = this.toScreen(p.x, p.y);
      const d = Math.hypot(s.x - sx, s.y - Math.max(4, z * 0.35) - sy);
      if (d < bestD) { bestD = d; best = p; }
    }
    if (best) return { type: 'person', id: best.id };
    const w = this.toWorld(sx, sy);
    const place = this.town.placeAt(Math.floor(w.x), Math.floor(w.y));
    if (place) return { type: 'place', id: place.id };
    return null;
  }

  _bindInput() {
    const c = this.canvas;
    let drag = null;
    const pos = (e) => { const r = c.getBoundingClientRect(); return { x: e.clientX - r.left, y: e.clientY - r.top }; };
    c.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      const p = pos(e);
      drag = { x: p.x, y: p.y, cx: this.cam.x, cy: this.cam.y, moved: false };
      c.setPointerCapture(e.pointerId);
    });
    c.addEventListener('pointermove', (e) => {
      const p = pos(e);
      if (drag) {
        const dx = p.x - drag.x, dy = p.y - drag.y;
        if (!drag.moved && Math.hypot(dx, dy) > 4) {
          drag.moved = true;
          c.classList.add('dragging');
          if (this.followId != null && this.hooks.onUserPan) this.hooks.onUserPan();
          drag.cx = this.cam.x; drag.cy = this.cam.y; drag.x = p.x; drag.y = p.y;
          return;
        }
        if (drag.moved) {
          this.cam.x = drag.cx - (p.x - drag.x) / this.cam.z;
          this.cam.y = drag.cy - (p.y - drag.y) / this.cam.z;
          this._clampCam();
        }
        return;
      }
      const hit = this.pick(p.x, p.y);
      const same = (hit && this.hover && hit.type === this.hover.type && hit.id === this.hover.id) || (!hit && !this.hover);
      if (!same) {
        this.hover = hit;
        c.style.cursor = hit ? 'pointer' : '';
      }
      if (this.hooks.onHover) this.hooks.onHover(hit, p.x, p.y);
    });
    const end = (e) => {
      if (!drag) return;
      const was = drag;
      drag = null;
      c.classList.remove('dragging');
      if (!was.moved && e.type === 'pointerup') {
        const p = pos(e);
        const hit = this.pick(p.x, p.y);
        if (this.hooks.onPick) this.hooks.onPick(hit);
      }
    };
    c.addEventListener('pointerup', end);
    c.addEventListener('pointercancel', end);
    c.addEventListener('pointerleave', () => {
      if (drag) return;
      this.hover = null;
      if (this.hooks.onHover) this.hooks.onHover(null, 0, 0);
    });
    c.addEventListener('wheel', (e) => {
      e.preventDefault();
      const p = pos(e);
      const step = e.ctrlKey ? 0.02 : 0.0016;
      this.zoomBy(Math.exp(-e.deltaY * step * (e.deltaMode === 1 ? 16 : 1)), p.x, p.y);
    }, { passive: false });
    c.addEventListener('dblclick', (e) => { const p = pos(e); this.zoomBy(1.6, p.x, p.y); });
  }

  follow(id, snap = false) {
    this.followId = id;
    this._snapFollow = snap;
    if (id != null && this.cam.z < 18) this.cam.z = 26;
  }
}
