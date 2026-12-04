/*! megalaessig Spiele · Neon & Papier – Auszug „Treffpunkt“ für den Soundshouter
 *
 *  Herkunft: ml-games.js aus dem Claude-Artefakt „megalaessig Spielhalle“
 *  https://claude.ai/artifact/FJJ6m51CNzJwphuj1szqR1
 *  (Version 1795120998-33f1, 185981 Bytes,
 *   sha256 9eaefe1f7dff317b800118743eb6ab42e45f67443d4d91bdcd019f71083cd167)
 *
 *  Reduziert auf: Tokens, Helfer, Eingabe, Jump'n'Run-Level/Physik, game="treff",
 *  game="keller" (Kellerkind, unverändert bis auf api.runEnd) und das Element <ml-game>. Weggelassen: alle anderen Spiele, die Mashup-Welt
 *  und das Nachladen der Google Fonts (die Web-App bringt die Schriften selbst mit).
 *
 *  Änderungen für den Soundshouter:
 *   - ES-Modul statt IIFE; exportiert ein paar reine Funktionen für die Tests
 *   - game="treff" ist der Standard
 *   - Lautsprecher-Blöcke ('s'): selten, aus dem Seed (für alle an derselben Stelle).
 *     Anstoßen ruft el.soundHook() auf (spielt einen Sound auf dem Server); wer welchen
 *     Sound ausgelöst hat, geht mit der Positionsnachricht an die anderen (d.snd)
 *     und kommt als Event „ml-treff-sound“ heraus. Der Autopilot löst keine Sounds aus.
 *   - el.triggerSound(): dasselbe ohne Block (für Tests und die Konsole)
 *   - Ende eines Laufs (Treffpunkt: runtergefallen, Kellerkind: Game Over) kommt als
 *     Event „ml-run-end“ {game, points} heraus, fürs Leaderboard
 *   - Bierkrug-Powerups: selten, aus dem Seed, schweben über Boden oder Plattform.
 *     Einsammeln = 8 s „Malzrausch“: höhere Sprünge, Geister prallen ab, Figur leuchtet
 *     malz und schwankt (nur optisch), Füllstand im HUD. Der Status geht mit (d.r/d.rn);
 *     treffen sich zwei im Rausch: „PROST!“ mit Bonus und Herzen, einmal pro Paar und
 *     Rausch. Ein Krug spielt (über den Sound-Cooldown) einen Sound mit „prost“/„bier“
 *     im Namen, falls es einen gibt.
 */
/* ---------- Tokens (aus tokens.json) ---------- */
const C = {
  void: '#0D0B10', panel: '#17131C', line: '#2A2331', lineStrong: '#3A3144',
  ink: '#F7F2FA', inkSoft: '#CFC6D8', inkMuted: '#A99FB4',
  magenta: '#FF48E4', hot: '#DC0FCB', cyan: '#0AE9D2', malz: '#C6FF3D',
  mint: '#1AC29A', herz: '#D400F2', paper: '#F3ECDF', paperInk: '#1A1420',
  paperMuted: '#4A3F55', paperAccent: '#A80A9B', onAccent: '#0D0B10',
  tintCyan: 'rgba(10,233,210,0.12)', tintMagenta: 'rgba(255,72,228,0.14)', tintMalz: 'rgba(198,255,61,0.12)',
  // Erd- und Blattfarben: laut System nur im Baustein Hofleben
  soil: '#3A2A22', plot: '#5A4031', plotWet: '#3F2C22', leaf: '#7BC043', leafDark: '#3E6B1F', hotbar: '#E4D8C4'
};
const F = {
  display: '"Unbounded", "Arial Black", sans-serif',
  sans: '"Space Grotesk", system-ui, sans-serif',
  mono: '"JetBrains Mono", ui-monospace, monospace'
};
const W = 480, H = 270; // logische Auflösung, 16:9

/* ---------- Helfer ---------- */
const clamp = (v, a, b) => v < a ? a : v > b ? b : v;
const lerp = (a, b, t) => a + (b - a) * t;
const dist = (ax, ay, bx, by) => Math.hypot(ax - bx, ay - by);
const rnd = (a, b) => a + Math.random() * (b - a);
const irnd = (a, b) => Math.floor(rnd(a, b + 1));
const pick = arr => arr[Math.floor(Math.random() * arr.length)];
function mulberry32(a) {
  return function () {
    a |= 0; a = a + 0x6D2B79F5 | 0;
    let t = Math.imul(a ^ a >>> 15, 1 | a);
    t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t;
    return ((t ^ t >>> 14) >>> 0) / 4294967296;
  };
}
function hashStr(s) { let h = 2166136261; for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); } return h >>> 0; }
const pad = (n, l) => String(Math.max(0, Math.floor(n))).padStart(l, '0');

function font(weight, size, fam) { return weight + ' ' + size + 'px ' + (F[fam] || fam); }
function text(g, s, x, y, o) {
  o = o || {};
  g.font = font(o.w || 700, o.size || 10, o.fam || 'mono');
  g.fillStyle = o.color || C.ink;
  g.textAlign = o.align || 'left';
  g.textBaseline = o.base || 'alphabetic';
  if (o.ls && 'letterSpacing' in g) g.letterSpacing = o.ls + 'px';
  g.fillText(s, x, y);
  if ('letterSpacing' in g) g.letterSpacing = '0px';
}
function rrect(g, x, y, w, h, r) {
  g.beginPath();
  if (g.roundRect) g.roundRect(x, y, w, h, r);
  else { g.moveTo(x + r, y); g.arcTo(x + w, y, x + w, y + h, r); g.arcTo(x + w, y + h, x, y + h, r); g.arcTo(x, y + h, x, y, r); g.arcTo(x, y, x + w, y, r); g.closePath(); }
}
/* HUD im Stil von ml-hud: Label klein in Versalien, Wert groß darunter */
function hud(g, label, value, x, y, color, align) {
  text(g, label.toUpperCase(), x, y, { size: 7, color: C.inkMuted, ls: 0.6, align });
  text(g, value, x, y + 13, { size: 12, color: color || C.ink, ls: 0.4, align });
}

/* Pac-Man (PixelCrew): kauender Mund, Auge */
function drawPac(g, x, y, r, dir, t, color) {
  const m = (Math.sin(t * 16) * 0.5 + 0.5) * 0.42 + 0.04;
  g.save(); g.translate(x, y); g.rotate(dir || 0);
  g.fillStyle = color || C.magenta;
  g.beginPath(); g.moveTo(0, 0); g.arc(0, 0, r, m * Math.PI, (2 - m) * Math.PI); g.closePath(); g.fill();
  g.fillStyle = C.void; g.fillRect(-r * 0.15, -r * 0.7, r * 0.28, r * 0.28);
  g.restore();
}
/* Geist (PixelCrew) */
function drawGhost(g, x, y, s, color, t, look) {
  g.save(); g.translate(x - 7 * s, y - 7.5 * s); g.scale(s, s);
  g.fillStyle = color;
  const wob = Math.floor((t || 0) * 6) % 2;
  g.beginPath(); g.moveTo(1, 7); g.arc(7, 7, 6, Math.PI, 0); g.lineTo(13, 15);
  if (wob) { g.lineTo(11, 13); g.lineTo(9, 15); g.lineTo(7, 13); g.lineTo(5, 15); g.lineTo(3, 13); g.lineTo(1, 15); }
  else { g.lineTo(12, 13); g.lineTo(10, 15); g.lineTo(8, 13); g.lineTo(6, 15); g.lineTo(4, 13); g.lineTo(2, 15); g.lineTo(1, 14); }
  g.closePath(); g.fill();
  g.fillStyle = C.ink; g.fillRect(3, 5, 3, 3); g.fillRect(8, 5, 3, 3);
  g.fillStyle = C.void; const lx = look < 0 ? 0 : 1; g.fillRect(3 + lx, 6, 2, 2); g.fillRect(8 + lx, 6, 2, 2);
  g.restore();
}
/* 7 × 6-Pixelherz (Herzen) */
const HEART = ['0110110', '1111111', '1111111', '0111110', '0011100', '0001000'];
function drawHeart(g, x, y, px, color, outline) {
  for (let r = 0; r < 6; r++) for (let c = 0; c < 7; c++) if (HEART[r][c] === '1') {
    if (outline) {
      const edge = r === 0 || c === 0 || c === 6 || HEART[r - 1][c] !== '1' || HEART[r][c - 1] !== '1' || HEART[r][c + 1] !== '1' || !HEART[r + 1] || HEART[r + 1][c] !== '1';
      if (!edge) continue;
    }
    g.fillStyle = color; g.fillRect(x + c * px, y + r * px, px, px);
  }
}

/* Bierkrug-Icon (viewBox 0 0 28 30) */
function drawMug(g, x, y, s, fill) {
  g.save(); g.translate(x, y); g.scale(s, s);
  g.fillStyle = C.paper;
  [[5, 9, 4], [10, 6.5, 4.5], [15.5, 7, 4], [19.5, 9.5, 3]].forEach(c => { g.beginPath(); g.arc(c[0], c[1], c[2], 0, 7); g.fill(); });
  g.fillStyle = fill || C.malz; g.fillRect(4.2, 13, 13.6, 11.8);
  g.strokeStyle = C.mint; g.lineWidth = 2.4; g.strokeRect(3, 11, 16, 15);
  g.fillStyle = C.mint; [7, 10.2, 13.4].forEach(xx => g.fillRect(xx, 14, 1.6, 9));
  g.beginPath(); g.moveTo(19, 14); g.lineTo(22.5, 14); g.quadraticCurveTo(24.5, 14, 24.5, 16); g.lineTo(24.5, 21); g.quadraticCurveTo(24.5, 23, 22.5, 23); g.lineTo(19, 23); g.stroke();
  g.fillRect(1, 26.5, 20, 3);
  g.restore();
}


/* ---------- Die Tür (Mashup) ----------
 * In jeder Welt gleich: Rahmen paper, Türblatt magenta, Knauf malz, pulsierendes Malz-Leuchten.
 * open: 0 = zu, 1 = offen (Licht fällt heraus). */
function drawDoor(g, x, y, w, h, t, open, label) {
  open = open || 0;
  const pulse = Math.sin(t * 4) * 0.5 + 0.5;
  g.save();
  g.shadowColor = C.malz; g.shadowBlur = 8 + pulse * 10;
  g.fillStyle = C.paper; g.fillRect(x - 2, y - 2, w + 4, h + 2);
  g.shadowBlur = 0;
  g.fillStyle = C.malz; g.fillRect(x, y, w, h); // Licht dahinter
  g.fillStyle = 'rgba(255,255,255,' + (0.3 + pulse * 0.3) + ')'; g.fillRect(x + w * 0.3, y, w * 0.4, h);
  const lw = w * (1 - open * 0.85);
  g.fillStyle = C.magenta; g.fillRect(x, y, lw, h);
  g.strokeStyle = C.hot; g.lineWidth = 1;
  if (lw > 5) { g.strokeRect(x + 2.5, y + 3.5, lw - 5, h * 0.36); g.strokeRect(x + 2.5, y + h * 0.5, lw - 5, h * 0.42); }
  g.fillStyle = C.malz; g.beginPath(); g.arc(x + lw - 3.2, y + h * 0.55, 1.6, 0, 7); g.fill();
  g.fillStyle = C.void; g.fillRect(x - 3, y + h, w + 6, 2);
  g.restore();
  if (label !== false) {
    const bob = Math.sin(t * 3) * 2;
    text(g, label || 'TÜR', x + w / 2, y - 6 + bob, { size: 7, color: C.malz, align: 'center', ls: 1 });
  }
}

/* ---------- Eingabe ----------
 * held: Set von Codes (ArrowLeft, KeyA, Space …), pressed: Set nur in diesem Frame.
 * taps: Liste von {x,y} (logische Koordinaten), swipe: 'left'|'right'|'up'|'down'|null
 * pointer: {x,y,down}. Für den Autopiloten erzeugt jedes Spiel ein eigenes virtuelles Input. */
function makeInput() {
  return { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } };
}
function clearFrame(inp) { inp.pressed.clear(); inp.taps.length = 0; inp.swipe = null; }
const DIRS = {
  left: ['ArrowLeft', 'KeyA'], right: ['ArrowRight', 'KeyD'], up: ['ArrowUp', 'KeyW'], down: ['ArrowDown', 'KeyS'],
  action: ['Space', 'Enter', 'KeyJ']
};
function isHeld(inp, name, noWasd) { return DIRS[name].some((c, i) => (!noWasd || i === 0 || name === 'action') && inp.held.has(c)); }
function wasPressed(inp, name, noWasd) { return DIRS[name].some((c, i) => (!noWasd || i === 0 || name === 'action') && inp.pressed.has(c)); }
function pressedDir(inp, noWasd) {
  for (const d of ['left', 'right', 'up', 'down']) if (wasPressed(inp, d, noWasd)) return d;
  if (inp.swipe) return inp.swipe;
  return null;
}
function heldDir(inp, noWasd) {
  for (const d of ['left', 'right', 'up', 'down']) if (isHeld(inp, d, noWasd)) return d;
  return null;
}
const DV = { left: [-1, 0], right: [1, 0], up: [0, -1], down: [0, 1] };
const OPP = { left: 'right', right: 'left', up: 'down', down: 'up' };

/* Spiele-Registry */
const GAMES = {};
/* ---------- Gemeinsame Overlays ---------- */
function drawBanner(g, title, sub, color) {
  g.fillStyle = 'rgba(13,11,16,0.78)'; g.fillRect(0, 0, W, H);
  text(g, title, W / 2, H / 2 - 4, { fam: 'display', w: 900, size: 26, color: color || C.magenta, align: 'center' });
  if (sub) text(g, sub, W / 2, H / 2 + 18, { size: 9, color: C.inkSoft, align: 'center' });
}
/* Erfolgsmeldung im Stil von ml-passed */
function drawPassed(g, s, x, y, size, alpha) {
  g.save(); g.globalAlpha = alpha == null ? 1 : alpha;
  const f = '900 italic ' + size + 'px ' + F.display;
  g.font = f; g.textAlign = 'center'; g.textBaseline = 'alphabetic';
  g.fillStyle = C.hot; g.fillText(s, x + size * 0.11, y + size * 0.11);
  g.fillStyle = C.void; g.fillText(s, x + size * 0.07, y + size * 0.07);
  g.fillStyle = C.malz; g.fillText(s, x, y);
  g.restore();
}
/* schwebende Punkte-Texte (+1 Münze, + 1 Kasten Malzbier …) */
function floaters() {
  const list = [];
  return {
    add(x, y, s, color) { list.push({ x, y, s, color: color || C.malz, t: 0 }); },
    update(dt) { for (let i = list.length - 1; i >= 0; i--) { list[i].t += dt; list[i].y -= dt * 22; if (list[i].t > 1.1) list.splice(i, 1); } },
    draw(g, ox) {
      list.forEach(f => {
        g.globalAlpha = clamp(1.6 - f.t * 1.4, 0, 1);
        if (f.s === '♥') drawHeart(g, f.x - (ox || 0) - 7, f.y - 6, 2, f.color);
        else text(g, f.s, f.x - (ox || 0), f.y, { size: 9, color: f.color, align: 'center', w: 700 });
      });
      g.globalAlpha = 1;
    }
  };
}

/* =========================================================
 * JUMPRUN · Bonus-Block, Ziegel in magenta-hot, Münzen, HUD
 * Spielfigur ist Pac-Man (PixelCrew), Gegner sind die Geister.
 * Level werden in 16-Spalten-Stücken aus einem Seed erzeugt –
 * dieselbe Welt für alle, die sich im Treffpunkt begegnen.
 * ========================================================= */
const JT = 18, JGROUND = 13, JCH = 16;

/* Lautsprecher-Blöcke: im Schnitt alle ~30 Spalten einer, eigener Zufallsstrom,
 * damit der restliche Level gleich bleibt. Reihe 9 = mit einem Sprung erreichbar. */
const SPEAKER_ROW = 9, SPEAKER_CHANCE = 0.55;
function placeSpeaker(seed, ch) {
  if (ch.i < 1) return;
  const r = mulberry32((seed >>> 0) * 17 + ch.i * 7919 + 3);
  if (r() >= SPEAKER_CHANCE) return;
  for (let k = 0; k < 10; k++) {
    const c = 1 + Math.floor(r() * (JCH - 2));
    let free = ch.ground[c];
    for (let row = SPEAKER_ROW - 2; row < JGROUND && free; row++) if (ch.blocks.has(c + ',' + row)) free = false;
    if (free) { ch.blocks.set(c + ',' + SPEAKER_ROW, 's'); return; }
  }
}

/* Bierkrüge: etwa in jedem dritten Stück einer, über dem Boden oder auf einer Plattform */
const MUG_CHANCE = 0.32;
function placeMug(seed, ch) {
  if (ch.i < 2) return;
  const r = mulberry32((seed >>> 0) * 23 + ch.i * 15485863 + 11);
  if (r() >= MUG_CHANCE) return;
  for (let k = 0; k < 10; k++) {
    const c = 1 + Math.floor(r() * (JCH - 2));
    if (ch.blocks.get(c + ',' + SPEAKER_ROW) === 's') continue;
    // höchste feste Kachel in dieser Spalte suchen (Boden oder Block), Krug eine Reihe darüber
    let top = ch.ground[c] ? JGROUND : null;
    for (let row = 4; row < JGROUND; row++) if (ch.blocks.has(c + ',' + row)) { top = row; break; }
    if (top == null || top < 6) continue;
    let free = true;
    for (let row = top - 2; row < top; row++) if (ch.blocks.has(c + ',' + row)) free = false;
    if (!free) continue;
    ch.mugs.push({ x: (ch.i * JCH + c) * JT + 9, y: (top - 1) * JT + 6, taken: false });
    return;
  }
}

/* Herz-Pickups (Treffpunkt): selten, eigener Zufallsstrom, schweben über dem Boden */
const HEART_CHANCE = 0.12;
function placeHeart(seed, ch) {
  if (ch.i < 3) return;
  const r = mulberry32((seed >>> 0) * 29 + ch.i * 2654435761 + 5);
  if (r() >= HEART_CHANCE) return;
  for (let k = 0; k < 10; k++) {
    const c = 1 + Math.floor(r() * (JCH - 2));
    if (!ch.ground[c]) continue;
    let free = true;
    for (let row = JGROUND - 4; row < JGROUND; row++) if (ch.blocks.has(c + ',' + row)) free = false;
    if (!free || ch.mugs.some(m => Math.abs(m.x - ((ch.i * JCH + c) * JT + 9)) < JT * 2)) continue;
    ch.hearts.push({ x: (ch.i * JCH + c) * JT + 9, y: (JGROUND - 2) * JT + 4, taken: false });
    return;
  }
}

function makeLevel(seed, finite, opts) {
  const chunks = new Map();
  function gen(i) {
    const r = mulberry32((seed >>> 0) * 31 + i * 104729 + 7);
    const ch = { i, ground: new Array(JCH).fill(true), blocks: new Map(), coins: [], ghosts: [], mugs: [], hearts: [], flag: null };
    const base = i * JCH;
    const set = (c, row, t) => ch.blocks.set(c + ',' + row, t);
    const coin = (c, row) => ch.coins.push({ x: (base + c) * JT + 9, y: row * JT + 9, taken: false });
    const ghost = (c0, c1) => ch.ghosts.push({ x0: (base + c0) * JT + 9, x1: (base + c1) * JT + 9, ph: r() * 6.28, spd: 0.6 + r() * 0.5, alive: true, color: r() < 0.5 ? C.cyan : C.malz });
    if (i === 0) { for (let c = 8; c < 12; c++) coin(c, 11); }
    else if (finite && i === finite) { ch.flag = 9; coin(4, 11); coin(5, 11); }
    else if (finite && i > finite) { /* flach */ }
    else {
      const kind = Math.floor(r() * 6);
      if (kind === 0) {
        const g0 = 5 + Math.floor(r() * 5), w = 2 + Math.floor(r() * 2);
        for (let c = g0; c < g0 + w; c++) ch.ground[c] = false;
        for (let c = g0 - 1; c <= g0 + w; c++) coin(c, c === g0 - 1 || c === g0 + w ? 10 : 9);
      } else if (kind === 1) {
        const a = 3 + Math.floor(r() * 6);
        ['b', 'q', 'b', 'q', 'b'].forEach((t, k) => set(a + k, 9, t));
        coin(a + 2, 8);
        if (r() < 0.6) ghost(1, 14);
      } else if (kind === 2) {
        const s = 3 + Math.floor(r() * 4);
        [1, 2, 3].forEach((h, k) => { for (let y = 0; y < h; y++) set(s + k, JGROUND - 1 - y, 'b'); });
        coin(s + 2, JGROUND - 5); coin(s + 3, JGROUND - 5);
        [3, 2, 1].forEach((h, k) => { for (let y = 0; y < h; y++) set(s + 5 + k, JGROUND - 1 - y, 'b'); });
      } else if (kind === 3) {
        ghost(2, 13); if (r() < 0.5) ghost(6, 15);
        for (let c = 5; c < 10; c++) coin(c, 10);
      } else if (kind === 4) {
        const a = 2 + Math.floor(r() * 3);
        for (let c = a; c < a + 4; c++) set(c, 10, 'b');
        set(a + 6, 7, 'b'); set(a + 7, 7, 'q'); set(a + 8, 7, 'b');
        coin(a + 1, 9); coin(a + 2, 9); coin(a + 7, 6);
      } else {
        set(3, 9, 'q');
        for (let c = 9; c < 11; c++) ch.ground[c] = false;
        coin(9, 9); coin(10, 9);
        if (r() < 0.5) ghost(12, 15);
      }
    }
    if (opts && opts.speakers) placeSpeaker(seed, ch);
    if (opts && opts.mugs) placeMug(seed, ch);
    if (opts && opts.hearts) placeHeart(seed, ch);
    return ch;
  }
  const L = {
    seed,
    chunk(i) {
      if (i < 0) i = 0;
      let ch = chunks.get(i);
      if (!ch) {
        ch = gen(i); chunks.set(i, ch);
        if (chunks.size > 48) { const first = chunks.keys().next().value; chunks.delete(first); }
      }
      return ch;
    },
    solid(col, row) {
      if (row < 0 || row > 14) return null;
      if (col < 0) return 'g';
      const ch = L.chunk(Math.floor(col / JCH)), c = col - ch.i * JCH;
      if (row >= JGROUND && ch.ground[c]) return 'g';
      return ch.blocks.get(c + ',' + row) || null;
    },
    setBlock(col, row, t) {
      const ch = L.chunk(Math.floor(col / JCH)); ch.blocks.set((col - ch.i * JCH) + ',' + row, t);
    },
    ghostPos(gh, t) { return gh.x0 + (gh.x1 - gh.x0) * (0.5 + 0.5 * Math.sin(t * gh.spd + gh.ph)); },
    each(camX, fn) { // alle Stücke im Sichtfeld
      const a = Math.floor((camX - 40) / (JCH * JT)), b = Math.floor((camX + W + 40) / (JCH * JT));
      for (let i = Math.max(0, a); i <= b; i++) fn(L.chunk(i));
    }
  };
  return L;
}

function newRunner(x, color) {
  return { x, y: (JGROUND - 1) * JT - 14, w: 14, h: 14, vx: 0, vy: 0, onGround: false, coyote: 0, dir: 0, inv: 0, color: color || C.magenta, safeX: x };
}
/* Physik eines Läufers. ctl: {base, left, right, jump, jumpPressed} */
function stepRunner(p, ctl, dt, L, onBump) {
  const target = ctl.base + (ctl.right ? 62 : 0) - (ctl.left ? 58 : 0);
  p.vx = lerp(p.vx, target, Math.min(1, dt * 8));
  if (ctl.jumpPressed && (p.onGround || p.coyote > 0)) { p.vy = -(ctl.jumpV || 430); p.onGround = false; p.coyote = 0; }
  const grav = (ctl.jump && p.vy < 0) ? 820 : 1500;
  p.vy = Math.min(p.vy + grav * dt, 620);
  p.blocked = false;
  // x
  p.x += p.vx * dt;
  const r0 = Math.floor((p.y + 1) / JT), r1 = Math.floor((p.y + p.h - 1) / JT);
  if (p.vx > 0) {
    const col = Math.floor((p.x + p.w) / JT);
    for (let r = r0; r <= r1; r++) if (L.solid(col, r)) { p.x = col * JT - p.w - 0.01; p.vx = 0; p.blocked = true; break; }
  } else if (p.vx < 0) {
    const col = Math.floor(p.x / JT);
    for (let r = r0; r <= r1; r++) if (L.solid(col, r)) { p.x = (col + 1) * JT + 0.01; p.vx = 0; p.blocked = true; break; }
  }
  // y
  p.y += p.vy * dt;
  const c0 = Math.floor((p.x + 1) / JT), c1 = Math.floor((p.x + p.w - 1) / JT);
  const was = p.onGround; p.onGround = false;
  if (p.vy >= 0) {
    const row = Math.floor((p.y + p.h) / JT);
    for (let c = c0; c <= c1; c++) if (L.solid(c, row)) { p.y = row * JT - p.h; p.vy = 0; p.onGround = true; break; }
  } else {
    const row = Math.floor(p.y / JT);
    let hit = null;
    for (let c = c0; c <= c1; c++) { const s = L.solid(c, row); if (s) { if (!hit || s === 'q' || s === 's') hit = { c, s }; } }
    if (hit) { p.y = (row + 1) * JT; p.vy = 0; if (onBump) onBump(hit.c, row, hit.s); }
  }
  p.coyote = p.onGround ? 0.09 : Math.max(0, p.coyote - dt);
  if (p.onGround && !was) p.land = 0.12;
  p.land = Math.max(0, (p.land || 0) - dt);
  p.dir = 0;
}
/* Autopilot: springt über Lücken, Wände und Geister, stößt gern Bonus-Blöcke an */
function runnerAI(p, L, t, mem, dt) {
  const front = p.x + p.w, footRow = Math.floor((p.y + p.h - 1) / JT);
  let jump = false;
  if (p.onGround) {
    const ahead = Math.floor((front + 7) / JT);
    if (!L.solid(ahead, footRow + 1)) jump = true;
    const fc = Math.floor((front + 9) / JT);
    if (L.solid(fc, footRow) || L.solid(fc, footRow - 1)) jump = true;
    L.each(p.x - W / 2, ch => ch.ghosts.forEach(gh => {
      if (!gh.alive) return;
      const gx = L.ghostPos(gh, t), d = gx - front;
      if (d > 0 && d < 44) jump = true;
    }));
    const cc = Math.floor((p.x + 7) / JT);
    for (let r = footRow - 4; r <= footRow - 2; r++) {
      if (L.solid(cc, r) === 'q' && !L.solid(cc, r + 1) && (mem.lastQ !== cc)) { mem.lastQ = cc; if (Math.random() < 0.8) jump = true; }
    }
  }
  if (jump) mem.hold = 0.32;
  mem.hold = Math.max(0, (mem.hold || 0) - dt);
  return { jump: mem.hold > 0, jumpPressed: jump };
}

/* Zeichnen: Hintergrund mit Silhouette, Ziegel, Blöcke, Münzen, Geister, Flagge */
function drawLevel(g, L, camX, t, goal) {
  g.fillStyle = C.void; g.fillRect(0, 0, W, H);
  // ferne Skyline in line (Parallaxe 0.35)
  const px = camX * 0.35, bw = 34;
  for (let k = Math.floor(px / bw) - 1; k < Math.floor((px + W) / bw) + 2; k++) {
    const hh = 30 + (hashStr('b' + k) % 70), x = k * bw - px;
    g.fillStyle = C.panel; g.fillRect(x, JGROUND * JT - hh, bw - 3, hh);
    g.fillStyle = C.line;
    for (let wy = JGROUND * JT - hh + 6; wy < JGROUND * JT - 8; wy += 10) for (let wx = 5; wx < bw - 8; wx += 8) if (hashStr(k + ':' + wx + ':' + wy) % 5 === 0) g.fillRect(x + wx, wy, 3, 4);
  }
  // Pellets als Horizont
  g.fillStyle = C.lineStrong;
  for (let x = -((camX * 0.6) % 24); x < W; x += 24) g.fillRect(x, 60, 2, 2);
  const c0 = Math.floor(camX / JT) - 1, c1 = c0 + Math.ceil(W / JT) + 2;
  for (let c = c0; c <= c1; c++) {
    const x = c * JT - camX;
    for (let r = 0; r < 15; r++) {
      const s = L.solid(c, r); if (!s) continue;
      const y = r * JT;
      if (s === 'g' || s === 'b') {
        g.fillStyle = C.hot; g.fillRect(x, y, JT, JT);
        g.fillStyle = C.void;
        g.fillRect(x, y, JT, 2); g.fillRect(x, y + 9, JT, 1.5);
        const off = (r % 2) ? 9 : 0; g.fillRect(x + off, y, 1.5, 9); g.fillRect(x + ((off + 9) % 18), y + 9, 1.5, 9);
        if (s === 'g' && r === JGROUND) { g.fillStyle = C.void; g.fillRect(x, y, JT, 2); }
      } else if (s === 'q' || s === 'u' || s === 'p') {
        const bump = s === 'p' ? -4 : 0;
        g.fillStyle = s === 'u' || s === 'p' ? C.lineStrong : C.malz;
        g.fillRect(x + 1, y + 1 + bump, JT - 2, JT - 2);
        g.strokeStyle = C.onAccent; g.lineWidth = 1.5; g.strokeRect(x + 1.5, y + 1.5 + bump, JT - 3, JT - 3);
        g.fillStyle = 'rgba(13,11,16,.25)'; g.fillRect(x + 1.5, y + JT - 4 + bump, JT - 3, 2.5);
        if (s === 'q') text(g, '!', x + 9, y + 14 + Math.sin(t * 5) * 0.6, { fam: 'display', w: 900, size: 12, color: C.onAccent, align: 'center' });
      } else if (s === 's') {
        drawSpeaker(g, x, y, t);
      }
    }
  }
  L.each(camX, ch => {
    ch.coins.forEach(cn => {
      if (cn.taken) return;
      const x = cn.x - camX, sx = Math.abs(Math.cos(t * 3 + cn.x * 0.05));
      g.fillStyle = C.paper; g.strokeStyle = C.malz; g.lineWidth = 2;
      g.beginPath(); g.ellipse(x, cn.y, 1 + 4 * sx, 6, 0, 0, 7); g.fill(); g.stroke();
    });
    ch.hearts.forEach(hp => {
      if (hp.taken) return;
      const bob = Math.sin(t * 3.5 + hp.x * 0.05) * 2;
      g.save(); g.shadowColor = C.magenta; g.shadowBlur = 8; drawHeart(g, hp.x - camX - 7, hp.y - 6 + bob, 2, C.magenta); g.restore();
    });
    ch.mugs.forEach(m => {
      if (m.taken) return;
      const bob = Math.sin(t * 3 + m.x * 0.03) * 2;
      g.save(); g.shadowColor = C.malz; g.shadowBlur = 8; drawMug(g, m.x - camX - 7, m.y - 8 + bob, 0.55); g.restore();
    });
    ch.ghosts.forEach(gh => {
      if (!gh.alive) return;
      const gx = L.ghostPos(gh, t), dir = Math.cos(t * gh.spd + gh.ph);
      drawGhost(g, gx - camX, JGROUND * JT - 8.5, 1.1, gh.color, t, dir);
    });
    if (ch.flag != null) {
      const fx = (ch.i * JCH + ch.flag) * JT - camX;
      if (goal === 'door') drawDoor(g, fx - 2, JGROUND * JT - 34, 18, 34, t, 0.15);
      else {
        g.fillStyle = C.ink; g.fillRect(fx + 6, JGROUND * JT - 96, 4, 96);
        g.fillStyle = C.cyan; g.beginPath(); g.moveTo(fx + 10, JGROUND * JT - 94); g.lineTo(fx + 34, JGROUND * JT - 84); g.lineTo(fx + 10, JGROUND * JT - 74); g.fill();
        g.fillStyle = C.malz; g.beginPath(); g.arc(fx + 8, JGROUND * JT - 98, 3.5, 0, 7); g.fill();
      }
    }
  });
}
/* Lautsprecher-Block: malz wie der Bonus-Block, Lautsprecher mit pulsierenden Wellen */
function drawSpeaker(g, x, y, t) {
  const pulse = Math.sin(t * 6) * 0.5 + 0.5;
  g.save();
  g.shadowColor = C.malz; g.shadowBlur = 4 + pulse * 6;
  g.fillStyle = C.malz; g.fillRect(x + 1, y + 1, JT - 2, JT - 2);
  g.shadowBlur = 0;
  g.strokeStyle = C.onAccent; g.lineWidth = 1.5; g.strokeRect(x + 1.5, y + 1.5, JT - 3, JT - 3);
  g.fillStyle = C.onAccent;
  g.fillRect(x + 4, y + 7, 3, 4);
  g.beginPath(); g.moveTo(x + 7, y + 7); g.lineTo(x + 10, y + 4.5); g.lineTo(x + 10, y + 13.5); g.lineTo(x + 7, y + 11); g.closePath(); g.fill();
  g.strokeStyle = C.onAccent; g.lineWidth = 1.2;
  g.globalAlpha = 0.5 + pulse * 0.5;
  g.beginPath(); g.arc(x + 10.5, y + 9, 2.6, -0.9, 0.9); g.stroke();
  g.beginPath(); g.arc(x + 10.5, y + 9, 4.8, -0.9, 0.9); g.stroke();
  g.restore();
}
function drawRunner(g, p, camX, t, label, labelColor) {
  if (p.inv > 0 && Math.floor(t * 14) % 2) return;
  // Malzrausch: leuchtet malz und schwankt ein bisschen (nur optisch)
  const rausch = p.rausch > 0;
  const cx = p.x + 7 - camX + (rausch ? Math.sin(t * 3.3) * 2 : 0), cy = p.y + 7 + (p.land ? 1 : 0);
  const tilt = rausch ? Math.sin(t * 2.7) * 0.18 : 0;
  g.save(); g.shadowColor = rausch ? C.malz : p.color; g.shadowBlur = rausch ? 14 : 6;
  drawPac(g, cx, cy, 8, (p.vy < -60 ? -0.35 : p.vy > 120 ? 0.35 : 0) + tilt, t, p.color);
  if (rausch) { g.strokeStyle = C.malz; g.lineWidth = 1.5; g.globalAlpha = 0.6 + Math.sin(t * 8) * 0.3; g.beginPath(); g.arc(cx, cy, 11, 0, 7); g.stroke(); }
  g.restore();
  if (label) {
    g.font = font(700, 7, 'mono');
    const tw = g.measureText(label).width + 8;
    rrect(g, cx - tw / 2, cy - 22, tw, 11, 3); g.fillStyle = labelColor || C.panel; g.fill();
    text(g, label, cx, cy - 14, { size: 7, color: labelColor ? C.onAccent : C.ink, align: 'center' });
  }
}
/* Treffer-Logik für Münzen und Geister (gemeinsam für beide Varianten) */
function runnerInteract(p, L, t, hooks) {
  L.each(p.x - W / 2, ch => {
    ch.coins.forEach(cn => {
      if (!cn.taken && Math.abs(cn.x - (p.x + 7)) < 11 && Math.abs(cn.y - (p.y + 7)) < 12) { cn.taken = true; hooks.coin(cn); }
    });
    ch.ghosts.forEach(gh => {
      if (!gh.alive) return;
      const gx = L.ghostPos(gh, t), gy = JGROUND * JT - 8;
      if (Math.abs(gx - (p.x + 7)) < 13 && Math.abs(gy - (p.y + 7)) < 14) {
        if (p.vy > 40 && p.y + p.h < gy + 2) { gh.alive = false; p.vy = -300; hooks.stomp(gx, gy); }
        else if (p.inv <= 0) hooks.hit();
      }
    });
  });
}

/* =========================================================
 * TREFFPUNKT · Jump'n'Run für alle, die gerade auf der Seite sind
 * Alle laufen durch dieselbe Welt (Seed = Raumname) und dieselbe
 * Kamera (Weltzeit = Uhrzeit), deshalb sind alle automatisch
 * gemeinsam unterwegs. Jede Figur läuft per Autopilot, bis ihr
 * Besucher selbst springt.
 *
 * Verbindung, in dieser Reihenfolge:
 *   1. server="wss://…"     eigener Relay (server/relay.mjs)
 *   2. claude.use("room")   wenn die Seite als Claude-Artifact läuft
 *   3. BroadcastChannel     Tabs im selben Browser (immer aktiv, als Rückfall)
 * ========================================================= */
const TREFF_SPEED = 100, TREFF_LOOP = 21600;
const TREFF_COLORS = [C.magenta, C.cyan, C.malz, C.paper, C.mint, C.herz];

/* Wer hat welchen Sound ausgelöst? Jede Figur schickt d.snd = {k, n, c} mit
 * (k zählt hoch, n = Soundname, c = Spalte des Blocks). Liefert die neuen Auslösungen
 * seit dem letzten Aufruf; wer neu dazukommt, wird nur gemerkt (keine alten Hinweise). */
function cleanText(v, max, fallback) {
  return String(v == null ? '' : v).replace(/[^\p{L}\p{N} ._!?'&()+-]/gu, '').trim().slice(0, max) || fallback;
}
function newSoundHints(seen, list) {
  const out = [], ids = new Set();
  list.forEach(({ id, d }) => {
    ids.add(id);
    const snd = d && d.snd;
    const k = snd && typeof snd === 'object' ? snd.k | 0 : 0;
    const before = seen.get(id);
    seen.set(id, k);
    if (before === undefined || k <= before || !k) return;
    out.push({ id, player: cleanText(d.n, 14, 'Gast'), name: cleanText(snd.n, 40, 'Sound'), col: Number.isInteger(snd.c) ? snd.c : null });
  });
  seen.forEach((_, id) => { if (!ids.has(id)) seen.delete(id); });
  return out;
}

/* Leben im Treffpunkt: 3 zum Start, Herz-Pickups bis 5 */
const TREFF_LIVES = 3, TREFF_MAX_LIVES = 5;
/* Malzrausch */
const RAUSCH_SECONDS = 8, RAUSCH_JUMP = 530, NORMAL_JUMP = 430;
/* Geist berührt die Figur von der Seite: im Rausch prallt er ab, sonst „autsch“. */
function ghostTouch(p, rausch) {
  if (rausch > 0) { p.inv = 0.35; return 'bounce'; }
  p.inv = 1.4; p.vy = -260; return 'hit';
}
/* PROST: beide im Rausch und nah beieinander, einmal pro Paar und Rausch.
 * done merkt sich die Paare; myRn/peer.rn zählen die Räusche der beiden. */
function prostCheck(done, myRn, me, peer) {
  if (!me.rausch || !peer.r || peer.dead) return false;
  if (Math.abs(peer.x - me.x) > 30 || Math.abs(peer.y - me.y) > 30) return false;
  const key = peer.id + ':' + myRn + ':' + (peer.rn | 0);
  if (done.has(key)) return false;
  done.add(key);
  if (done.size > 200) done.delete(done.values().next().value);
  return true;
}

function treffNet(opts) {
  const id = Math.random().toString(36).slice(2, 10);
  const room = String(opts.room || 'megalaessig').slice(0, 40);
  const peers = new Map();
  const closers = [];
  let me = null, kind = 'tabs', bc = null, ws = null, roomApi = null, alive = true;
  const handle = (msg) => {
    if (!msg || typeof msg !== 'object' || msg.id === id || typeof msg.id !== 'string') return;
    if (msg.t === 'p' && msg.d && typeof msg.d === 'object') peers.set(msg.id, { d: msg.d, at: Date.now() });
    else if (msg.t === 'bye') peers.delete(msg.id);
  };
  const send = (m) => {
    try { if (bc) bc.postMessage(m); } catch (e) {}
    try { if (ws && ws.readyState === 1) ws.send(JSON.stringify(m)); } catch (e) {}
  };
  if ('BroadcastChannel' in window) {
    try { bc = new BroadcastChannel('ml-treff:' + room); bc.onmessage = e => handle(e.data); closers.push(() => bc.close()); } catch (e) { bc = null; }
  }
  function openWs() {
    if (!alive || !opts.server) return;
    try {
      const url = opts.server + (opts.server.indexOf('?') >= 0 ? '&' : '?') + 'room=' + encodeURIComponent(room);
      ws = new WebSocket(url);
      ws.onopen = () => { kind = 'relay'; };
      ws.onmessage = e => { try { handle(JSON.parse(e.data)); } catch (er) {} };
      ws.onclose = () => { if (kind === 'relay') kind = 'tabs'; ws = null; if (alive) setTimeout(openWs, 3000); };
      ws.onerror = () => { try { ws.close(); } catch (e) {} };
    } catch (e) { ws = null; }
  }
  if (opts.server) openWs();
  else if (window.claude && typeof window.claude.use === 'function') {
    Promise.race([Promise.resolve(window.claude.use('room')).catch(() => null), new Promise(r => setTimeout(() => r(null), 11000))]).then(r => {
      if (!r || !alive) return;
      roomApi = r; kind = 'room';
      const un = r.onPeers(() => {}, () => { roomApi = null; kind = 'tabs'; });
      closers.push(un);
    });
  }
  const iv = setInterval(() => {
    if (!me) return;
    send({ t: 'p', id, d: me });
    if (roomApi) roomApi.presence({ mlt: me }).catch(() => {});
  }, 100);
  closers.push(() => clearInterval(iv));
  const bye = () => send({ t: 'bye', id });
  window.addEventListener('pagehide', bye);
  closers.push(() => window.removeEventListener('pagehide', bye));
  return {
    id,
    kind: () => kind,
    setMe(d) { me = d; },
    list() {
      const now = Date.now(), out = [];
      peers.forEach((v, k) => { if (now - v.at < 3500) out.push({ id: k, d: v.d }); else if (now - v.at > 15000) peers.delete(k); });
      if (roomApi) {
        let ps = [];
        try { ps = roomApi.peers(); } catch (e) {}
        ps.forEach(p => {
          const d = p && p.presence && p.presence.mlt;
          if (!d || p.sameTab || now - p.updatedAt > 5000) return;
          if (!out.some(o => o.id === p.peer || (o.d && o.d.id === d.id))) out.push({ id: p.peer, d });
        });
      }
      return out;
    },
    close() { alive = false; bye(); closers.forEach(f => { try { f(); } catch (e) {} }); try { if (ws) ws.close(); } catch (e) {} }
  };
}

GAMES.treff = {
  title: 'Treffpunkt', help: 'Läuft von selbst mit · Leertaste / ↑ / tippen = springen · auf Köpfe springen = High Five · 3 Herzen: Geister und Abstürze kosten eins',
  create(api) {
    const o = api.opts || {};
    const room = o.room || 'megalaessig';
    const L = makeLevel(hashStr('treff:' + room), 0, { speakers: true, mugs: true, hearts: true });
    const net = treffNet({ room, server: o.server });
    const colorIdx = irnd(0, TREFF_COLORS.length - 1);
    const name = (o.name || ('Spieler ' + irnd(2, 99))).slice(0, 14);
    const fl = floaters();
    const shared = () => (Date.now() / 1000) % TREFF_LOOP;
    let camX = shared() * TREFF_SPEED, camPrev = camX;
    const p = newRunner(camX + 150, TREFF_COLORS[colorIdx]);
    const mem = {}, view = new Map();
    let coins = 0, fives = 0, dead = 0, tick = 0, heartT = 0, lastCount = 0, lastAlive = 1, joinMsg = 0;
    // Sounds: snd geht mit jeder Positionsnachricht raus, hint = Zeile im HUD
    let snd = null, sndK = 0, busy = false, hint = null;
    let rausch = 0, rn = 0, prosts = 0;
    const prostDone = new Set();
    // Leben: Geist (außer im Malzrausch) oder Absturz kostet ein Herz; 0 Herzen = Game Over.
    // Der Autopilot verliert keine Herzen. Ein Lauf endet bei Game Over.
    let lives = TREFF_LIVES, over = 0, run = newRun(), outMsg = null;
    const outSeen = new Map();
    function newRun() { return { coins: 0, fives: 0, dist: 0 }; }
    function loseLife(fell) {
      if (api.isAuto() || over) return false;
      lives--;
      fl.add(p.x + 7, p.y - 6, fell ? '-♥ abgestürzt' : '-♥ autsch', C.magenta);
      if (lives > 0) return false;
      over = 0.001; dead = 0;
      if (api.runEnd) api.runEnd(0); // die Web-App zählt die eigenen Punkte des Laufs
      return true;
    }
    function restart() { lives = TREFF_LIVES; over = 0; run = newRun(); respawn(); }
    function drink(x, y) {
      rausch = RAUSCH_SECONDS; rn++;
      api.addScore(25);
      fl.add(x, y, 'MALZRAUSCH!', C.malz);
      if (!api.isAuto()) playSound(x, y - 10, null, { match: 'prost|bier', quiet: true });
    }
    const sndSeen = new Map();
    function showHint(player, name, self) {
      hint = { s: (self ? 'DU' : player) + ' ♪ ' + name, t: 4 };
      api.soundEvent({ player: self ? 'DU' : player, name, self: !!self });
    }
    // spielt einen Sound über el.soundHook(); col = Spalte des Blocks (oder null)
    // o.match: nur Sounds mit diesem Namen (Regex), o.quiet: keine Meldung, wenn es nicht klappt
    function playSound(x, y, col, o) {
      o = o || {};
      if (busy) return Promise.resolve(false);
      busy = true;
      return Promise.resolve(api.soundHook ? api.soundHook({ match: o.match }) : null).then(res => {
        if (!res) { if (!o.quiet) fl.add(x, y, '♪ aus', C.inkMuted); return false; }
        if (!res.ok) { if (o.quiet) return false; fl.add(x, y, res.wait ? '♪ Pause ' + res.wait + ' s' : '♪ ' + (res.msg || 'gerade nicht'), C.inkMuted); return false; }
        const name = cleanText(res.name, 40, 'Sound');
        if (col != null) L.setBlock(col, SPEAKER_ROW, 'u');
        sndK++; snd = { k: sndK, n: name, c: col };
        fl.add(x, y, '♪ ' + name, C.malz);
        api.addScore(40);
        showHint('DU', name, true);
        return true;
      }).catch(() => false).then(r => { busy = false; return r; });
    }
    const hooks = {
      coin(cn) { coins++; run.coins++; api.addScore(10); fl.add(cn.x, cn.y - 8, '+1', C.paper); },
      stomp(x, y) { api.addScore(30); fl.add(x, y - 14, 'Geist weg', C.cyan); },
      hit() {
        if (ghostTouch(p, rausch) === 'bounce') fl.add(p.x + 7, p.y - 6, 'pling', C.malz);
        else if (api.isAuto()) fl.add(p.x + 7, p.y - 6, 'autsch', C.magenta);
        else loseLife(false);
      }
    };
    function respawn() { p.x = camX + 150; p.y = 10; p.vx = TREFF_SPEED; p.vy = 0; p.inv = 1.6; }
    return {
      destroy() { net.close(); },
      triggerSound() { return playSound(p.x + 7, p.y - 10, null); },
      // für Tests und die Konsole
      drink() { drink(p.x + 7, p.y - 10); },
      state: () => ({ rausch, rn, prosts, fives, coins, x: p.x, y: p.y, inv: p.inv, lives, over: over > 0, run: { ...run } }),
      hurt() { hooks.hit(); },
      fall() { p.y = H + 40; },
      level: L,
      update(dt, inp) {
        const auto = api.isAuto();
        const ts = shared();
        camX = ts * TREFF_SPEED;
        if (camX < camPrev - 500) respawn();
        camPrev = camX;
        fl.update(dt);
        rausch = Math.max(0, rausch - dt);
        p.rausch = rausch;
        if (auto && over) restart(); // Zuschauen: gleich weiter
        if (over) {
          over += dt;
          if (over > 0.6 && (wasPressed(inp, 'action') || wasPressed(inp, 'up') || inp.taps.length)) restart();
        } else if (dead) { dead -= dt; if (dead <= 0) { dead = 0; respawn(); } }
        else {
          run.dist += TREFF_SPEED * dt / JT;
          const rel = p.x - camX;
          let ctl;
          if (auto) {
            ctl = Object.assign({ base: TREFF_SPEED, left: rel > 300, right: rel < 130 }, runnerAI(p, L, ts, mem, dt));
          } else {
            const jp = wasPressed(inp, 'action') || wasPressed(inp, 'up') || inp.taps.length > 0;
            ctl = { base: TREFF_SPEED, left: isHeld(inp, 'left'), right: isHeld(inp, 'right'), jump: isHeld(inp, 'action') || isHeld(inp, 'up') || inp.pointer.down, jumpPressed: jp };
          }
          ctl.jumpV = rausch > 0 ? RAUSCH_JUMP : NORMAL_JUMP;
          stepRunner(p, ctl, dt, L, (c, r, s) => {
            if (s === 'q') { L.setBlock(c, r, 'u'); coins++; api.addScore(20); fl.add(c * JT + 9, r * JT - 6, '+1 Münze'); }
            // der Autopilot löst keine Sounds aus, nur wer selbst spielt
            else if (s === 's' && !auto) playSound(c * JT + 9, r * JT - 6, c);
          });
          if (p.x < camX + 4) p.x = camX + 4;
          if (p.x > camX + W - 30) p.x = camX + W - 30;
          p.inv = Math.max(0, p.inv - dt);
          runnerInteract(p, L, ts, hooks);
          L.each(p.x - W / 2, ch => {
            ch.mugs.forEach(m => {
              if (!m.taken && Math.abs(m.x - (p.x + 7)) < 12 && Math.abs(m.y - (p.y + 7)) < 14) { m.taken = true; drink(m.x, m.y - 10); }
            });
            ch.hearts.forEach(hp => {
              if (hp.taken || lives >= TREFF_MAX_LIVES || Math.abs(hp.x - (p.x + 7)) > 12 || Math.abs(hp.y - (p.y + 7)) > 14) return;
              hp.taken = true; lives++; fl.add(hp.x, hp.y - 10, '+♥', C.magenta);
            });
          });
          // Absturz: ein Herz weniger (auch im Malzrausch), dann Respawn oder Game Over
          if (p.y > H + 30) { if (!loseLife(true)) dead = 0.8; }
        }
        // eigene Position teilen (relativ zur Kamera, damit Uhrabweichungen nicht stören)
        tick = (tick + 1) % 1000;
        const me = { id: net.id, rx: Math.round(p.x - camX), y: Math.round(p.y), vy: Math.round(p.vy), c: colorIdx, n: name, s: coins, k: tick, d: dead || over ? 1 : 0, h: lives, o: over ? 1 : 0 };
        if (snd) me.snd = snd;
        if (rausch > 0) { me.r = 1; me.rn = rn; }
        net.setMe(me);
        // Mitspieler glätten
        const list = net.list(), seen = new Set();
        newSoundHints(sndSeen, list).forEach(h => {
          if (h.col != null) { const cur = L.solid(h.col, SPEAKER_ROW); if (cur === 's') L.setBlock(h.col, SPEAKER_ROW, 'u'); }
          const v = view.get(h.id);
          if (v) fl.add(camX + v.rx + 7, v.y - 16, '♪ ' + h.name, C.malz);
          showHint(h.player, h.name, false);
        });
        if (hint) { hint.t -= dt; if (hint.t <= 0) hint = null; }
        list.forEach(({ id, d }) => {
          if (typeof d.rx !== 'number' || typeof d.y !== 'number') return;
          seen.add(id);
          let v = view.get(id);
          if (!v) { v = { rx: d.rx, y: d.y }; view.set(id, v); }
          v.rx = lerp(v.rx, clamp(d.rx, -40, W + 40), Math.min(1, dt * 12));
          v.y = lerp(v.y, clamp(d.y, -100, H + 60), Math.min(1, dt * 12));
          v.vy = +d.vy || 0; v.c = clamp(d.c | 0, 0, TREFF_COLORS.length - 1);
          v.n = String(d.n || 'Gast').replace(/[^\p{L}\p{N} ._-]/gu, '').slice(0, 14) || 'Gast';
          v.s = Math.max(0, d.s | 0); v.dead = !!d.d;
          v.r = !!d.r; v.rn = d.rn | 0;
          v.out = !!d.o; v.h = clamp(d.h | 0, 0, TREFF_MAX_LIVES);
          // "<Nick> ist raus", einmal beim Wechsel auf Game Over
          if (v.out && !outSeen.get(id)) outMsg = { s: v.n + ' ist raus', t: 3 };
          outSeen.set(id, v.out);
        });
        if (outMsg) { outMsg.t -= dt; if (outMsg.t <= 0) outMsg = null; }
        view.forEach((v, id) => { if (!seen.has(id)) view.delete(id); });
        if (view.size > lastCount) { joinMsg = 3; }
        // "Dabei" zählt nur, wer noch im Spiel ist
        let alive = over ? 0 : 1; view.forEach(v => { if (!v.out) alive++; });
        if (alive !== lastAlive) { api.players(alive); lastAlive = alive; }
        lastCount = view.size;
        joinMsg = Math.max(0, joinMsg - dt);
        // High Five und Herzen
        heartT -= dt;
        view.forEach((v, vid) => {
          if (v.dead) return;
          const px = camX + v.rx;
          const dx = (px + 7) - (p.x + 7);
          if (!dead && !over && p.vy > 50 && Math.abs(dx) < 13 && p.y + p.h > v.y - 3 && p.y + p.h < v.y + 7) {
            p.vy = -380; fives++; run.fives++; api.addScore(50); fl.add(p.x + 7, p.y - 10, 'HIGH FIVE', C.malz);
          }
          if (!dead && prostCheck(prostDone, rn, { rausch, x: p.x, y: p.y }, { id: vid, x: px, y: v.y, r: v.r, rn: v.rn, dead: v.dead })) {
            prosts++; api.addScore(100);
            fl.add((px + p.x) / 2 + 7, Math.min(v.y, p.y) - 18, 'PROST!', C.malz);
            for (let k = 0; k < 3; k++) fl.add((px + p.x) / 2 - 8 + k * 8, Math.min(v.y, p.y) - 6 - k * 4, '♥', C.magenta);
          }
          if (Math.abs(dx) < 46 && Math.abs(v.y - p.y) < 40 && heartT <= 0) { heartT = 1.1; fl.add((px + p.x) / 2 + 7, Math.min(v.y, p.y) - 4, '♥', C.magenta); }
        });
      },
      draw(g, t) {
        const ts = shared();
        drawLevel(g, L, camX, ts, null);
        fl.draw(g, camX);
        view.forEach(v => {
          if (v.out) { // nach Game Over: blasse Figur
            g.save(); g.globalAlpha = 0.25;
            drawRunner(g, { x: camX + v.rx, y: v.y, vy: 0, inv: 0, color: C.inkMuted }, camX, t, v.n);
            g.restore(); return;
          }
          if (v.dead) return;
          drawRunner(g, { x: camX + v.rx, y: v.y, vy: v.vy, inv: 0, rausch: v.r ? 1 : 0, color: TREFF_COLORS[v.c] }, camX, t + v.rx * 0.01, v.n);
        });
        if (!dead && !over) drawRunner(g, p, camX, t, 'DU', C.malz);
        // HUD
        g.fillStyle = 'rgba(13,11,16,.55)'; g.fillRect(0, 0, W, 34);
        let total = coins; view.forEach(v => total += v.s);
        hud(g, 'Dabei', String(lastAlive), 18, 14, C.magenta);
        // Leben als Pixelherzen unter der Leiste
        for (let i = 0; i < Math.max(TREFF_LIVES, lives); i++) drawHeart(g, 18 + i * 17, 40, 2, i < lives ? C.magenta : C.lineStrong, i >= lives);
        hud(g, 'Münzen gemeinsam', '× ' + pad(total, 3), 82, 14, C.malz);
        hud(g, 'Deine', '× ' + pad(coins, 2), 210, 14);
        hud(g, 'High Fives', String(fives), 278, 14, C.cyan);
        if (rausch > 0) {
          // Bierkrug-Füllstand: läuft in 8 s leer
          const mx = 372, left = rausch / RAUSCH_SECONDS, top = 4 + 13 * 0.9, h = 11.8 * 0.9;
          drawMug(g, mx, 4, 0.9);
          g.fillStyle = C.panel; g.fillRect(mx + 4.2 * 0.9, top, 13.6 * 0.9, h * (1 - left));
          hud(g, 'Malzrausch', Math.ceil(rausch) + ' s', W - 14, 14, C.malz, 'right');
        }
        const k = net.kind();
        const via = k === 'room' ? 'raum' : k === 'relay' ? 'relay' : 'tabs';
        // im Malzrausch steht dort der Bierkrug (siehe oben)
        if (!(rausch > 0)) text(g, '> treffpunkt("' + room.slice(0, 16) + '") · ' + via, W - 14, 26, { size: 7, color: C.inkMuted, align: 'right' });
        if (hint) {
          g.globalAlpha = clamp(hint.t * 2, 0, 1);
          text(g, hint.s, W / 2, H - 12, { size: 9, color: C.malz, align: 'center', w: 700 });
          g.globalAlpha = 1;
        }
        if (outMsg) {
          g.globalAlpha = clamp(outMsg.t * 2, 0, 1);
          text(g, outMsg.s, W / 2, 70, { size: 9, color: C.inkSoft, align: 'center', w: 700 });
          g.globalAlpha = 1;
        }
        if (over) {
          drawBanner(g, 'Game Over', '> verbindung getrennt. nochmal?');
          text(g, run.coins + ' Münzen · ' + run.fives + ' High Fives · ' + Math.floor(run.dist) + ' Blöcke weit', W / 2, H / 2 + 34, { size: 8, color: C.malz, align: 'center' });
          text(g, 'Leertaste / tippen = nochmal · Esc = schließen', W / 2, H / 2 + 50, { size: 8, color: C.inkMuted, align: 'center' });
          return;
        }
        if (!view.size) {
          text(g, '// noch allein unterwegs. Öffne die Seite ein zweites Mal oder schick den Link rum.', W / 2, 54, { size: 8, color: C.inkMuted, align: 'center' });
        } else if (joinMsg > 0) {
          text(g, 'Player ' + (view.size + 1) + ' has joined the game?', W / 2, 56, { fam: 'display', w: 900, size: 12, color: C.malz, align: 'center' });
        }
      }
    };
  }
};
/* =========================================================
 * KELLERKIND · Action-Roguelike von oben. Räume voller Bugs,
 * Türen öffnen sich erst, wenn der Raum leer ist. Itemraum,
 * Endgegner, dann die Luke ein Stockwerk tiefer.
 * WASD laufen, Pfeiltasten schießen (vier Richtungen).
 * ========================================================= */
/* ---------- Kellerkind: Waffen und Perks (Soundshouter-Erweiterung) ----------
 * Eine aktive Waffe (neue ersetzt die alte), Perks stapeln sich bis zu ihrer Grenze.
 * kind: stat (wie im Original), weapon, perk. icon: 5×5-Pixelbild für Boden und HUD. */
const KELLER_WEAPONS = {
  korken: { name: 'Kronkorken', short: 'KORKEN' },
  peitsche: { name: 'Patchkabel-Peitsche', short: 'PEITSCHE', sub: '> nahkampf im bogen, zieht ordentlich' },
  konfetti: { name: 'Konfetti-Kanone', short: 'KONFETTI', sub: '> fünf auf einmal, fächer statt fokus' },
  laser: { name: 'Glasfaser-Laser', short: 'LASER', sub: '> geht durch alles durch. außer kisten.' },
  bumerang: { name: 'Ping-Bumerang', short: 'BUMERANG', sub: '> kommt zurück. trifft zweimal. wie ein echo.' },
  mine: { name: 'USB-Mine', short: 'USB-MINE', sub: '> einstecken, warten, falsch herum. bumm.' },
  granate: { name: 'Sauerteig-Granate', short: 'SAUERTEIG', sub: '> im bogen werfen, geht überall auf' }
};
const KELLER_PERKS = {
  kuehlpad: { name: 'Kühlpad', sub: '> schneller schießen', max: 3, fn: p => { p.fire *= 0.85; } },
  rgb: { name: 'RGB-Beleuchtung', sub: '> +10 % kritische Treffer, sieht schneller aus', max: 3 },
  backup: { name: 'Backup', sub: '> einmal pro keller nicht sterben', max: 1 },
  firewall: { name: 'Firewall', sub: '> kurzer schild nach jedem treffer', max: 2 },
  overclock: { name: 'Overclock', sub: '> tempo und feuerrate, dafür ein herz weniger', max: 2,
    fn: p => { p.speed += 12; p.fire *= 0.85; if (p.max > 2) { p.max -= 2; p.hp = Math.min(p.hp, p.max); } } },
  lag: { name: 'Lag-Schalter', sub: '> gegner hängen kurz, wenn du reinkommst', max: 2 },
  magnet: { name: 'Magnetische Maus', sub: '> pickups kommen zu dir', max: 2 },
  doppelklick: { name: 'Doppelklick', sub: '> chance auf einen zweiten schuss', max: 3 }
};
const KELLER_ICONS = {
  stat: '0111001110011100111000100', korken: '0111011111110111111101110', peitsche: '1100001100001100001100011',
  konfetti: '1010101010101010101010101', laser: '0000011111111110000000000', bumerang: '1111010000100001000011110',
  mine: '0111011011111111101101110', granate: '0010001110111110111000100', kuehlpad: '1010101110111110111010101',
  rgb: '1110010010111001010010010', backup: '1111110001101011000111111', firewall: '1010111111101011111110101',
  overclock: '0010000110111110110000100', lag: '1000010000100001000011111', magnet: '1000110001100011000101110',
  doppelklick: '1101111011000001101111011'
};
/* Inventar eines Kellerkinds: Waffe + Perks (Zähler) */
function kellerLoadout(p) {
  if (!p.weapon) p.weapon = 'korken';
  if (!p.perks) p.perks = {};
  return p;
}
/* Wendet ein Item an. Liefert {ok, msg}: Perks über ihrer Grenze wirken nicht mehr. */
function kellerApply(p, item) {
  kellerLoadout(p);
  if (item.kind === 'weapon') { p.weapon = item.id; return { ok: true }; }
  if (item.kind === 'perk') {
    const def = KELLER_PERKS[item.id], n = p.perks[item.id] || 0;
    if (n >= def.max) return { ok: false, msg: '> mehr geht nicht. ' + def.name + ' ist am limit.' };
    p.perks[item.id] = n + 1;
    if (def.fn) def.fn(p);
    return { ok: true };
  }
  item.fn(p);
  return { ok: true };
}
/* Fächer: n Richtungen um (dx,dy), gesamt `spread` Bogenmaß */
function kellerFan(dx, dy, n, spread) {
  const a = Math.atan2(dy, dx), out = [];
  for (let k = 0; k < n; k++) { const b = a + (n === 1 ? 0 : (k / (n - 1) - 0.5) * spread); out.push({ x: Math.cos(b), y: Math.sin(b) }); }
  return out;
}
function drawIcon5(g, bits, x, y, px, color) {
  g.fillStyle = color;
  for (let i = 0; i < 25; i++) if (bits[i] === '1') g.fillRect(x + (i % 5) * px, y + Math.floor(i / 5) * px, px, px);
}

/* ---------- Kellerkind: Endgegner (Soundshouter-Erweiterung) ----------
 * Pro Keller ein Endgegner. Keller 1 aus der leichten Auswahl, danach zufällig, nie
 * zweimal hintereinander derselbe. Jeder Angriff wird angekündigt (tele > 0). */
const KELLER_BOSSES = {
  megabug: { name: 'Mega-Bug', sub: '> mega_bug.exe läuft. noch.', hp: 1 },
  endlos: { name: 'Der Endlos-Bug', sub: '> while (true) { teile_dich(); }', hp: 0.8 },
  router: { name: 'Der Router', sub: '> blinkt orange. schon wieder.', hp: 0.7 },
  drucker: { name: 'Die Druckerwarteschlange', sub: '> 47 aufträge vor dir. papierstau inklusive.', hp: 1 },
  captcha: { name: 'Der Captcha-Wächter', sub: '> klick alle bilder mit bugs an.', hp: 0.6 },
  update: { name: 'Das Update (87 %)', sub: '> bitte rechner nicht ausschalten.', hp: 1.1 }
};
const KELLER_EASY_BOSSES = ['megabug', 'endlos'];
function chooseBoss(floor, prev, random) {
  const r = random || Math.random;
  const pool = (floor <= 1 ? KELLER_EASY_BOSSES : Object.keys(KELLER_BOSSES)).filter(k => k !== prev);
  return pool[Math.floor(r() * pool.length)] || pool[0];
}

function drawBoss(g, e, t, flash, p) {
  const tele = e.tele > 0 && Math.floor(t * 12) % 2;
  g.save();
  if (e.kind === 'router') {
    // Router: Kasten mit Antennen und LEDs, blinkt beim Neustart
    rrect(g, e.x - 20, e.y - 11, 40, 22, 4); g.fillStyle = flash ? C.ink : C.panel; g.fill();
    g.strokeStyle = tele ? C.magenta : C.inkSoft; g.lineWidth = 2; g.stroke();
    g.strokeStyle = C.inkSoft; g.beginPath(); g.moveTo(e.x - 13, e.y - 11); g.lineTo(e.x - 17, e.y - 24); g.moveTo(e.x + 13, e.y - 11); g.lineTo(e.x + 17, e.y - 24); g.stroke();
    for (let k = 0; k < 5; k++) {
      const on = e.phase === 'reboot' ? Math.floor(t * 8 + k) % 2 : (Math.floor(t * 3 + k * 1.7) % 3) !== 0;
      g.fillStyle = on ? (e.phase === 'reboot' ? C.hot : C.cyan) : C.line; g.fillRect(e.x - 14 + k * 7, e.y + 2, 4, 3);
    }
  } else if (e.kind === 'drucker') {
    // Druckerwarteschlange: Papierkasten, Blatt im Schacht; Warnlinie vor dem Sturmlauf
    if (e.phase === 'aim' && e.dir) {
      g.strokeStyle = C.magenta; g.lineWidth = 2; g.setLineDash([6, 5]); g.globalAlpha = tele ? 1 : 0.5;
      g.beginPath(); g.moveTo(e.x, e.y); g.lineTo(e.x + e.dir.x * 420, e.y + e.dir.y * 420); g.stroke(); g.setLineDash([]); g.globalAlpha = 1;
    }
    rrect(g, e.x - 18, e.y - 13, 36, 26, 4); g.fillStyle = flash ? C.ink : C.paper; g.fill();
    g.fillStyle = C.paperInk; g.fillRect(e.x - 12, e.y - 4, 24, 3);
    g.fillStyle = C.ink; g.fillRect(e.x - 9, e.y - 19 + Math.sin(t * 10) * (e.phase === 'dash' ? 2 : 0.5), 18, 8);
    g.fillStyle = C.hot; g.fillRect(e.x + 10, e.y + 5, 4, 3);
  } else if (e.kind === 'captcha') {
    // Captcha-Wächter: 3×3 Bildraster, eines markiert; beim Teleport angekündigt
    g.globalAlpha = e.phase === 'open' && e.pt < 0.6 ? 0.4 + 0.6 * (Math.floor(t * 12) % 2) : 1;
    rrect(g, e.x - 16, e.y - 16, 32, 32, 4); g.fillStyle = flash ? C.ink : C.paper; g.fill();
    for (let k = 0; k < 9; k++) { g.fillStyle = k === Math.floor(t * 2) % 9 ? C.hot : C.paperMuted; g.fillRect(e.x - 13 + (k % 3) * 9, e.y - 13 + Math.floor(k / 3) * 9, 8, 8); }
    g.globalAlpha = 1;
  } else if (e.kind === 'update') {
    // Update: Kreis mit drehendem Fortschrittsbogen
    g.fillStyle = flash ? C.ink : C.panel; g.beginPath(); g.arc(e.x, e.y, e.r, 0, 7); g.fill();
    g.strokeStyle = tele ? C.magenta : C.cyan; g.lineWidth = 4; g.beginPath(); const a = t * (3 + (1 - e.hp / e.max) * 6);
    g.arc(e.x, e.y, e.r - 3, a, a + Math.PI * 2 * 0.87 * (e.hp / e.max)); g.stroke();
    text(g, Math.ceil(87 * e.hp / e.max) + '%', e.x, e.y + 3, { size: 8, color: C.ink, align: 'center' });
  }
  g.restore();
}

/* Zielrichtung von der Figur zum Mauszeiger (logische Koordinaten), normiert; null wenn zu nah */
function mouseAim(p, pointer) {
  const dx = pointer.x - p.x, dy = pointer.y - p.y, l = Math.hypot(dx, dy);
  return l > 4 ? { x: dx / l, y: dy / l } : null;
}
GAMES.keller = {
  title: 'Kellerkind', help: 'WASD laufen · Maus zielen + klicken = schießen · Pfeiltasten schießen · Touch: gedrückt halten = hinlaufen, zielt von selbst',
  create(api) {
    const TW = 32, TH = 28, COLS = 13, ROWS = 7, OX = 32, OY = 52, RW = COLS * TW, RH = ROWS * TH;
    let lastPointer = null; // für das Fadenkreuz
    const MIDC = 6, MIDR = 3, CX = OX + RW / 2, CY = OY + RH / 2;
    const GAP = { up: [OX + MIDC * TW, OX + (MIDC + 1) * TW], left: [OY + MIDR * TH, OY + (MIDR + 1) * TH] };
    const ITEMS = [
      { name: 'Malzbier', sub: '+ Tempo', fn: p => { p.speed += 16; } },
      { name: 'Kronkorken-Schleuder', sub: 'schneller schießen', fn: p => { p.fire *= 0.78; } },
      { name: 'Dickes LAN-Kabel', sub: '+ Schaden', fn: p => { p.dmg += 0.6; } },
      { name: 'Herzcontainer', sub: '+ 1 Herz', fn: p => { p.max += 2; p.hp = Math.min(p.max, p.hp + 2); } },
      { name: 'Weitwurf', sub: '+ Reichweite', fn: p => { p.range += 0.2; } }
    ].map(it => Object.assign({ kind: 'stat', id: 'stat' }, it));
    const WEAPON_ITEMS = Object.keys(KELLER_WEAPONS).filter(k => k !== 'korken')
      .map(id => ({ kind: 'weapon', id, name: KELLER_WEAPONS[id].name, sub: KELLER_WEAPONS[id].sub }));
    const PERK_ITEMS = Object.keys(KELLER_PERKS).map(id => ({ kind: 'perk', id, name: KELLER_PERKS[id].name, sub: KELLER_PERKS[id].sub }));
    const byId = id => WEAPON_ITEMS.concat(PERK_ITEMS).find(i => i.id === id);
    // Itemraum: Stat-Items und Perks, Waffen seltener; Boss: immer eine (andere) Waffe
    function rollItem(where) {
      const cur = S && S.p ? S.p.weapon : 'korken';
      const weapons = WEAPON_ITEMS.filter(w => w.id !== cur);
      if (where === 'boss') return pick(weapons);
      if (where === 'item' && Math.random() < 0.22) return pick(weapons);
      return pick(Math.random() < 0.5 ? ITEMS : PERK_ITEMS);
    }
    const fl = floaters();
    let S, best = 0;
    const key = (x, y) => x + ',' + y;

    /* ---------- Stockwerk erzeugen ---------- */
    function genFloor(n) {
      const rooms = new Map();
      const add = (x, y, type) => { const r = { gx: x, gy: y, type, rocks: new Set(), cleared: type !== 'normal' && type !== 'boss', visited: false, seen: false, pickups: [], spawned: false }; rooms.set(key(x, y), r); return r; };
      add(0, 0, 'start');
      const nb = (x, y) => Object.values(DV).filter(d => rooms.has(key(x + d[0], y + d[1]))).length;
      let guard = 0;
      while (rooms.size < n && guard++ < 500) {
        const r = pick([...rooms.values()]), d = pick(Object.values(DV));
        const x = r.gx + d[0], y = r.gy + d[1];
        if (rooms.has(key(x, y)) || nb(x, y) > 1 || Math.abs(x) > 3 || Math.abs(y) > 2) continue;
        add(x, y, 'normal');
      }
      // Abstand vom Start: der weiteste Raum wird der Endgegner, eine Sackgasse der Itemraum
      const depth = new Map([[key(0, 0), 0]]), q = [rooms.get(key(0, 0))];
      while (q.length) { const r = q.shift(); for (const d of Object.values(DV)) { const k = key(r.gx + d[0], r.gy + d[1]); if (rooms.has(k) && !depth.has(k)) { depth.set(k, depth.get(key(r.gx, r.gy)) + 1); q.push(rooms.get(k)); } } }
      const list = [...rooms.values()].filter(r => r.type === 'normal').sort((a, b) => depth.get(key(b.gx, b.gy)) - depth.get(key(a.gx, a.gy)));
      if (list[0]) { list[0].type = 'boss'; }
      const ends = list.slice(1).filter(r => nb(r.gx, r.gy) === 1);
      const it = ends[0] || list[list.length - 1];
      if (it && it.type === 'normal') { it.type = 'item'; it.cleared = true; it.pickups.push({ x: CX, y: CY, kind: 'item', item: rollItem('item'), ped: true }); }
      // Kisten: nie in der Mittelreihe/-spalte, damit jede Tür erreichbar bleibt
      rooms.forEach(r => {
        if (r.type !== 'normal') return;
        const pat = irnd(0, 3);
        const put = (c, rr) => { if (c !== MIDC && rr !== MIDR) r.rocks.add(rr * COLS + c); };
        if (pat === 1) [[2, 1], [10, 1], [2, 5], [10, 5], [3, 1], [9, 5]].forEach(p => put(p[0], p[1]));
        if (pat === 2) for (let rr = 1; rr <= 5; rr++) { put(4, rr); put(8, rr); }
        if (pat === 3) for (let k = 0; k < 6; k++) put(irnd(1, 11), irnd(1, 5));
      });
      return rooms;
    }

    function newPlayer() { return kellerLoadout({ x: CX, y: CY, r: 7, hp: 6, max: 6, speed: 92, fire: 0.36, dmg: 1, range: 0.7, cd: 0, inv: 0, face: 'down', walk: 0, shield: 0, backupUsed: false }); }
    function reset(keepPlayer) {
      const floor = keepPlayer ? S.floor + 1 : 1;
      const bossKind = chooseBoss(floor, keepPlayer ? S.bossKind : null);
      const p = keepPlayer ? S.p : newPlayer();
      p.x = CX; p.y = CY; p.inv = 1; p.backupUsed = false; // Backup gilt pro Keller
      S = { floor, p, rooms: genFloor(api.door ? 4 : 6 + Math.min(floor, 3)), gx: 0, gy: 0, enemies: [], shots: [], mines: [], fx: [], slow: 0, bossKind, score: keepPlayer ? S.score : 0,
        door: null, hatch: null, entering: 0, over: false, overT: 0, banner: null, fade: 0, aiStuck: 0, aiLast: null, t: 0 };
      enter(0, 0, null);
    }
    const room = () => S.rooms.get(key(S.gx, S.gy));

    function enter(gx, gy, from) {
      S.gx = gx; S.gy = gy; S.shots.length = 0; S.mines.length = 0; S.enemies.length = 0; S.fade = 0.22;
      S.slow = from && S.p.perks.lag ? 1.5 * S.p.perks.lag : 0; // Lag-Schalter
      const r = room(); r.visited = true;
      Object.values(DV).forEach(d => { const o = S.rooms.get(key(gx + d[0], gy + d[1])); if (o) o.seen = true; });
      const p = S.p;
      if (from === 'left') { p.x = OX + RW - 14; p.y = CY; }
      if (from === 'right') { p.x = OX + 14; p.y = CY; }
      if (from === 'up') { p.x = CX; p.y = OY + RH - 14; }
      if (from === 'down') { p.x = CX; p.y = OY + 14; }
      if (!r.cleared && !r.spawned) spawnEnemies(r);
    }
    function makeBoss(kind) {
      const f = S.floor, base = (api.door ? 14 : 28) + f * (api.door ? 6 : 8);
      const hp = Math.round(base * KELLER_BOSSES[kind].hp);
      const e = { type: 'boss', kind, x: CX, y: OY + 50, r: 18, hp, max: hp, t: 0, cd: 2, hit: 0, vx: 0, vy: 0, tele: 0, phase: 'idle', pt: 0, splits: 0 };
      if (kind === 'router') { e.x = CX; e.y = OY + 40; e.r = 17; e.shield = true; e.phase = 'online'; e.pt = 5; e.spin = 0; }
      if (kind === 'drucker') { e.r = 16; e.phase = 'wait'; e.pt = 1.2; e.jams = 0; }
      if (kind === 'captcha') { e.r = 15; e.phase = 'summon'; e.pt = 0.6; e.shield = true; }
      if (kind === 'update') { e.r = 16; }
      return e;
    }
    function spawnMinion(x, y, scale) {
      const hp = 3 + Math.floor(S.floor / 2) + (scale > 1 ? 3 : 0);
      S.enemies.push({ type: 'bug', minion: true, scale: scale || 1, x: clamp(x, OX + 10, OX + RW - 10), y: clamp(y, OY + 10, OY + RH - 10),
        r: 7 * (scale || 1), hp, max: hp, t: Math.random() * 3, cd: 1, hit: 0, vx: 0, vy: 0 });
    }
    /* Verhalten der Endgegner; dt ist schon verlangsamt (Lag-Schalter) */
    function bossStep(e, dt, p, dx, dy, d) {
      e.tele = Math.max(0, e.tele - dt); e.pt -= dt;
      const ring = (n, speed, off) => { for (let k = 0; k < n; k++) { const a = off + k / n * Math.PI * 2; shoot(e.x, e.y, Math.cos(a) * speed, Math.sin(a) * speed, false, 1, 3); } };
      const aimed = (n, spread, speed) => kellerFan(dx / d, dy / d, n, spread).forEach(v => shoot(e.x, e.y, v.x * speed, v.y * speed, false, 1, 3));
      if (e.kind === 'megabug') {
        const sp = e.hp < e.max / 2 ? 34 : 22; move(e, dx / d * sp * dt, dy / d * sp * dt, true);
        if (e.cd <= 0.5 && !e.tele && e.cd > 0) e.tele = e.cd;
        if (e.cd <= 0) { ring(e.hp < e.max / 2 ? 10 : 8, 90, e.t); e.cd = e.hp < e.max / 2 ? 1.8 : 2.4; }
      } else if (e.kind === 'endlos') {
        move(e, dx / d * 26 * dt, dy / d * 26 * dt, true);
        if (e.cd <= 0.5 && !e.tele && e.cd > 0) e.tele = e.cd;
        if (e.cd <= 0) { aimed(3, 0.5, 100); e.cd = 2; }
        // teilt sich unter 50 % und unter 25 %
        const want = e.hp < e.max * 0.25 ? 2 : e.hp < e.max * 0.5 ? 1 : 0;
        while (e.splits < want) {
          e.splits++;
          spawnMinion(e.x - 24, e.y + 10, 1.5); spawnMinion(e.x + 24, e.y + 10, 1.5);
          S.fx.push({ x: e.x, y: e.y, r: 30, t: 0, life: 0.4, color: C.magenta });
          fl.add(e.x, e.y - 22, 'fork()', C.magenta);
        }
      } else if (e.kind === 'router') {
        // stationär; online = Schild + Paket-Spiralen, dann Ansage, dann Neustart (verwundbar)
        if (e.phase === 'online') {
          e.shield = true; e.spin += dt * 2.4;
          if (e.cd <= 0) { for (let k = 0; k < 2; k++) { const a = e.spin + k * Math.PI; shoot(e.x, e.y, Math.cos(a) * 75, Math.sin(a) * 75, false, 1, 3.5); } e.cd = 0.16; }
          if (e.pt <= 0) { e.phase = 'warn'; e.pt = 1; e.tele = 1; }
        } else if (e.phase === 'warn') {
          if (e.pt <= 0) { e.phase = 'reboot'; e.pt = 3; e.shield = false; fl.add(e.x, e.y - 24, 'NEUSTART', C.cyan); }
        } else if (e.pt <= 0) { e.phase = 'online'; e.pt = 5; e.cd = 0.5; }
      } else if (e.kind === 'drucker') {
        // Sturmlauf in gerader Linie mit Warnlinie, hinterlässt Papierstau
        if (e.phase === 'wait') { move(e, dx / d * 14 * dt, dy / d * 14 * dt, true); if (e.pt <= 0) { e.phase = 'aim'; e.pt = 0.9; e.tele = 0.9; e.dir = { x: dx / d, y: dy / d }; } }
        else if (e.phase === 'aim') { if (e.pt <= 0) { e.phase = 'dash'; e.pt = 1.3; e.lastJam = { x: e.x, y: e.y }; } }
        else {
          const ox = e.x, oy = e.y;
          move(e, e.dir.x * 250 * dt, e.dir.y * 250 * dt, false);
          const stuck = Math.hypot(e.x - ox, e.y - oy) < 250 * dt * 0.3;
          if (dist(e.x, e.y, e.lastJam.x, e.lastJam.y) > 64 && e.jams < 6) { e.lastJam = { x: e.x, y: e.y }; jam(e.x, e.y) && e.jams++; }
          if (stuck || e.pt <= 0) { e.phase = 'wait'; e.pt = e.hp < e.max / 2 ? 0.8 : 1.4; ring(6, 80, e.t); }
        }
      } else if (e.kind === 'captcha') {
        // nur verwundbar, wenn keine Beschwörungen mehr da sind (und kurz danach)
        const minions = S.enemies.filter(m => m.minion && m.hp > 0).length;
        if (e.phase === 'summon') {
          e.shield = true;
          if (e.pt <= 0) { const n = e.hp < e.max / 2 ? 3 : 2; for (let k = 0; k < n; k++) spawnMinion(e.x + (k - (n - 1) / 2) * 30, e.y + 26, 1); e.phase = 'guard'; }
        } else if (e.phase === 'guard') {
          if (!minions) { e.phase = 'open'; e.pt = 3; e.shield = false; fl.add(e.x, e.y - 22, 'ICH BIN KEIN ROBOTER', C.cyan); }
          else if (e.cd <= 0) { aimed(1, 0, 95); e.cd = 2.2; }
        } else if (e.phase === 'open') {
          if (e.pt <= 0.6 && !e.tele) e.tele = 0.6;
          if (e.pt <= 0) { teleport(e); e.phase = 'summon'; e.pt = 0.6; e.shield = true; }
        }
      } else if (e.kind === 'update') {
        // je weniger Leben, desto schneller und aggressiver
        const rage = 1 - e.hp / e.max, sp = 20 + rage * 40;
        move(e, dx / d * sp * dt, dy / d * sp * dt, true);
        if (e.cd <= 0.45 && !e.tele && e.cd > 0) e.tele = e.cd;
        if (e.cd <= 0) { ring(6 + Math.round(rage * 6), 80 + rage * 40, e.t * 1.7); if (rage > 0.5) aimed(3, 0.4, 110); e.cd = 2.4 - rage * 1.2; }
      }
    }
    function teleport(e) {
      for (let k = 0; k < 20; k++) {
        const x = OX + 40 + Math.random() * (RW - 80), y = OY + 30 + Math.random() * (RH - 60);
        if (dist(x, y, S.p.x, S.p.y) > 90) { S.fx.push({ x: e.x, y: e.y, r: 20, t: 0, life: 0.3, color: C.cyan }); e.x = x; e.y = y; return; }
      }
    }
    /* Papierstau: eine Kiste mehr im Raum (nie in der Mittelreihe/-spalte, nie auf der Figur) */
    function jam(x, y) {
      const c = Math.floor((x - OX) / TW), rr = Math.floor((y - OY) / TH);
      if (c < 0 || rr < 0 || c >= COLS || rr >= ROWS || c === MIDC || rr === MIDR) return false;
      const pt = tileOf(S.p.x, S.p.y);
      if (pt.c === c && pt.r === rr) return false;
      room().rocks.add(rr * COLS + c); S.fx.push({ x, y, r: 14, t: 0, life: 0.3, color: C.paper });
      return true;
    }
    function freeTile(c, rr) { return c >= 0 && rr >= 0 && c < COLS && rr < ROWS && !room().rocks.has(rr * COLS + c); }
    function spawnEnemies(r) {
      r.spawned = true;
      const p = S.p, f = S.floor;
      if (r.type === 'boss') {
        S.enemies.push(makeBoss(S.bossKind || 'megabug'));
        const b = KELLER_BOSSES[S.bossKind || 'megabug'];
        S.banner = { title: b.name, sub: b.sub, t: 0 };
        return;
      }
      const n = irnd(2, 3) + Math.min(f, 3);
      for (let k = 0; k < n; k++) {
        let c, rr, g = 0;
        do { c = irnd(0, COLS - 1); rr = irnd(0, ROWS - 1); g++; } while ((!freeTile(c, rr) || dist(OX + c * TW + 16, OY + rr * TH + 14, p.x, p.y) < 110) && g < 80);
        const type = pick(['bug', 'bug', 'geist', 'spucker']);
        const hp = { bug: 3, geist: 2, spucker: 4 }[type] + Math.floor(f / 2);
        S.enemies.push({ type, x: OX + c * TW + 16, y: OY + rr * TH + 14, r: type === 'spucker' ? 9 : 7, hp, max: hp, t: Math.random() * 3, cd: rnd(1, 2.4), hit: 0, vx: 0, vy: 0 });
      }
    }

    /* ---------- Bewegung mit Kisten und Wänden ---------- */
    function blocked(x, y, r, fly) {
      if (fly) return false;
      const rocks = room().rocks;
      const c0 = Math.floor((x - r - OX) / TW), c1 = Math.floor((x + r - OX) / TW), r0 = Math.floor((y - r - OY) / TH), r1 = Math.floor((y + r - OY) / TH);
      for (let rr = r0; rr <= r1; rr++) for (let c = c0; c <= c1; c++) if (c >= 0 && rr >= 0 && c < COLS && rr < ROWS && rocks.has(rr * COLS + c)) return true;
      return false;
    }
    function move(e, dx, dy, fly, doors) {
      const r = e.r;
      const inGapX = x => x - r >= GAP.up[0] - 1 && x + r <= GAP.up[1] + 1, inGapY = y => y - r >= GAP.left[0] - 1 && y + r <= GAP.left[1] + 1;
      let nx = e.x + dx;
      const minX = doors && doors.left && inGapY(e.y) ? OX - 30 : OX + r, maxX = doors && doors.right && inGapY(e.y) ? OX + RW + 30 : OX + RW - r;
      nx = clamp(nx, minX, maxX);
      if (!blocked(nx, e.y, r, fly)) e.x = nx;
      let ny = e.y + dy;
      const minY = doors && doors.up && inGapX(e.x) ? OY - 30 : OY + r, maxY = doors && doors.down && inGapX(e.x) ? OY + RH + 30 : OY + RH - r;
      ny = clamp(ny, minY, maxY);
      if (!blocked(e.x, ny, r, fly)) e.y = ny;
    }
    function openDoors() {
      const r = room(), o = {};
      if (!r.cleared) return o;
      for (const d in DV) o[d] = S.rooms.has(key(S.gx + DV[d][0], S.gy + DV[d][1]));
      return o;
    }

    function shoot(x, y, vx, vy, friendly, dmg, life) { S.shots.push({ x, y, vx, vy, friendly, dmg: dmg || 1, life: life || 2 }); }
    function hurtPlayer() {
      const p = S.p;
      if (p.inv > 0 || S.over) return;
      p.hp -= 1; p.inv = 1; S.fx.push({ x: p.x, y: p.y, r: 14, t: 0, life: 0.35, color: C.magenta });
      if (p.perks.firewall) { p.shield = 0.6 * p.perks.firewall; p.inv += p.shield; }
      if (p.hp <= 0 && p.perks.backup && !p.backupUsed) {
        p.backupUsed = true; p.hp = 2; p.inv = 2;
        S.banner = { title: 'Backup eingespielt', sub: '> stand von vor fünf minuten. glück gehabt.', t: 0 };
        return;
      }
      if (p.hp <= 0) { S.over = true; S.overT = 0; if (api.runEnd) api.runEnd(S.score); }
    }
    function killEnemy(e) {
      S.score += e.type === 'boss' ? 100 : 10; api.addScore(e.type === 'boss' ? 100 : 10);
      fl.add(e.x, e.y - 8, e.type === 'boss' ? '+100' : '+10');
      S.fx.push({ x: e.x, y: e.y, r: e.r + 10, t: 0, life: 0.4, color: C.malz });
      if (e.type !== 'boss' && Math.random() < 0.14) room().pickups.push({ x: e.x, y: e.y, kind: 'herz' });
    }
    function roomCleared() {
      const r = room(); r.cleared = true;
      S.score += 5; api.addScore(5);
      if (r.type === 'boss') {
        S.banner = { title: 'Bug gefixt!', sub: '> mega_bug.exe wurde beendet', t: 0 };
        r.pickups.push({ x: CX - 40, y: CY, kind: 'herz' });
        if (api.door) S.door = { x: CX - 8, y: CY - 20 }; else S.hatch = { x: CX + 30, y: CY - 10 };
        r.pickups.push({ x: CX + 40, y: CY, kind: 'item', item: rollItem('boss') }); // Bossbelohnung: Waffe
      } else if (Math.random() < 0.25) r.pickups.push({ x: CX, y: CY, kind: 'herz' });
      else if (Math.random() < 0.08) r.pickups.push({ x: CX, y: CY, kind: 'item', item: rollItem('drop') });
    }

    /* ---------- Waffen ---------- */
    const critDmg = base => { const c = Math.random() < 0.1 * (S.p.perks.rgb || 0); return { dmg: c ? base * 2 : base, crit: c }; };
    function damage(e, dmg) {
      if (e.shield) { e.hit = 0.06; if (!e.pling || e.pling < S.t) { S.fx.push({ x: e.x, y: e.y, r: e.r + 6, t: 0, life: 0.2, color: C.cyan }); e.pling = S.t + 0.25; } return; }
      e.hp -= dmg; e.hit = 0.12;
    }
    function explode(x, y, radius, dmg) {
      S.enemies.forEach(e => { if (dist(x, y, e.x, e.y) < radius + e.r) damage(e, dmg); });
      S.fx.push({ x, y, r: radius, t: 0, life: 0.35, color: C.malz });
    }
    // feuert die aktive Waffe in Richtung (dx,dy); tx/ty = Zielpunkt (Maus) für die Granate
    function fire(dx, dy, mx, my, tx, ty) {
      const p = S.p, l = Math.hypot(dx, dy) || 1, ux = dx / l, uy = dy / l, w = p.weapon;
      const extra = Math.random() < 0.15 * (p.perks.doppelklick || 0);
      const glow = !!p.perks.rgb;
      if (w === 'peitsche') {
        p.cd = p.fire * 1.3;
        const reach = 38 + p.range * 10;
        S.enemies.forEach(e => {
          const ex = e.x - p.x, ey = e.y - p.y, d = Math.hypot(ex, ey);
          if (d < reach + e.r && (ex * ux + ey * uy) / (d || 1) > 0.45) { damage(e, critDmg(p.dmg * 2.2).dmg); move(e, ex / (d || 1) * 8, ey / (d || 1) * 8, e.type === 'geist'); }
        });
        S.fx.push({ x: p.x + ux * 18, y: p.y + uy * 18, r: reach * 0.6, t: 0, life: 0.2, color: C.cyan, arc: Math.atan2(uy, ux) });
        return;
      }
      if (w === 'mine') {
        p.cd = p.fire * 1.8;
        if (S.mines.length >= 4) S.mines.shift();
        S.mines.push({ x: p.x, y: p.y + 4, arm: 0.4, dmg: p.dmg * 3 });
        return;
      }
      if (w === 'granate') {
        p.cd = p.fire * 2;
        const range = 90 + p.range * 40;
        let gx = tx, gy = ty;
        if (gx == null) {
          // ohne Mauszeiger (Tasten, Touch, Autopilot): auf den nächsten Gegner in Wurfrichtung
          let bd = range;
          S.enemies.forEach(e => { const ex = e.x - p.x, ey = e.y - p.y, d = Math.hypot(ex, ey); if (d < bd && (ex * ux + ey * uy) / (d || 1) > 0.8) bd = d; });
          gx = p.x + ux * bd; gy = p.y + uy * bd;
        } else if (Math.hypot(gx - p.x, gy - p.y) > range) { gx = p.x + ux * range; gy = p.y + uy * range; }
        S.shots.push({ x: p.x, y: p.y, sx: p.x, sy: p.y, tx: gx, ty: gy, t: 0, dur: 0.6, vx: 0, vy: 0, friendly: true, grenade: true, dmg: p.dmg * 2.5, life: 1 });
        return;
      }
      const dirs = w === 'konfetti' ? kellerFan(ux, uy, 5, 0.7) : [{ x: ux, y: uy }];
      const speed = w === 'laser' ? 380 : 210;
      const base = w === 'konfetti' ? p.dmg * 0.6 : w === 'laser' ? p.dmg * 0.8 : p.dmg;
      const life = w === 'konfetti' ? p.range * 0.6 : w === 'laser' ? p.range * 0.9 : w === 'bumerang' ? 1.6 : p.range;
      p.cd = p.fire * (w === 'konfetti' ? 1.4 : w === 'laser' ? 0.6 : w === 'bumerang' ? 1.2 : 1);
      const shots = extra ? 2 : 1;
      for (let n = 0; n < shots; n++) dirs.forEach(d => {
        const c = critDmg(base), off = n ? 5 : 0;
        S.shots.push({ x: p.x - d.y * off, y: p.y - 2 + d.x * off, vx: d.x * speed + mx * 25, vy: d.y * speed + my * 25, friendly: true,
          dmg: c.dmg, crit: c.crit, glow, life, pierce: w === 'laser', boomerang: w === 'bumerang', t: 0, hitSet: new Set() });
      });
    }

    /* ---------- Autopilot ---------- */
    function tileOf(x, y) { return { c: clamp(Math.floor((x - OX) / TW), 0, COLS - 1), r: clamp(Math.floor((y - OY) / TH), 0, ROWS - 1) }; }
    function clearLine(x0, y0, x1, y1) {
      const n = Math.ceil(dist(x0, y0, x1, y1) / 8);
      for (let k = 1; k < n; k++) if (blocked(lerp(x0, x1, k / n), lerp(y0, y1, k / n), 2, false)) return false;
      return true;
    }
    function pathStep(tx, ty, fx, fy) {
      // Breitensuche über die Kacheln, liefert den nächsten Zwischenpunkt
      const a = tileOf(fx == null ? S.p.x : fx, fy == null ? S.p.y : fy), b = tileOf(tx, ty);
      if (a.c === b.c && a.r === b.r) return { x: tx, y: ty };
      const prev = new Map([[a.r * COLS + a.c, -1]]), q = [a.r * COLS + a.c], goal = b.r * COLS + b.c;
      while (q.length) {
        const cur = q.shift();
        if (cur === goal) break;
        const c = cur % COLS, rr = (cur - c) / COLS;
        for (const d of Object.values(DV)) {
          const nc = c + d[0], nr = rr + d[1], k = nr * COLS + nc;
          if (!freeTile(nc, nr) || prev.has(k)) continue;
          prev.set(k, cur); q.push(k);
        }
      }
      if (!prev.has(goal)) return { x: tx, y: ty };
      let cur = goal;
      while (prev.get(cur) !== a.r * COLS + a.c && prev.get(cur) !== -1) cur = prev.get(cur);
      const c = cur % COLS, rr = (cur - c) / COLS;
      return { x: OX + c * TW + TW / 2, y: OY + rr * TH + TH / 2 };
    }
    function nextRoomDir() {
      // Weg durchs Stockwerk zum nächsten unbesuchten Raum (Endgegner zuletzt)
      const start = key(S.gx, S.gy), prev = new Map([[start, null]]), q = [[S.gx, S.gy]];
      let goal = null, bossGoal = null;
      while (q.length) {
        const [x, y] = q.shift(), r = S.rooms.get(key(x, y));
        if (!r.visited) { if (r.type === 'boss') { if (!bossGoal) bossGoal = key(x, y); } else { goal = key(x, y); break; } }
        if (r.type === 'boss' && key(x, y) !== start) continue;
        for (const d in DV) { const nx = x + DV[d][0], ny = y + DV[d][1], k = key(nx, ny); if (S.rooms.has(k) && !prev.has(k)) { prev.set(k, [key(x, y), d]); q.push([nx, ny]); } }
      }
      goal = goal || bossGoal;
      if (!goal) return null;
      let k = goal, d = null;
      while (prev.get(k) && prev.get(k)[0] !== start) k = prev.get(k)[0];
      d = prev.get(k) && prev.get(k)[1];
      return d;
    }
    function aiControl() {
      const p = S.p, r = room(), ctl = { mx: 0, my: 0, sx: 0, sy: 0 };
      let tx = null, ty = null;
      const foes = S.enemies;
      if (foes.length) {
        let tg = null, bd = 1e9;
        foes.forEach(e => { const d = dist(e.x, e.y, p.x, p.y); if (d < bd) { bd = d; tg = e; } });
        const dx = tg.x - p.x, dy = tg.y - p.y;
        // auf eine Achse mit dem Gegner gehen, Abstand halten, freie Schusslinie
        const want = tg.type === 'boss' ? 95 : 70;
        let bestC = null, bs = 1e9;
        for (const d of Object.values(DV)) for (const w of [want, want * 0.65]) {
          const cx = tg.x + d[0] * w, cy = tg.y + d[1] * w;
          if (cx < OX + 10 || cx > OX + RW - 10 || cy < OY + 10 || cy > OY + RH - 10) continue;
          const tt = tileOf(cx, cy); if (!freeTile(tt.c, tt.r) || !clearLine(cx, cy, tg.x, tg.y)) continue;
          const sc = dist(cx, cy, p.x, p.y) + (w < want ? 25 : 0);
          if (sc < bs) { bs = sc; bestC = { x: cx, y: cy }; }
        }
        if (bestC) { tx = bestC.x; ty = bestC.y; } else { tx = tg.x; ty = tg.y; }
        const ok = clearLine(p.x, p.y, tg.x, tg.y);
        if (ok && Math.abs(dy) < 12 && Math.abs(dx) < 200) ctl.sx = Math.sign(dx);
        else if (ok && Math.abs(dx) < 12 && Math.abs(dy) < 200) ctl.sy = Math.sign(dy);
      } else {
        const want = r.pickups.find(k => k.kind === 'item' || p.hp < p.max);
        if (want) { tx = want.x; ty = want.y; }
        else if (S.door) { tx = S.door.x + 8; ty = S.door.y + 18; }
        else if (S.hatch) { tx = S.hatch.x + 12; ty = S.hatch.y + 10; }
        else {
          const d = nextRoomDir();
          if (d === 'left') { tx = OX - 20; ty = CY; } if (d === 'right') { tx = OX + RW + 20; ty = CY; }
          if (d === 'up') { tx = CX; ty = OY - 20; } if (d === 'down') { tx = CX; ty = OY + RH + 20; }
        }
      }
      if (tx != null) {
        const inside = tx > OX && tx < OX + RW && ty > OY && ty < OY + RH;
        const tgt = inside ? pathStep(tx, ty) : (() => {
          const pt = tileOf(p.x, p.y), door = tileOf(clamp(tx, OX, OX + RW - 1), clamp(ty, OY, OY + RH - 1));
          return (pt.c === door.c && pt.r === door.r) ? { x: tx, y: ty } : pathStep(OX + door.c * TW + TW / 2, OY + door.r * TH + TH / 2);
        })();
        const dx = tgt.x - p.x, dy = tgt.y - p.y, l = Math.hypot(dx, dy);
        if (l > 3) { ctl.mx = dx / l; ctl.my = dy / l; }
      }
      // ausweichen: Gegner zu nah, Geschosse im Anflug
      let ax = 0, ay = 0;
      foes.forEach(e => { const d = dist(e.x, e.y, p.x, p.y); if (d < 34 + e.r) { ax += (p.x - e.x) / d * 1.4; ay += (p.y - e.y) / d * 1.4; } });
      S.shots.forEach(s => {
        if (s.friendly) return;
        const d = dist(s.x, s.y, p.x, p.y); if (d > 50) return;
        const toward = (p.x - s.x) * s.vx + (p.y - s.y) * s.vy; if (toward <= 0) return;
        const sl = Math.hypot(s.vx, s.vy), nx = -s.vy / sl, ny = s.vx / sl, side = Math.sign((p.x - s.x) * nx + (p.y - s.y) * ny) || 1;
        ax += nx * side * 1.6; ay += ny * side * 1.6;
      });
      ctl.mx += ax; ctl.my += ay;
      return ctl;
    }

    reset();

    return {
      state: () => S,
      // für Tests und die Konsole
      give(id) { const it = byId(id); if (it) { const r = kellerApply(S.p, it); return r.ok; } return false; },
      hurt() { hurtPlayer(); },
      damage(e, d) { damage(e, d); },
      spawnBoss(kind) { S.enemies.length = 0; room().cleared = false; room().spawned = true; const b = makeBoss(kind); S.enemies.push(b); return b; },
      update(dt, inp) {
        const auto = api.isAuto(), p = S.p;
        S.t += dt; fl.update(dt); S.fade = Math.max(0, S.fade - dt);
        S.fx = S.fx.filter(f => (f.t += dt) < f.life);
        if (S.banner && (S.banner.t += dt) > 2.4) S.banner = null;
        if (S.entering) { S.entering += dt; if (S.entering > 0.5) { S.entering = 0; api.enterDoor(); } return; }
        if (S.over) {
          S.overT += dt;
          if ((auto && S.overT > 1.8) || (!auto && S.overT > 0.5 && (wasPressed(inp, 'action') || inp.taps.length || inp.pointer.down))) reset();
          return;
        }
        // Steuerung
        lastPointer = inp.pointer;
        let ctl;
        if (auto) ctl = aiControl();
        else {
          const h = inp.held;
          ctl = { mx: (h.has('KeyD') ? 1 : 0) - (h.has('KeyA') ? 1 : 0), my: (h.has('KeyS') ? 1 : 0) - (h.has('KeyW') ? 1 : 0),
            sx: (h.has('ArrowRight') ? 1 : 0) - (h.has('ArrowLeft') ? 1 : 0), sy: (h.has('ArrowDown') ? 1 : 0) - (h.has('ArrowUp') ? 1 : 0) };
          if (ctl.sx && ctl.sy) ctl.sy = 0;
          const mouse = inp.pointer.type === 'mouse';
          if (mouse) {
            // Maus: nur zielen, Linksklick (gedrückt halten) = Dauerfeuer; bewegt die Figur nie
            const aim = mouseAim(p, inp.pointer);
            if (aim && inp.pointer.down) { ctl.sx = aim.x; ctl.sy = aim.y; ctl.tx = inp.pointer.x; ctl.ty = inp.pointer.y; }
          } else if (inp.pointer.down) {
            const dx = inp.pointer.x - p.x, dy = inp.pointer.y - p.y, l = Math.hypot(dx, dy);
            if (l > 8) { ctl.mx = dx / l; ctl.my = dy / l; }
            // Touch zielt selbst: nächster Gegner, frei in alle Richtungen
            let tg = null, bd = 1e9; S.enemies.forEach(e => { const d = dist(e.x, e.y, p.x, p.y); if (d < bd) { bd = d; tg = e; } });
            if (tg) { const ex = tg.x - p.x, ey = tg.y - p.y, el = Math.hypot(ex, ey) || 1; ctl.sx = ex / el; ctl.sy = ey / el; }
          }
        }
        const ml = Math.hypot(ctl.mx, ctl.my);
        if (ml > 0.05) {
          const k = Math.min(1, ml) / ml;
          move(p, ctl.mx * k * p.speed * dt, ctl.my * k * p.speed * dt, false, openDoors());
          p.walk += dt;
          if (!ctl.sx && !ctl.sy) p.face = Math.abs(ctl.mx) > Math.abs(ctl.my) ? (ctl.mx > 0 ? 'right' : 'left') : (ctl.my > 0 ? 'down' : 'up');
        }
        p.cd -= dt; p.inv = Math.max(0, p.inv - dt);
        p.shield = Math.max(0, (p.shield || 0) - dt);
        if ((ctl.sx || ctl.sy) && p.cd <= 0) {
          fire(ctl.sx, ctl.sy, ctl.mx, ctl.my, ctl.tx, ctl.ty);
          p.face = Math.abs(ctl.sx) > Math.abs(ctl.sy) ? (ctl.sx > 0 ? 'right' : 'left') : (ctl.sy > 0 ? 'down' : 'up');
        }
        // Raumwechsel durch offene Türen
        const dirOut = p.x < OX - 6 ? 'left' : p.x > OX + RW + 6 ? 'right' : p.y < OY - 6 ? 'up' : p.y > OY + RH + 6 ? 'down' : null;
        if (dirOut) { enter(S.gx + DV[dirOut][0], S.gy + DV[dirOut][1], dirOut); return; }

        // Gegner (Lag-Schalter: kurz langsamer nach dem Raumwechsel)
        S.slow = Math.max(0, S.slow - dt);
        const edt = S.slow > 0 ? dt * 0.4 : dt;
        S.enemies.forEach(e => {
          const dt = edt;
          e.t += dt; e.hit = Math.max(0, e.hit - dt); e.cd -= dt;
          const dx = p.x - e.x, dy = p.y - e.y, d = Math.hypot(dx, dy) || 1;
          if (e.type === 'bug') {
            // Bugs laufen um Kisten herum
            const sp = 34 + S.floor * 4, wp = clearLine(e.x, e.y, p.x, p.y) ? p : pathStep(p.x, p.y, e.x, e.y);
            const wx = wp.x - e.x, wy = wp.y - e.y, wl = Math.hypot(wx, wy) || 1;
            move(e, wx / wl * sp * dt, wy / wl * sp * dt);
          }
          if (e.type === 'geist') { const sp = 28, w = Math.sin(e.t * 3) * 0.8; move(e, (dx / d - dy / d * w) * sp * dt, (dy / d + dx / d * w) * sp * dt, true); }
          if (e.type === 'spucker' && e.cd <= 0) { shoot(e.x, e.y, dx / d * 105, dy / d * 105, false); e.cd = 2.2; }
          if (e.type === 'boss') bossStep(e, dt, p, dx, dy, d);
          if (d < e.r + p.r - 1) hurtPlayer();
        });
        // Geschosse
        for (let i = S.shots.length - 1; i >= 0; i--) {
          const s = S.shots[i];
          if (s.grenade) {
            // Sauerteig-Granate: Bogenwurf zum Zielpunkt, fliegt über Kisten
            s.t += dt; const k = Math.min(1, s.t / s.dur);
            s.x = lerp(s.sx, s.tx, k); s.y = lerp(s.sy, s.ty, k); s.z = Math.sin(k * Math.PI) * 22;
            if (k >= 1) { explode(s.x, s.y, 32, s.dmg); S.shots.splice(i, 1); }
            continue;
          }
          if (s.boomerang) {
            // Ping-Bumerang: nach 0,45 s zurück zur Figur, trifft auf dem Rückweg erneut
            s.t += dt;
            if (s.t > 0.45 && !s.back) { s.back = true; s.hitSet.clear(); }
            if (s.back) { const bx = p.x - s.x, by = p.y - s.y, bl = Math.hypot(bx, by) || 1; s.vx = bx / bl * 230; s.vy = by / bl * 230; if (bl < 8) { S.shots.splice(i, 1); continue; } }
          }
          s.x += s.vx * dt; s.y += s.vy * dt; s.life -= dt;
          let gone = s.life <= 0 || (!s.boomerang && (s.x < OX - 4 || s.x > OX + RW + 4 || s.y < OY - 4 || s.y > OY + RH + 4 || blocked(s.x, s.y, 2, false)));
          if (!gone && s.friendly) {
            for (const e of S.enemies) if (dist(s.x, s.y, e.x, e.y) < e.r + 3) {
              if (s.hitSet && s.hitSet.has(e)) continue;
              damage(e, s.dmg);
              if (s.pierce || s.boomerang) s.hitSet.add(e); else gone = true;
              const l = Math.hypot(s.vx, s.vy) || 1; if (e.type !== 'boss' && e.type !== 'spucker') move(e, s.vx / l * 5, s.vy / l * 5, e.type === 'geist');
              if (!s.pierce && !s.boomerang) break;
            }
          } else if (!gone && dist(s.x, s.y, p.x, p.y) < p.r + 2) { hurtPlayer(); gone = true; }
          if (gone) { if (s.life > 0) S.fx.push({ x: s.x, y: s.y, r: 5, t: 0, life: 0.18, color: s.friendly ? C.malz : C.magenta }); S.shots.splice(i, 1); }
        }
        // USB-Minen: scharf nach 0,4 s, gehen hoch, sobald ein Gegner drankommt
        for (let i = S.mines.length - 1; i >= 0; i--) {
          const m = S.mines[i]; m.arm -= dt;
          if (m.arm <= 0 && S.enemies.some(e => dist(m.x, m.y, e.x, e.y) < e.r + 10)) { explode(m.x, m.y, 30, m.dmg); S.mines.splice(i, 1); }
        }
        const before = S.enemies.length;
        S.enemies = S.enemies.filter(e => { if (e.hp > 0) return true; killEnemy(e); return false; });
        if (before && !S.enemies.length && !room().cleared) roomCleared();
        // Pickups
        const r = room();
        for (let i = r.pickups.length - 1; i >= 0; i--) {
          const k = r.pickups[i];
          if (p.perks.magnet && !k.ped) {
            const d = dist(k.x, k.y, p.x, p.y);
            if (d < 60 * p.perks.magnet && d > 1 && !(k.kind === 'herz' && p.hp >= p.max)) { k.x += (p.x - k.x) / d * 70 * dt; k.y += (p.y - k.y) / d * 70 * dt; }
          }
          if (dist(k.x, k.y, p.x, p.y) > p.r + 8) continue;
          if (k.kind === 'herz') { if (p.hp >= p.max) continue; p.hp = Math.min(p.max, p.hp + 2); fl.add(k.x, k.y - 6, '♥', C.magenta); }
          if (k.kind === 'item') {
            const res = kellerApply(p, k.item);
            S.banner = { title: k.item.name, sub: res.ok ? k.item.sub : res.msg, t: 0 };
            S.score += 25; api.addScore(25);
          }
          r.pickups.splice(i, 1);
        }
        if (S.door && dist(p.x, p.y, S.door.x + 8, S.door.y + 18) < 14) { S.entering = 0.001; return; }
        if (S.hatch && dist(p.x, p.y, S.hatch.x + 12, S.hatch.y + 10) < 13) { best = Math.max(best, S.score); reset(true); S.banner = { title: 'Keller ' + S.floor, sub: '> noch tiefer. das WLAN wird schwächer.', t: 0 }; }
        if (S.score > best) best = S.score;
      },
      draw(g, t) {
        const p = S.p, r = room();
        g.fillStyle = C.void; g.fillRect(0, 0, W, H);
        // HUD: Herzen, Keller, Punkte, Minikarte
        for (let k = 0; k < p.max / 2; k++) {
          const x = 24 + k * 17, y = 14, v = p.hp - k * 2;
          drawHeart(g, x, y, 2, C.lineStrong);
          if (v >= 2) drawHeart(g, x, y, 2, C.magenta);
          else if (v === 1) { g.save(); g.beginPath(); g.rect(x, y, 7, 12); g.clip(); drawHeart(g, x, y, 2, C.magenta); g.restore(); }
        }
        hud(g, 'Keller', String(S.floor), 140, 14, C.cyan);
        hud(g, 'Punkte', pad(S.score, 5), 196, 14, C.malz);
        hud(g, 'Rekord', pad(best, 5), 266, 14, C.inkSoft);
        // Waffe
        drawIcon5(g, KELLER_ICONS[p.weapon] || KELLER_ICONS.korken, 330, 15, 2, p.weapon === 'korken' ? C.inkSoft : C.malz);
        text(g, 'WAFFE', 344, 14, { size: 7, color: C.inkMuted, ls: 0.6 });
        text(g, KELLER_WEAPONS[p.weapon].short, 344, 25, { size: 8, color: p.weapon === 'korken' ? C.ink : C.malz });
        // Perks unten rechts: Symbol + Anzahl
        let px = W - 14;
        Object.keys(p.perks).slice().reverse().forEach(id => {
          const n = p.perks[id]; if (!n) return;
          if (n > 1) { text(g, '×' + n, px, H - 1, { size: 7, color: C.cyan, align: 'right' }); px -= 12; }
          drawIcon5(g, KELLER_ICONS[id], px - 8, H - 8.5, 1.6, id === 'backup' && p.backupUsed ? C.lineStrong : C.cyan);
          px -= 14;
        });
        S.rooms.forEach(o => {
          if (!o.seen && !o.visited) return;
          const mx = 410 + o.gx * 11, my = 21 + o.gy * 6;
          g.fillStyle = o.gx === S.gx && o.gy === S.gy ? C.magenta : o.visited ? C.inkMuted : C.line;
          g.fillRect(mx - 4, my - 2, 9, 4);
          if (o.type === 'boss' && o.seen) { g.fillStyle = C.hot; g.fillRect(mx - 1, my - 1, 3, 2); }
          if (o.type === 'item' && o.seen) { g.fillStyle = C.malz; g.fillRect(mx - 1, my - 1, 3, 2); }
        });
        // Raum: Wand, Boden mit Punktraster
        rrect(g, OX - 14, OY - 14, RW + 28, RH + 28, 12); g.fillStyle = C.line; g.fill();
        g.strokeStyle = r.type === 'boss' ? C.hot : C.lineStrong; g.lineWidth = 2; g.stroke();
        g.fillStyle = C.panel; g.fillRect(OX, OY, RW, RH);
        g.fillStyle = C.line;
        for (let y = 0; y < ROWS; y++) for (let x = 0; x < COLS; x++) { g.beginPath(); g.arc(OX + x * TW + 16, OY + y * TH + 14, 1.2, 0, 7); g.fill(); }
        // Türen
        const open = r.cleared;
        for (const d in DV) {
          const o = S.rooms.get(key(S.gx + DV[d][0], S.gy + DV[d][1])); if (!o) continue;
          const hor = d === 'up' || d === 'down';
          const x = hor ? GAP.up[0] : d === 'left' ? OX - 14 : OX + RW, y = hor ? (d === 'up' ? OY - 14 : OY + RH) : GAP.left[0];
          const w = hor ? TW : 14, h = hor ? 14 : TH;
          const frame = o.type === 'boss' ? C.hot : o.type === 'item' ? C.malz : C.inkMuted;
          g.fillStyle = C.void; g.fillRect(x, y, w, h);
          g.strokeStyle = frame; g.lineWidth = 2; g.strokeRect(x + 1, y + 1, w - 2, h - 2);
          if (!open) { g.fillStyle = C.magenta; for (let k = 0; k < 3; k++) { if (hor) g.fillRect(x + 6 + k * 9, y + 2, 3, h - 4); else g.fillRect(x + 2, y + 5 + k * 8, w - 4, 3); } }
        }
        // Kisten
        r.rocks.forEach(i => {
          const c = i % COLS, rr = (i - c) / COLS, x = OX + c * TW + 2, y = OY + rr * TH + 2;
          rrect(g, x, y, TW - 4, TH - 4, 4); g.fillStyle = C.lineStrong; g.fill();
          g.strokeStyle = C.line; g.lineWidth = 1.5; g.beginPath(); g.moveTo(x + 4, y + 4); g.lineTo(x + TW - 8, y + TH - 8); g.moveTo(x + TW - 8, y + 4); g.lineTo(x + 4, y + TH - 8); g.stroke();
          g.strokeStyle = C.inkMuted; g.lineWidth = 1; g.strokeRect(x + 0.5, y + 0.5, TW - 5, TH - 5);
        });
        // Pickups
        r.pickups.forEach(k => {
          const bob = Math.sin(t * 4 + k.x) * 1.5;
          if (k.kind === 'herz') drawHeart(g, k.x - 7, k.y - 6 + bob, 2, C.magenta);
          else {
            rrect(g, k.x - 12, k.y + 4, 24, 10, 3); g.fillStyle = C.paper; g.fill();
            g.save(); g.shadowColor = C.malz; g.shadowBlur = 12;
            if (k.item.kind === 'stat') drawMug(g, k.x - 8, k.y - 16 + bob, 0.58);
            else {
              // Waffe: Papierkarte mit Pixelbild in hot · Perk: Chip mit Beinchen in cyan
              const weapon = k.item.kind === 'weapon';
              rrect(g, k.x - 9, k.y - 15 + bob, 18, 18, 3); g.fillStyle = weapon ? C.paper : C.panel; g.fill();
              g.shadowBlur = 0; g.strokeStyle = weapon ? C.hot : C.cyan; g.lineWidth = 1.5; g.stroke();
              if (!weapon) { g.fillStyle = C.cyan; for (let q = 0; q < 3; q++) { g.fillRect(k.x - 12, k.y - 11 + q * 5 + bob, 3, 1.5); g.fillRect(k.x + 9, k.y - 11 + q * 5 + bob, 3, 1.5); } }
              drawIcon5(g, KELLER_ICONS[k.item.id], k.x - 5, k.y - 11 + bob, 2, weapon ? C.hot : C.cyan);
            }
            g.restore();
            text(g, k.item.name.toUpperCase(), k.x, k.y + 26, { size: 7, color: C.malz, align: 'center', ls: 0.5 });
          }
        });
        if (S.door) drawDoor(g, S.door.x, S.door.y, 16, 26, t, S.entering ? 1 : 0.15);
        if (S.hatch) {
          const h = S.hatch;
          g.save(); g.shadowColor = C.malz; g.shadowBlur = 10 + Math.sin(t * 4) * 5;
          rrect(g, h.x, h.y, 24, 20, 4); g.fillStyle = C.void; g.fill(); g.strokeStyle = C.malz; g.lineWidth = 2; g.stroke(); g.restore();
          g.fillStyle = C.malz; for (let k = 0; k < 3; k++) g.fillRect(h.x + 5, h.y + 5 + k * 5, 14, 1.5);
          text(g, 'TIEFER', h.x + 12, h.y - 4 + Math.sin(t * 3) * 1.5, { size: 7, color: C.malz, align: 'center', ls: 1 });
        }
        // Gegner
        S.enemies.forEach(e => {
          const flash = e.hit > 0;
          if (e.type === 'geist') drawGhost(g, e.x, e.y, 0.9, flash ? C.ink : C.magenta, t, p.x - e.x);
          else if (e.type === 'spucker') {
            rrect(g, e.x - 9, e.y - 9, 18, 18, 4); g.fillStyle = flash ? C.ink : C.panel; g.fill(); g.strokeStyle = C.magenta; g.lineWidth = 2; g.stroke();
            const a = Math.atan2(p.y - e.y, p.x - e.x), pulse = e.cd < 0.4 ? 4 : 3;
            g.fillStyle = C.magenta; g.beginPath(); g.arc(e.x + Math.cos(a) * 3, e.y + Math.sin(a) * 3, pulse, 0, 7); g.fill();
          } else if (e.type === 'boss' && e.kind !== 'megabug' && e.kind !== 'endlos') {
            drawBoss(g, e, t, flash, p);
          } else {
            const big = e.type === 'boss', s = big ? (e.kind === 'endlos' ? 2.1 : 2.4) : (e.scale || 1),
              col = flash ? C.ink : big ? (e.kind === 'endlos' ? C.magenta : C.herz) : C.hot;
            if (big && e.tele > 0 && Math.floor(t * 12) % 2) { g.strokeStyle = C.magenta; g.lineWidth = 2; g.beginPath(); g.arc(e.x, e.y, e.r + 8, 0, 7); g.stroke(); }
            g.save(); g.translate(e.x, e.y); g.rotate(Math.atan2(p.y - e.y, p.x - e.x) + Math.PI / 2); g.scale(s, s);
            g.strokeStyle = col; g.lineWidth = 1.4;
            const leg = Math.sin(e.t * 14) * 1.5;
            for (let k = -1; k <= 1; k++) { g.beginPath(); g.moveTo(-4, k * 3); g.lineTo(-8, k * 3 + (k ? leg : -leg)); g.moveTo(4, k * 3); g.lineTo(8, k * 3 - (k ? leg : -leg)); g.stroke(); }
            g.beginPath(); g.moveTo(-2, -6); g.lineTo(-4, -10); g.moveTo(2, -6); g.lineTo(4, -10); g.stroke();
            g.fillStyle = col; g.beginPath(); g.ellipse(0, 0, 5, 7, 0, 0, 7); g.fill();
            g.fillStyle = C.void; g.fillRect(-0.5, -4, 1, 10); g.fillRect(-3, -6, 2, 2); g.fillRect(1, -6, 2, 2);
            g.restore();
          }
        });
        // Schild der Endgegner
        S.enemies.forEach(e => {
          if (e.type === 'boss' && e.shield) { g.save(); g.strokeStyle = C.cyan; g.lineWidth = 2; g.setLineDash([4, 4]); g.lineDashOffset = -t * 20; g.beginPath(); g.arc(e.x, e.y, e.r + 7, 0, 7); g.stroke(); g.restore(); }
        });
        // Kellerkind: rund, cyan, Headset in Malz
        const blink = p.inv > 0 && Math.floor(t * 16) % 2;
        if (!blink) {
          const bob = Math.abs(Math.sin(p.walk * 12)) * 1.2;
          g.fillStyle = 'rgba(0,0,0,.35)'; g.beginPath(); g.ellipse(p.x, p.y + 7, 6, 2, 0, 0, 7); g.fill();
          g.save(); g.shadowColor = 'rgba(10,233,210,.6)'; g.shadowBlur = 8;
          g.fillStyle = C.cyan; g.beginPath(); g.arc(p.x, p.y - bob, p.r, 0, 7); g.fill(); g.restore();
          g.strokeStyle = C.malz; g.lineWidth = 2; g.beginPath(); g.arc(p.x, p.y - bob, p.r + 1, Math.PI * 1.1, Math.PI * 1.9); g.stroke();
          g.fillStyle = C.malz; g.fillRect(p.x - p.r - 2, p.y - bob - 3, 3, 5); g.fillRect(p.x + p.r - 1, p.y - bob - 3, 3, 5);
          const f = DV[p.face];
          if (p.face !== 'up') { g.fillStyle = C.void; g.fillRect(p.x - 3.5 + f[0] * 2.5, p.y - bob - 2 + f[1] * 2, 2.4, 3); g.fillRect(p.x + 1.2 + f[0] * 2.5, p.y - bob - 2 + f[1] * 2, 2.4, 3); }
        }
        // Firewall-Schild
        if (p.shield > 0) { g.save(); g.globalAlpha = Math.min(1, p.shield * 2); g.strokeStyle = C.cyan; g.lineWidth = 2; g.setLineDash([3, 3]); g.beginPath(); g.arc(p.x, p.y, p.r + 6, 0, 7); g.stroke(); g.restore(); }
        // USB-Minen
        S.mines.forEach(m => {
          g.fillStyle = C.paper; g.fillRect(m.x - 5, m.y - 3, 10, 6);
          g.fillStyle = m.arm > 0 ? C.lineStrong : (Math.floor(t * 6) % 2 ? C.magenta : C.hot); g.fillRect(m.x + 5, m.y - 2, 3, 4);
        });
        // Geschosse: Kronkorken (malz) und Gegnerschüsse (magenta); Waffen der Erweiterung
        S.shots.forEach(s => {
          if (s.grenade) {
            g.fillStyle = 'rgba(0,0,0,.35)'; g.beginPath(); g.ellipse(s.x, s.y + 3, 4, 1.5, 0, 0, 7); g.fill();
            g.fillStyle = C.paper; g.beginPath(); g.arc(s.x, s.y - s.z, 4, 0, 7); g.fill(); g.strokeStyle = C.hot; g.lineWidth = 1; g.stroke();
          } else if (s.friendly && s.pierce) {
            g.save(); g.strokeStyle = C.cyan; g.lineWidth = 2; if (s.glow) { g.shadowColor = C.cyan; g.shadowBlur = 8; }
            const l = Math.hypot(s.vx, s.vy) || 1; g.beginPath(); g.moveTo(s.x - s.vx / l * 12, s.y - s.vy / l * 12); g.lineTo(s.x, s.y); g.stroke(); g.restore();
          } else if (s.friendly && s.boomerang) {
            g.save(); g.translate(s.x, s.y); g.rotate(s.t * 18); g.strokeStyle = C.malz; g.lineWidth = 2.5;
            g.beginPath(); g.moveTo(-5, -4); g.lineTo(0, 0); g.lineTo(-5, 4); g.stroke(); g.restore();
          } else if (s.friendly && s.glow) {
            g.save(); g.shadowColor = s.crit ? C.magenta : C.cyan; g.shadowBlur = 8; g.fillStyle = C.malz; g.beginPath(); g.arc(s.x, s.y, s.crit ? 4 : 3.2, 0, 7); g.fill(); g.restore();
          } else if (s.friendly) { g.fillStyle = C.malz; g.beginPath(); g.arc(s.x, s.y, 3.2, 0, 7); g.fill(); g.strokeStyle = C.void; g.lineWidth = 1; g.beginPath(); g.arc(s.x, s.y, 1.6, 0, 7); g.stroke(); }
          else { g.save(); g.shadowColor = C.magenta; g.shadowBlur = 6; g.fillStyle = C.magenta; g.beginPath(); g.arc(s.x, s.y, 3, 0, 7); g.fill(); g.restore(); }
        });
        S.fx.forEach(f => {
          g.globalAlpha = 1 - f.t / f.life; g.strokeStyle = f.color; g.lineWidth = 2; g.beginPath();
          if (f.arc != null) g.arc(p.x, p.y, 30, f.arc - 1.1, f.arc + 1.1); // Peitschenhieb
          else g.arc(f.x, f.y, f.r * (0.4 + f.t / f.life), 0, 7);
          g.stroke();
        });
        g.globalAlpha = 1;
        fl.draw(g);
        // Endgegner-Leiste
        const boss = S.enemies.find(e => e.type === 'boss');
        if (boss) {
          const frac = Math.max(0, boss.hp / boss.max), b = KELLER_BOSSES[boss.kind] || KELLER_BOSSES.megabug;
          rrect(g, 140, 255, 200, 8, 4); g.fillStyle = C.line; g.fill();
          if (boss.kind === 'update') {
            // Fortschrittsbalken, der rückwärts läuft
            rrect(g, 140, 255, 200 * frac, 8, 4); g.fillStyle = C.cyan; g.fill();
            text(g, 'UPDATE WIRD INSTALLIERT · ' + Math.max(0, Math.ceil(87 * frac)) + ' %', 240, 252, { size: 7, color: C.inkSoft, align: 'center', ls: 1 });
          } else {
            rrect(g, 140, 255, 200 * frac, 8, 4); g.fillStyle = C.herz; g.fill();
            const state = boss.shield ? ' · SCHILD' : boss.kind === 'router' && boss.phase === 'reboot' ? ' · NEUSTART' : '';
            text(g, b.name.toUpperCase() + state, 240, 252, { size: 7, color: C.inkSoft, align: 'center', ls: 1 });
          }
        } else if (!r.cleared) text(g, '// raum.säubern() · noch ' + S.enemies.length, OX, H - 3, { size: 7, color: C.inkMuted });
        else if (api.door && !S.door) text(g, '// die Tür wartet beim Endgegner', OX, H - 3, { size: 7, color: C.inkMuted });
        if (S.banner) {
          const a = clamp(2.4 - S.banner.t, 0, 1);
          drawPassed(g, S.banner.title, W / 2, 112, 18, a);
          g.globalAlpha = a; text(g, S.banner.sub, W / 2, 128, { size: 8, color: C.inkSoft, align: 'center' }); g.globalAlpha = 1;
        }
        if (S.fade > 0) { g.fillStyle = 'rgba(13,11,16,' + (S.fade / 0.22) + ')'; g.fillRect(OX - 14, OY - 14, RW + 28, RH + 28); }
        // Fadenkreuz am Mauszeiger (der Cursor ist im Canvas ausgeblendet)
        if (lastPointer && lastPointer.type === 'mouse' && lastPointer.over && !S.over) {
          const x = lastPointer.x, y = lastPointer.y;
          g.save(); g.strokeStyle = lastPointer.down ? C.malz : C.cyan; g.lineWidth = 1.5;
          g.beginPath(); g.arc(x, y, 5, 0, 7); g.moveTo(x - 9, y); g.lineTo(x - 3, y); g.moveTo(x + 3, y); g.lineTo(x + 9, y);
          g.moveTo(x, y - 9); g.lineTo(x, y - 3); g.moveTo(x, y + 3); g.lineTo(x, y + 9); g.stroke(); g.restore();
        }
        if (S.over) drawBanner(g, 'Game Over', api.isAuto() ? 'neuer Keller …' : 'Leertaste oder tippen: nochmal · Ctrl+Z gibt es hier nicht');
      }
    };
  }
};
/* =========================================================
 * <ml-game> · das einbettbare Element
 *   game    treff | keller (in diesem Auszug)
 *   mode    hybrid (Standard: läuft allein, Klick = mitspielen, 20 s Pause = wieder Auto)
 *           auto   (nur Animation)   play (nur selbst spielen)
 *   bar     "none" blendet die Leiste unter dem Spiel aus
 *   room, server, name   für game="treff"
 *   el.soundHook = async () => ({ok, name, wait?, msg?}) | null   Lautsprecher-Blöcke
 * ========================================================= */
const IDLE_BACK_TO_AUTO = 20;
const GAME_KEYS = new Set(['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Space', 'Enter', 'KeyA', 'KeyD', 'KeyW', 'KeyS', 'KeyQ', 'KeyE', 'KeyR', 'KeyJ', 'Digit1', 'Digit2', 'Digit3', 'Digit4']);

const CSS = `
:host{display:block;position:relative;color:${C.ink};font-family:${F.sans};-webkit-tap-highlight-color:transparent}
.frame{background:${C.void};border:2px solid ${C.line};border-radius:var(--ml-game-radius,20px);overflow:hidden;transition:border-color .2s,box-shadow .2s}
.frame.playing{border-color:${C.magenta}}
:host([bar="none"]) .bar{display:none}
:host([frame="none"]) .frame{border:0;border-radius:0}
canvas{display:block;width:100%;aspect-ratio:16/9;outline:none;touch-action:pan-y;cursor:pointer;background:${C.void}}
:host([game="keller"]) .frame.playing canvas{cursor:none}
.frame.playing canvas{touch-action:none;cursor:crosshair}
canvas:focus-visible{outline:2px solid ${C.cyan};outline-offset:-4px}
.bar{display:flex;align-items:center;gap:10px;padding:8px 10px 8px 8px;border-top:2px solid ${C.line};background:${C.panel};font:12px/1.3 ${F.mono};color:${C.inkMuted};min-height:24px}
.pill{flex:none;font:700 11px/1 ${F.mono};letter-spacing:.04em;padding:7px 11px;border-radius:999px;border:0;cursor:pointer;background:${C.tintCyan};color:${C.cyan};min-height:28px}
.pill:hover{box-shadow:3px 3px 0 ${C.cyan}}
.pill:focus-visible{outline:2px solid ${C.cyan};outline-offset:2px}
.pill.play{background:${C.magenta};color:${C.onAccent}}
.pill.play:hover{box-shadow:3px 3px 0 ${C.cyan}}
.pill[disabled]{cursor:default;box-shadow:none}
.hint{flex:1;min-width:0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.status{flex:none;color:${C.malz};font-weight:700;letter-spacing:.04em}
.status:empty{display:none}
.paused{position:absolute;inset:0 0 auto 0;aspect-ratio:16/9;display:flex;align-items:center;justify-content:center;background:rgba(13,11,16,.6)}
.paused[hidden]{display:none}
.paused button{font:700 15px/1 ${F.sans};padding:14px 22px;border-radius:12px;border:2px solid ${C.onAccent};background:${C.magenta};color:${C.onAccent};cursor:pointer}
@media (max-width:420px){.hint{display:none}}
`;

class MLGame extends HTMLElement {
  static get observedAttributes() { return ['game', 'mode', 'room', 'server', 'name', 'order', 'start']; }
  constructor() {
    super();
    const root = this.attachShadow({ mode: 'open' });
    root.innerHTML = `<style>${CSS}</style>
      <div class="frame" part="frame">
        <canvas tabindex="0" part="canvas" role="application"></canvas>
        <div class="paused" hidden><button type="button">Animation starten</button></div>
        <div class="bar" part="bar"><button class="pill" type="button"></button><span class="hint"></span><span class="status"></span></div>
      </div>`;
    this.$frame = root.querySelector('.frame');
    this.$canvas = root.querySelector('canvas');
    this.$pill = root.querySelector('.pill');
    this.$hint = root.querySelector('.hint');
    this.$status = root.querySelector('.status');
    this.$paused = root.querySelector('.paused');
    this.g = this.$canvas.getContext('2d');
    this.inp = makeInput();
    this.visible = true;
    this.playing = false;
    this.idle = 0;
    this._raf = 0;
  }
  get modeAttr() { const m = (this.getAttribute('mode') || 'hybrid').toLowerCase(); return ['auto', 'play', 'hybrid'].includes(m) ? m : 'hybrid'; }
  connectedCallback() {
    this._bind();
    this._start();
    this._resize();
    this._ro = new ResizeObserver(() => this._resize()); this._ro.observe(this.$canvas);
    if ('IntersectionObserver' in window) { this._io = new IntersectionObserver(es => { this.visible = es[0].isIntersecting; }, { rootMargin: '80px' }); this._io.observe(this); }
    const reduce = window.matchMedia && matchMedia('(prefers-reduced-motion: reduce)').matches;
    this.paused = reduce && this.modeAttr !== 'play';
    this.$paused.hidden = !this.paused;
    this._last = performance.now();
    const loop = (now) => {
      this._raf = requestAnimationFrame(loop);
      const dt = Math.min(0.05, (now - this._last) / 1000); this._last = now;
      if (!this.visible || document.hidden) return;
      this._frame(dt, now / 1000);
    };
    this._raf = requestAnimationFrame(loop);
  }
  disconnectedCallback() {
    cancelAnimationFrame(this._raf);
    if (this._ro) this._ro.disconnect();
    if (this._io) this._io.disconnect();
    if (this.game && this.game.destroy) this.game.destroy();
    this.game = null;
  }
  attributeChangedCallback(name, a, b) {
    if (a === b || !this.isConnected || !this.game) return;
    if (name !== 'mode') this._start();
    if (name === 'mode') { this.playing = this.modeAttr === 'play'; this._ui(); }
  }
  /* öffentliche API */
  play() { if (this.modeAttr !== 'auto') { this.playing = true; this.idle = 0; this._ui(); this.$canvas.focus({ preventScroll: true }); } }
  auto() { if (this.modeAttr !== 'play') { this.playing = false; this._ui(); } }
  restart() { this._start(); }
  /* löst einen Sound aus wie ein Lautsprecher-Block (nur game="treff") */
  triggerSound() { return this.game && this.game.triggerSound ? this.game.triggerSound() : Promise.resolve(false); }

  _start() {
    if (this.game && this.game.destroy) this.game.destroy();
    let key = (this.getAttribute('game') || 'treff').toLowerCase();
    if (!GAMES[key]) key = 'treff';
    this.key = key;
    this.playing = this.modeAttr === 'play';
    const el = this;
    this.$status.textContent = '';
    const api = {
      opts: { room: this.getAttribute('room'), server: this.getAttribute('server'), name: this.getAttribute('name'), order: this.getAttribute('order'), start: this.getAttribute('start') },
      door: false,
      isAuto: () => !el.playing || !!el.paused,
      enterDoor() {},
      get soundHook() { return el.soundHook; },
      runEnd(points) { el.dispatchEvent(new CustomEvent('ml-run-end', { detail: { game: el.key, points: Math.max(0, Math.floor(points || 0)) }, bubbles: true, composed: true })); },
      players(n) { el.dispatchEvent(new CustomEvent('ml-treff-players', { detail: { players: n }, bubbles: true, composed: true })); },
      soundEvent(detail) { el.dispatchEvent(new CustomEvent('ml-treff-sound', { detail, bubbles: true, composed: true })); },
      addScore(n) { el.dispatchEvent(new CustomEvent('ml-score', { detail: { points: n, game: el.key, auto: !el.playing || !!el.paused }, bubbles: true, composed: true })); },
      setStatus(s) { if (el.$status.textContent !== s) el.$status.textContent = s; },
      onWorld(w) { el.dispatchEvent(new CustomEvent('ml-world', { detail: { world: w }, bubbles: true, composed: true })); el._ui(); }
    };
    this.game = GAMES[key].create(api);
    this.$canvas.setAttribute('aria-label', GAMES[key].title + ' – megalaessig Spiel. ' + GAMES[key].help);
    this._ui();
  }
  _ui() {
    const m = this.modeAttr, help = (this.game && typeof this.game.help === 'function') ? this.game.help() : GAMES[this.key].help;
    this.$frame.classList.toggle('playing', this.playing);
    this.$pill.classList.toggle('play', this.playing);
    if (m === 'auto') { this.$pill.textContent = 'AUTO-DEMO'; this.$pill.disabled = true; this.$hint.textContent = '// läuft von allein'; }
    else if (m === 'play') { this.$pill.textContent = 'DU SPIELST'; this.$pill.disabled = true; this.$hint.textContent = help; }
    else if (this.playing) { this.$pill.textContent = 'DU SPIELST · ESC'; this.$pill.disabled = false; this.$pill.setAttribute('aria-label', 'Zurück zur Auto-Demo'); this.$hint.textContent = help; }
    else { this.$pill.textContent = 'AUTO · MITSPIELEN'; this.$pill.disabled = false; this.$pill.setAttribute('aria-label', 'Selbst spielen'); this.$hint.textContent = '// klick ins Spiel, dann übernimmst du'; }
  }
  _resize() {
    const r = this.$canvas.getBoundingClientRect(), dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    const w = Math.max(1, Math.round(r.width * dpr)), h = Math.max(1, Math.round(r.width * dpr * H / W));
    if (this.$canvas.width !== w || this.$canvas.height !== h) { this.$canvas.width = w; this.$canvas.height = h; }
    this._scale = w / W;
    if (this.game) this._draw(performance.now() / 1000);
  }
  _toLogical(e) { const r = this.$canvas.getBoundingClientRect(); return { x: (e.clientX - r.left) / r.width * W, y: (e.clientY - r.top) / r.height * H }; }
  _bind() {
    if (this._bound) return; this._bound = true;
    const c = this.$canvas, inp = this.inp;
    const engage = () => {
      if (this.paused) return false;
      if (this.modeAttr === 'auto') return false;
      this.idle = 0;
      if (!this.playing) { this.playing = true; this._ui(); }
      return true;
    };
    c.addEventListener('pointerdown', e => {
      if (this.modeAttr === 'auto' || this.paused) return;
      const was = this.playing;
      engage();
      c.focus({ preventScroll: true });
      if (e.pointerType === 'mouse' && e.button !== 0) return; // nur die linke Maustaste
      const p = this._toLogical(e);
      inp.pointer.x = p.x; inp.pointer.y = p.y; inp.pointer.down = true;
      inp.pointer.type = e.pointerType || 'mouse'; inp.pointer.over = true;
      this._sw = { x: p.x, y: p.y, t: performance.now() };
      if (was || this.key === 'treff') inp.taps.push(p);
      try { c.setPointerCapture(e.pointerId); } catch (er) {}
    });
    c.addEventListener('pointermove', e => {
      const p = this._toLogical(e); inp.pointer.x = p.x; inp.pointer.y = p.y;
      inp.pointer.type = e.pointerType || 'mouse'; inp.pointer.over = true;
    });
    c.addEventListener('pointerleave', () => { inp.pointer.over = false; });
    const up = e => {
      inp.pointer.down = false;
      if (!this._sw) return;
      const p = this._toLogical(e), dx = p.x - this._sw.x, dy = p.y - this._sw.y;
      if (Math.hypot(dx, dy) > 22 && performance.now() - this._sw.t < 600) {
        inp.swipe = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 'right' : 'left') : (dy > 0 ? 'down' : 'up');
        inp.taps.length = 0;
      }
      this._sw = null;
    };
    c.addEventListener('pointerup', up); c.addEventListener('pointercancel', up);
    c.addEventListener('keydown', e => {
      if (e.code === 'Escape') { if (this.modeAttr === 'hybrid' && this.playing) { this.playing = false; this._ui(); } return; }
      if (!GAME_KEYS.has(e.code)) return;
      e.preventDefault();
      if (!engage()) return;
      if (!inp.held.has(e.code)) inp.pressed.add(e.code);
      inp.held.add(e.code);
    });
    c.addEventListener('keyup', e => { inp.held.delete(e.code); });
    c.addEventListener('blur', () => { inp.held.clear(); inp.pointer.down = false; });
    this.$pill.addEventListener('click', () => { if (this.playing) this.auto(); else this.play(); });
    this.$paused.querySelector('button').addEventListener('click', () => { this.paused = false; this.$paused.hidden = true; });
  }
  _frame(dt, t) {
    if (!this.game) return;
    if (!this.paused) {
      if (this.playing && this.modeAttr === 'hybrid') {
        const active = this.inp.held.size || this.inp.pointer.down || this.inp.pressed.size || this.inp.taps.length || this.inp.swipe;
        this.idle = active ? 0 : this.idle + dt;
        if (this.idle > IDLE_BACK_TO_AUTO) { this.playing = false; this._ui(); }
      }
      try { this.game.update(dt, this.inp); } catch (e) { console.error('[ml-game]', e); }
      clearFrame(this.inp);
    }
    this._draw(t);
  }
  _draw(t) {
    const g = this.g, s = this._scale || 1;
    g.setTransform(s, 0, 0, s, 0, 0);
    try { this.game.draw(g, t); } catch (e) { console.error('[ml-game]', e); }
  }
}
if (!customElements.get('ml-game')) customElements.define('ml-game', MLGame);

export { TREFF_LIVES, TREFF_MAX_LIVES, chooseBoss, KELLER_BOSSES, KELLER_EASY_BOSSES, mouseAim, kellerApply, kellerFan, KELLER_WEAPONS, KELLER_PERKS, makeLevel, newSoundHints, ghostTouch, prostCheck, GAMES, SPEAKER_ROW, JCH, JT, RAUSCH_SECONDS, RAUSCH_JUMP, NORMAL_JUMP };
