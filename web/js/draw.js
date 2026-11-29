// Procedural drawing: the ground, the buildings as floor plans, and the little
// figures that are the townspeople. No image assets anywhere.
import { hash32, hash01 } from './util.js';
import { T } from './townmap.js';

export const FLAG = { PROTEST: 1, REBEL: 2, JAILED: 4, CHILD: 8, ELDER: 16, ENFORCER: 32, FEMALE: 64 };

const GROUND = {
  [T.GRASS]: [98, 118, 80],
  [T.ROAD]: [176, 163, 132],
  [T.WATER]: [78, 126, 164],
  [T.TREE]: [80, 100, 68],
  [T.FIELD]: [152, 132, 82],
  [T.BUILDING]: [98, 118, 80],
  [T.PLAZA]: [192, 182, 158],
  [T.PARK]: [118, 146, 90],
};

const FLOOR = {
  home: '#d9cbab', farm: '#cfb68c', lumberyard: '#c9b18b', workshop: '#cbc3b3', brewery: '#cdb99c', tavern: '#d6bd93',
  clinic: '#dde2de', school: '#ded5ba', academy: '#d3cec2', townhall: '#dad3c3', watchhouse: '#c3c9d2', chapel: '#e1dacd', market: '#cfc2a2',
};
const WALL = '#372f27';
const INK = 'rgba(55,47,39,0.55)';
const WARD_HUES = [28, 205, 340, 95, 265, 165, 50, 300];

const rgb = (c, k = 1) => `rgb(${Math.round(c[0] * k)},${Math.round(c[1] * k)},${Math.round(c[2] * k)})`;

/** Paint the unchanging part of the town onto a canvas at `S` pixels per tile. */
export function drawGround(ctx, town, S) {
  const { w, h, tiles } = town;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const t = tiles[y * w + x];
      const base = GROUND[t] || GROUND[T.GRASS];
      const n = 0.955 + hash01(x, y, 3) * 0.09;
      ctx.fillStyle = rgb(base, t === T.ROAD || t === T.PLAZA ? 0.98 + hash01(x, y, 5) * 0.04 : n);
      ctx.fillRect(x * S, y * S, S + 0.5, S + 0.5);
    }
  }
  // Ward tints, kept faint: a wash over the ground and a dashed line where two wards meet.
  town.wards.forEach((ward, i) => {
    ctx.fillStyle = `hsla(${WARD_HUES[i % WARD_HUES.length]}, 55%, 55%, 0.075)`;
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (town.wardOf[y * w + x] === ward.id) ctx.fillRect(x * S, y * S, S, S);
  });
  // Tile details.
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const t = tiles[y * w + x];
      const px = x * S, py = y * S;
      if (t === T.GRASS || t === T.BUILDING) {
        if (hash01(x, y, 11) < 0.35) tuft(ctx, px + hash01(x, y, 12) * S * 0.7, py + hash01(x, y, 13) * S * 0.7, S);
      } else if (t === T.FIELD) {
        ctx.strokeStyle = 'rgba(96,78,40,0.55)';
        ctx.lineWidth = Math.max(1, S * 0.05);
        for (let k = 0; k < 3; k++) {
          const yy = py + (k + 0.5) * (S / 3);
          ctx.beginPath(); ctx.moveTo(px, yy); ctx.lineTo(px + S, yy); ctx.stroke();
        }
        ctx.fillStyle = 'rgba(122,156,74,0.9)';
        for (let k = 0; k < 3; k++) for (let j = 0; j < 3; j++) {
          if (hash01(x * 3 + j, y * 3 + k, 21) < 0.2) continue;
          ctx.fillRect(px + (j + 0.3) * (S / 3), py + (k + 0.28) * (S / 3), S * 0.11, S * 0.11);
        }
      } else if (t === T.PLAZA) {
        ctx.strokeStyle = 'rgba(120,110,90,0.28)';
        ctx.lineWidth = 1;
        ctx.strokeRect(px + 0.5, py + 0.5, S / 2, S / 2);
        ctx.strokeRect(px + S / 2 + 0.5, py + S / 2 + 0.5, S / 2, S / 2);
      } else if (t === T.PARK) {
        if (hash01(x, y, 31) < 0.3) {
          ctx.fillStyle = ['#e8d9a0', '#e3b7c0', '#f0efe6'][hash32(x, y, 32) % 3];
          ctx.beginPath(); ctx.arc(px + hash01(x, y, 33) * S, py + hash01(x, y, 34) * S, S * 0.05, 0, 7); ctx.fill();
        }
      } else if (t === T.WATER) {
        ctx.strokeStyle = 'rgba(190,220,240,0.35)';
        ctx.lineWidth = Math.max(1, S * 0.04);
        const yy = py + (0.3 + hash01(x, y, 41) * 0.4) * S;
        ctx.beginPath(); ctx.moveTo(px + S * 0.2, yy); ctx.quadraticCurveTo(px + S * 0.5, yy - S * 0.12, px + S * 0.8, yy); ctx.stroke();
      }
    }
  }
  // Edges: a darker line where road or water meets other ground.
  const edge = (kind, colour, width) => {
    ctx.strokeStyle = colour;
    ctx.lineWidth = width;
    ctx.beginPath();
    for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
      if (tiles[y * w + x] !== kind) continue;
      const other = (xx, yy) => { const v = town.tile(xx, yy); return v !== kind && !(kind === T.ROAD && v === T.PLAZA); };
      if (other(x, y - 1)) { ctx.moveTo(x * S, y * S); ctx.lineTo((x + 1) * S, y * S); }
      if (other(x, y + 1) && y + 1 < h) { ctx.moveTo(x * S, (y + 1) * S); ctx.lineTo((x + 1) * S, (y + 1) * S); }
      if (other(x - 1, y)) { ctx.moveTo(x * S, y * S); ctx.lineTo(x * S, (y + 1) * S); }
      if (other(x + 1, y) && x + 1 < w) { ctx.moveTo((x + 1) * S, y * S); ctx.lineTo((x + 1) * S, (y + 1) * S); }
    }
    ctx.stroke();
  };
  edge(T.ROAD, 'rgba(110,98,72,0.5)', Math.max(1, S * 0.06));
  edge(T.WATER, 'rgba(40,70,100,0.6)', Math.max(1, S * 0.09));
  edge(T.PLAZA, 'rgba(110,98,72,0.4)', Math.max(1, S * 0.05));
  // Ward boundaries.
  ctx.save();
  ctx.strokeStyle = 'rgba(245,240,225,0.26)';
  ctx.lineWidth = Math.max(1, S * 0.06);
  ctx.setLineDash([S * 0.3, S * 0.3]);
  ctx.beginPath();
  const built = (x, y) => tiles[y * w + x] === T.BUILDING;
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const a = town.wardOf[y * w + x];
    if (x + 1 < w && town.wardOf[y * w + x + 1] !== a && !built(x, y) && !built(x + 1, y)) { ctx.moveTo((x + 1) * S, y * S); ctx.lineTo((x + 1) * S, (y + 1) * S); }
    if (y + 1 < h && town.wardOf[(y + 1) * w + x] !== a && !built(x, y) && !built(x, y + 1)) { ctx.moveTo(x * S, (y + 1) * S); ctx.lineTo((x + 1) * S, (y + 1) * S); }
  }
  ctx.stroke();
  ctx.restore();
  // Trees last among the ground, so canopies overlap their neighbours.
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) if (tiles[y * w + x] === T.TREE) tree(ctx, x, y, S);
  // Park trees and benches as decoration on park tiles.
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    if (tiles[y * w + x] === T.PARK && hash01(x, y, 51) < 0.07) tree(ctx, x, y, S * 0.8, x * S + S * 0.1, y * S + S * 0.1);
  }
  for (const p of town.placeList) {
    if (p.kind === 'market') marketStalls(ctx, p, S);
    else if (p.kind === 'plaza') plazaWell(ctx, p, S);
    else if (p.kind === 'gate') gatePosts(ctx, p, S, town);
    else if (!p.open) building(ctx, p, S);
  }
}

function tuft(ctx, x, y, S) {
  ctx.strokeStyle = 'rgba(64,84,50,0.55)';
  ctx.lineWidth = Math.max(1, S * 0.035);
  ctx.beginPath();
  ctx.moveTo(x, y + S * 0.12); ctx.lineTo(x + S * 0.03, y);
  ctx.moveTo(x + S * 0.08, y + S * 0.12); ctx.lineTo(x + S * 0.1, y + S * 0.02);
  ctx.stroke();
}

function tree(ctx, x, y, S, ox, oy) {
  const px = ox != null ? ox : x * S, py = oy != null ? oy : y * S;
  const cx = px + S * (0.4 + hash01(x, y, 61) * 0.2), cy = py + S * (0.4 + hash01(x, y, 62) * 0.2);
  const r = S * (0.4 + hash01(x, y, 63) * 0.16);
  ctx.fillStyle = 'rgba(24,34,20,0.32)';
  ctx.beginPath(); ctx.ellipse(cx + r * 0.25, cy + r * 0.35, r, r * 0.8, 0, 0, 7); ctx.fill();
  ctx.fillStyle = hash01(x, y, 64) < 0.5 ? '#3d5a33' : '#45633a';
  ctx.beginPath(); ctx.arc(cx, cy, r, 0, 7); ctx.fill();
  ctx.fillStyle = 'rgba(120,160,96,0.42)';
  ctx.beginPath(); ctx.arc(cx - r * 0.28, cy - r * 0.3, r * 0.5, 0, 7); ctx.fill();
}

function marketStalls(ctx, p, S) {
  const x0 = p.x * S, y0 = p.y * S, W = p.w * S, H = p.h * S;
  ctx.fillStyle = FLOOR.market;
  ctx.fillRect(x0, y0, W, H);
  ctx.strokeStyle = 'rgba(110,98,72,0.55)';
  ctx.lineWidth = Math.max(1, S * 0.06);
  ctx.strokeRect(x0 + ctx.lineWidth / 2, y0 + ctx.lineWidth / 2, W - ctx.lineWidth, H - ctx.lineWidth);
  // Rows of awnings.
  const cols = Math.max(1, Math.floor(p.w / 2.5)), rows = Math.max(1, Math.floor(p.h / 2.6));
  const awn = ['#b5654a', '#4f7ea0', '#b9963f', '#6f8f58'];
  for (let j = 0; j < rows; j++) for (let i = 0; i < cols; i++) {
    const sw = S * 1.5, sh = S * 0.9;
    const sx = x0 + ((i + 0.5) * W) / cols - sw / 2, sy = y0 + ((j + 0.5) * H) / rows - sh / 2;
    ctx.fillStyle = 'rgba(40,32,24,0.25)';
    ctx.fillRect(sx + S * 0.08, sy + S * 0.1, sw, sh);
    const colour = awn[hash32(p.id, i, j) % awn.length];
    for (let k = 0; k < 6; k++) {
      ctx.fillStyle = k % 2 ? '#efe7d3' : colour;
      ctx.fillRect(sx + (k * sw) / 6, sy, sw / 6 + 0.5, sh);
    }
    ctx.strokeStyle = INK; ctx.lineWidth = Math.max(1, S * 0.04);
    ctx.strokeRect(sx, sy, sw, sh);
  }
}

function plazaWell(ctx, p, S) {
  const cx = (p.x + p.w / 2) * S, cy = (p.y + p.h / 2) * S;
  ctx.fillStyle = 'rgba(120,110,90,0.25)';
  ctx.beginPath(); ctx.arc(cx, cy, S * 1.5, 0, 7); ctx.fill();
  ctx.fillStyle = '#8f8672';
  ctx.beginPath(); ctx.arc(cx, cy, S * 0.62, 0, 7); ctx.fill();
  ctx.fillStyle = '#4e7ea4';
  ctx.beginPath(); ctx.arc(cx, cy, S * 0.42, 0, 7); ctx.fill();
}

function gatePosts(ctx, p, S, town) {
  const x = p.door.x * S, y = p.door.y * S;
  ctx.fillStyle = WALL;
  // A gate on the top or bottom edge has its posts either side of the road; otherwise above and below it.
  if (p.door.y <= 0 || p.door.y >= town.h - 1) { ctx.fillRect(x - S * 0.3, y + S * 0.3, S * 0.3, S * 0.4); ctx.fillRect(x + S, y + S * 0.3, S * 0.3, S * 0.4); }
  else { ctx.fillRect(x + S * 0.3, y - S * 0.3, S * 0.4, S * 0.3); ctx.fillRect(x + S * 0.3, y + S, S * 0.4, S * 0.3); }
}

/** A building as a floor plan: floor, walls with a gap at the door, a few furnishings. */
function building(ctx, p, S) {
  const m = S * 0.16;
  const x0 = p.x * S + m, y0 = p.y * S + m, W = p.w * S - 2 * m, H = p.h * S - 2 * m;
  ctx.fillStyle = 'rgba(30,26,20,0.3)';
  ctx.fillRect(x0 + S * 0.12, y0 + S * 0.14, W, H);
  ctx.fillStyle = FLOOR[p.kind] || '#d2c8b4';
  ctx.fillRect(x0, y0, W, H);
  if (p.kind === 'home' || p.kind === 'tavern' || p.kind === 'farm') {
    // Floorboards.
    ctx.strokeStyle = 'rgba(120,96,60,0.22)';
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let yy = y0 + S * 0.4; yy < y0 + H; yy += S * 0.4) { ctx.moveTo(x0, yy); ctx.lineTo(x0 + W, yy); }
    ctx.stroke();
  }
  ctx.save();
  ctx.beginPath(); ctx.rect(x0, y0, W, H); ctx.clip();
  furnish(ctx, p, S, x0, y0, W, H);
  ctx.restore();
  // Walls, with a gap where the door is.
  const lw = S * 0.17;
  ctx.strokeStyle = WALL;
  ctx.lineWidth = lw;
  ctx.lineJoin = 'miter';
  ctx.strokeRect(x0, y0, W, H);
  const th = p.threshold;
  const gap = S * 0.72;
  ctx.fillStyle = FLOOR[p.kind] || '#d2c8b4';
  const tx = th.x * S, ty = th.y * S;
  if (th.side === 'bottom') ctx.fillRect(tx - gap / 2, y0 + H - lw, gap, lw * 2);
  else if (th.side === 'top') ctx.fillRect(tx - gap / 2, y0 - lw, gap, lw * 2);
  else if (th.side === 'left') ctx.fillRect(x0 - lw, ty - gap / 2, lw * 2, gap);
  else if (th.side === 'right') ctx.fillRect(x0 + W - lw, ty - gap / 2, lw * 2, gap);
  // The step outside the door.
  ctx.fillStyle = 'rgba(176,163,132,0.9)';
  if (th.side === 'bottom') ctx.fillRect(tx - gap / 2, y0 + H + lw / 2, gap, m);
  else if (th.side === 'top') ctx.fillRect(tx - gap / 2, y0 - lw / 2 - m, gap, m);
  else if (th.side === 'left') ctx.fillRect(x0 - lw / 2 - m, ty - gap / 2, m, gap);
  else if (th.side === 'right') ctx.fillRect(x0 + W + lw / 2, ty - gap / 2, m, gap);
}

function furnish(ctx, p, S, x0, y0, W, H) {
  const u = S;
  const box = (x, y, w, h, fill, stroke = INK) => {
    ctx.fillStyle = fill; ctx.fillRect(x, y, w, h);
    ctx.strokeStyle = stroke; ctx.lineWidth = Math.max(1, S * 0.035); ctx.strokeRect(x, y, w, h);
  };
  const disc = (x, y, r, fill) => {
    ctx.fillStyle = fill; ctx.beginPath(); ctx.arc(x, y, r, 0, 7); ctx.fill();
    ctx.strokeStyle = INK; ctx.lineWidth = Math.max(1, S * 0.035); ctx.stroke();
  };
  const wallLine = (x1, y1, x2, y2) => {
    ctx.strokeStyle = WALL; ctx.lineWidth = S * 0.09;
    ctx.beginPath(); ctx.moveTo(x1, y1); ctx.lineTo(x2, y2); ctx.stroke();
  };
  const far = p.threshold.side === 'bottom' ? 'top' : p.threshold.side === 'top' ? 'bottom' : p.threshold.side === 'left' ? 'right' : 'left';
  switch (p.kind) {
    case 'home': {
      // A bedroom at the end away from the door, a table and a hearth.
      const split = x0 + W * 0.6;
      wallLine(split, y0, split, y0 + H * 0.55);
      box(split + u * 0.2, y0 + u * 0.22, u * 0.95, u * 0.6, '#b9c4cf');
      box(split + u * 0.2, y0 + u * 0.22, u * 0.3, u * 0.6, '#eef0ee');
      if (H > u * 2.2) box(split + u * 0.2, y0 + H - u * 0.85, u * 0.95, u * 0.55, '#c9b9c4');
      disc(x0 + W * 0.3, y0 + H * 0.5, u * 0.36, '#a8845a');
      box(x0 + u * 0.12, y0 + u * 0.12, u * 0.5, u * 0.3, '#6b5a4c');
      break;
    }
    case 'tavern': {
      box(x0 + u * 0.2, y0 + u * 0.2, W * 0.5, u * 0.42, '#8c6a43');
      for (let i = 0; i < 3; i++) disc(x0 + W * (0.2 + i * 0.3), y0 + H * 0.66, u * 0.34, '#a8845a');
      for (let i = 0; i < 3; i++) disc(x0 + W * 0.68 + i * u * 0.36, y0 + u * 0.42, u * 0.15, '#7a5a3a');
      break;
    }
    case 'chapel': {
      const vertical = H >= W;
      if (vertical) {
        const top = far === 'top' || far === 'left' || far === 'right';
        box(x0 + W * 0.3, top ? y0 + u * 0.25 : y0 + H - u * 0.65, W * 0.4, u * 0.4, '#b9a57a');
        for (let i = 0; i < 4; i++) {
          const yy = top ? y0 + u * 1.2 + i * u * 0.75 : y0 + H - u * 1.5 - i * u * 0.75;
          box(x0 + u * 0.25, yy, W * 0.36, u * 0.22, '#9a7b52');
          box(x0 + W - u * 0.25 - W * 0.36, yy, W * 0.36, u * 0.22, '#9a7b52');
        }
      } else {
        box(x0 + u * 0.25, y0 + H * 0.3, u * 0.4, H * 0.4, '#b9a57a');
        for (let i = 0; i < 4; i++) box(x0 + u * 1.2 + i * u * 0.75, y0 + u * 0.25, u * 0.22, H - u * 0.5, '#9a7b52');
      }
      break;
    }
    case 'school': {
      box(x0 + u * 0.2, y0 + H * 0.3, u * 0.3, H * 0.4, '#5c5a52');
      for (let j = 0; j < 3; j++) for (let i = 0; i < 4; i++) {
        box(x0 + u * 1.1 + (i * (W - u * 1.8)) / 3.4, y0 + u * 0.35 + (j * (H - u * 1.1)) / 2, u * 0.5, u * 0.3, '#a8845a');
      }
      break;
    }
    case 'clinic': {
      for (let i = 0; i < 3; i++) {
        box(x0 + u * 0.25 + i * u * 1.15, y0 + u * 0.22, u * 0.6, u * 1.1, '#f1f3f1');
        box(x0 + u * 0.25 + i * u * 1.15, y0 + u * 0.22, u * 0.6, u * 0.3, '#b7c9d6');
      }
      box(x0 + W - u * 1.2, y0 + H - u * 0.8, u * 0.9, u * 0.45, '#a8845a');
      break;
    }
    case 'workshop': {
      box(x0 + u * 0.2, y0 + u * 0.2, W - u * 0.4, u * 0.42, '#9a7b52');
      box(x0 + u * 0.3, y0 + H - u * 0.95, u * 1.2, u * 0.6, '#8a8d92');
      disc(x0 + W - u * 0.9, y0 + H - u * 0.75, u * 0.38, '#77706a');
      break;
    }
    case 'brewery': {
      for (let i = 0; i < 3; i++) disc(x0 + u * 0.75 + i * u * 1.25, y0 + u * 0.8, u * 0.5, '#b08a55');
      for (let i = 0; i < 4; i++) disc(x0 + u * 0.55 + i * u * 0.7, y0 + H - u * 0.55, u * 0.26, '#8c6a43');
      break;
    }
    case 'farm': {
      for (let i = 0; i < 3; i++) box(x0 + u * 0.25 + i * u * 0.8, y0 + u * 0.22, u * 0.65, u * 0.5, '#d9bf62');
      box(x0 + W - u * 1.3, y0 + H - u * 0.95, u * 1.0, u * 0.6, '#9a7b52');
      wallLine(x0 + W * 0.55, y0 + H, x0 + W * 0.55, y0 + H * 0.6);
      break;
    }
    case 'lumberyard': {
      for (let j = 0; j < 2; j++) for (let i = 0; i < 4; i++) {
        ctx.fillStyle = '#9a7449';
        ctx.fillRect(x0 + u * 0.3, y0 + u * 0.3 + j * u * 1.3 + i * u * 0.2, W * 0.55, u * 0.14);
      }
      disc(x0 + W - u * 0.9, y0 + H * 0.5, u * 0.36, '#8a8d92');
      break;
    }
    case 'townhall': {
      box(x0 + W * 0.25, y0 + H * 0.36, W * 0.5, H * 0.28, '#9a7b52');
      for (let i = 0; i < 5; i++) {
        disc(x0 + W * 0.3 + (i * W * 0.4) / 4, y0 + H * 0.26, u * 0.13, '#6b5a4c');
        disc(x0 + W * 0.3 + (i * W * 0.4) / 4, y0 + H * 0.74, u * 0.13, '#6b5a4c');
      }
      wallLine(x0 + W * 0.84, y0, x0 + W * 0.84, y0 + H * 0.6);
      break;
    }
    case 'watchhouse': {
      // Cells behind bars at the far end.
      const cx = x0 + W * 0.62;
      wallLine(cx, y0, cx, y0 + H);
      wallLine(cx, y0 + H / 2, x0 + W, y0 + H / 2);
      ctx.strokeStyle = 'rgba(40,44,52,0.8)'; ctx.lineWidth = Math.max(1, S * 0.04);
      ctx.beginPath();
      for (let yy = y0 + u * 0.15; yy < y0 + H; yy += u * 0.2) { ctx.moveTo(cx - u * 0.08, yy); ctx.lineTo(cx + u * 0.08, yy); }
      ctx.stroke();
      box(x0 + u * 0.3, y0 + u * 0.3, u * 0.9, u * 0.45, '#9a7b52');
      break;
    }
    case 'academy': {
      for (let i = 0; i < 4; i++) box(x0 + u * 0.25 + i * u * 0.55, y0 + u * 0.2, u * 0.3, H * 0.45, '#7a5a3a');
      box(x0 + W * 0.55, y0 + H * 0.5, W * 0.32, u * 0.5, '#9a7b52');
      break;
    }
    default:
      break;
  }
}

// ---------------------------------------------------------------- figures

const CLOTHES = ['#b9694a', '#7b5aa6', '#2f8f83', '#c4983a', '#a44a78', '#6b8a3a', '#8a5a3c', '#5c93b8', '#c77f92', '#70757f'];
const SKIN = ['#e8c4a0', '#d6a77e', '#b98560', '#8f6244', '#f0d2b4'];
const HAIR = ['#3a2a1e', '#5a3d25', '#1f1a17', '#8a5a2b', '#b08a4a'];
const OUTLINE = 'rgba(24,20,16,0.85)';

/**
 * Draw one townsperson with their feet at (x, y).
 * `S` is the size of a tile in pixels; `who` = { id, flags, asleep, moving, phase, dim }.
 */
export function drawFigure(ctx, x, y, S, who) {
  const f = who.flags || 0;
  const child = f & FLAG.CHILD, elder = f & FLAG.ELDER, enforcer = f & FLAG.ENFORCER, female = f & FLAG.FEMALE;
  const jailed = f & FLAG.JAILED, protest = f & FLAG.PROTEST, rebel = f & FLAG.REBEL;
  const k = child ? 0.66 : 1;
  const H = S * 0.78 * k;
  if (S < 11) return dot(ctx, x, y, S, who);
  const headR = H * 0.2;
  const bodyW = H * (enforcer ? 0.46 : 0.4), bodyH = H * 0.52;
  const cloth = jailed ? '#8a8c8f' : enforcer ? '#22355e' : CLOTHES[hash32(who.id, 7) % CLOTHES.length];
  const skin = SKIN[hash32(who.id, 8) % SKIN.length];
  const hair = elder ? '#d9d9d6' : HAIR[hash32(who.id, 9) % HAIR.length];
  const bob = who.moving ? Math.abs(Math.sin(who.phase * 9 + who.id)) * H * 0.07 : 0;
  ctx.save();
  if (who.asleep) {
    // Lying down.
    ctx.globalAlpha = 0.8;
    ctx.translate(x, y - H * 0.12);
    ctx.fillStyle = cloth; ctx.strokeStyle = OUTLINE; ctx.lineWidth = Math.max(1, H * 0.05);
    rounded(ctx, -bodyH * 0.6, -bodyW * 0.42, bodyH * 1.05, bodyW * 0.84, bodyW * 0.3);
    ctx.fill(); ctx.stroke();
    ctx.fillStyle = skin;
    ctx.beginPath(); ctx.arc(bodyH * 0.6, 0, headR, 0, 7); ctx.fill(); ctx.stroke();
    if (S >= 18) {
      ctx.globalAlpha = 0.9;
      ctx.fillStyle = '#e9eef7';
      ctx.font = `600 ${Math.max(7, H * 0.42)}px system-ui, sans-serif`;
      ctx.fillText('z', bodyH * 0.75, -bodyW * 0.55 - Math.sin(who.phase * 2 + who.id) * H * 0.05);
    }
    ctx.restore();
    return;
  }
  // Shadow.
  ctx.fillStyle = 'rgba(15,12,8,0.3)';
  ctx.beginPath(); ctx.ellipse(x, y, bodyW * 0.62, bodyW * 0.24, 0, 0, 7); ctx.fill();
  const top = y - H - bob;
  const by = top + headR * 1.7;
  ctx.strokeStyle = rebel ? '#d03b3b' : OUTLINE;
  ctx.lineWidth = Math.max(1, H * (rebel ? 0.09 : 0.055));
  ctx.lineJoin = 'round';
  // What they carry goes behind the body.
  if (protest || rebel) {
    const sx = x + bodyW * 0.62;
    ctx.strokeStyle = '#4a3a2a'; ctx.lineWidth = Math.max(1, H * 0.06);
    ctx.beginPath(); ctx.moveTo(sx, by + bodyH * 0.6); ctx.lineTo(sx, top - H * 0.42); ctx.stroke();
    if (rebel) {
      ctx.fillStyle = '#d03b3b';
      ctx.beginPath(); ctx.moveTo(sx, top - H * 0.42); ctx.lineTo(sx + H * 0.5, top - H * 0.28); ctx.lineTo(sx, top - H * 0.1); ctx.closePath(); ctx.fill();
    } else {
      ctx.fillStyle = '#f4f1e8'; ctx.strokeStyle = OUTLINE; ctx.lineWidth = Math.max(1, H * 0.045);
      ctx.fillRect(sx - H * 0.3, top - H * 0.5, H * 0.6, H * 0.36); ctx.strokeRect(sx - H * 0.3, top - H * 0.5, H * 0.6, H * 0.36);
      ctx.strokeStyle = '#d03b3b'; ctx.lineWidth = Math.max(1, H * 0.06);
      ctx.beginPath(); ctx.moveTo(sx - H * 0.18, top - H * 0.38); ctx.lineTo(sx + H * 0.18, top - H * 0.38);
      ctx.moveTo(sx - H * 0.18, top - H * 0.26); ctx.lineTo(sx + H * 0.08, top - H * 0.26); ctx.stroke();
    }
    ctx.strokeStyle = rebel ? '#d03b3b' : OUTLINE;
    ctx.lineWidth = Math.max(1, H * (rebel ? 0.09 : 0.055));
  }
  if (elder) {
    ctx.save();
    ctx.strokeStyle = '#4a3a2a'; ctx.lineWidth = Math.max(1, H * 0.06);
    ctx.beginPath(); ctx.moveTo(x - bodyW * 0.75, by + bodyH * 0.25); ctx.lineTo(x - bodyW * 0.75, y); ctx.stroke();
    ctx.restore();
  }
  // Body: a tunic, or a skirt that widens toward the hem.
  ctx.fillStyle = cloth;
  ctx.beginPath();
  if (female && !enforcer) {
    ctx.moveTo(x - bodyW * 0.36, by); ctx.lineTo(x + bodyW * 0.36, by);
    ctx.lineTo(x + bodyW * 0.62, by + bodyH); ctx.lineTo(x - bodyW * 0.62, by + bodyH); ctx.closePath();
  } else {
    rounded(ctx, x - bodyW / 2, by, bodyW, bodyH, bodyW * 0.22);
  }
  ctx.fill(); ctx.stroke();
  if (enforcer) {
    ctx.fillStyle = '#e3c26a';
    ctx.beginPath(); ctx.arc(x - bodyW * 0.16, by + bodyH * 0.3, Math.max(1, H * 0.055), 0, 7); ctx.fill();
    ctx.fillStyle = '#c9cfdb';
    ctx.fillRect(x - bodyW / 2, by + bodyH * 0.62, bodyW, Math.max(1, H * 0.06));
  }
  if (jailed) {
    ctx.strokeStyle = 'rgba(30,30,34,0.8)'; ctx.lineWidth = Math.max(1, H * 0.045);
    ctx.beginPath();
    for (let i = -1; i <= 1; i++) { ctx.moveTo(x + i * bodyW * 0.28, by); ctx.lineTo(x + i * bodyW * 0.28, by + bodyH); }
    ctx.stroke();
    ctx.strokeStyle = OUTLINE; ctx.lineWidth = Math.max(1, H * 0.055);
  }
  // Head and hair.
  ctx.fillStyle = skin;
  ctx.beginPath(); ctx.arc(x, top + headR, headR, 0, 7); ctx.fill(); ctx.stroke();
  if (enforcer) {
    ctx.fillStyle = '#e9edf5';
    ctx.beginPath(); ctx.arc(x, top + headR * 0.85, headR * 1.08, Math.PI, 0); ctx.closePath(); ctx.fill(); ctx.stroke();
    ctx.fillRect(x - headR * 1.4, top + headR * 0.7, headR * 2.8, Math.max(1, headR * 0.3));
  } else {
    ctx.fillStyle = hair;
    ctx.beginPath(); ctx.arc(x, top + headR * 0.9, headR * 1.02, Math.PI * 1.05, Math.PI * 1.95); ctx.closePath(); ctx.fill();
    if (female) { ctx.beginPath(); ctx.arc(x, top + headR * 1.1, headR * 1.05, Math.PI * 0.8, Math.PI * 1.25); ctx.arc(x, top + headR * 1.1, headR * 1.05, Math.PI * 1.75, Math.PI * 2.2); ctx.fill(); }
  }
  ctx.restore();
}

/** At a distance people are dots, with a ring or tint for what matters. */
function dot(ctx, x, y, S, who) {
  const f = who.flags || 0;
  const r = Math.max(2.4, S * 0.3) * (f & FLAG.CHILD ? 0.75 : 1);
  ctx.save();
  if (who.asleep) ctx.globalAlpha = 0.55;
  ctx.fillStyle = f & FLAG.JAILED ? '#8a8c8f' : f & FLAG.ENFORCER ? '#22355e' : f & FLAG.ELDER ? '#d9d9d6' : CLOTHES[hash32(who.id, 7) % CLOTHES.length];
  ctx.strokeStyle = f & FLAG.REBEL ? '#d03b3b' : f & FLAG.PROTEST ? '#f4f1e8' : f & FLAG.ENFORCER ? '#e9edf5' : OUTLINE;
  ctx.lineWidth = f & (FLAG.REBEL | FLAG.PROTEST | FLAG.ENFORCER) ? 1.5 : 1;
  ctx.beginPath(); ctx.arc(x, y - r, r, 0, 7); ctx.fill(); ctx.stroke();
  ctx.restore();
}

function rounded(ctx, x, y, w, h, r) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

/** How much daylight there is at an hour of the day, 0 (night) to 1 (full day). */
export function daylight(hour) {
  if (hour >= 7 && hour <= 18) return 1;
  if (hour > 5 && hour < 7) return (hour - 5) / 2;
  if (hour > 18 && hour < 21) return 1 - (hour - 18) / 3;
  return 0;
}

/** The colour the scene is multiplied by at an hour: white by day, warm at dusk and dawn, deep blue at night. */
export function skyTint(hour) {
  const d = daylight(hour);
  const night = [86, 100, 152], day = [255, 255, 255], warm = [255, 196, 150];
  const glow = Math.sin(Math.PI * d) ** 2 * 0.55; // strongest half way between night and day
  const mix = (i) => {
    const base = night[i] + (day[i] - night[i]) * d;
    return Math.round(base + (warm[i] - base) * glow * (1 - d * 0.4));
  };
  return { d, css: `rgb(${mix(0)},${mix(1)},${mix(2)})` };
}
