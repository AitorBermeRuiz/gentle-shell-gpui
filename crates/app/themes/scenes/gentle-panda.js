// Gentle Panda: the team's panda in a Gentle hoodie with the rose on its
// chest, peeking up from the corner of the window in a rose garden at night,
// in Gentle's colors. He breathes, blinks, looks around, twitches an ear and,
// every so often, lifts a paw and waves with a happy squint. Rose bushes
// sway at three depths under a lavender moon, petals fall, stars twinkle
// and golden fireflies drift.
// A pixel scene: it draws with g.* in draw(g, t).

const LINE = '#2b2422', WHITE = '#fdfbf5', SHADE = '#e2d9c6', DEEP = '#bfb29c', BLACK = '#1c191a', SOFT = '#3d3739';
// Hoodie: highlight, collar, body light, body dark, deep shadow, outline.
const HOOD = ['#8fb8dd', '#5f86b8', '#3d5a8a', '#2a4068', '#1c2c4a', '#121d33'];
// The rose: petal light, petal, petal deep, its line, the stem.
const ROSE = ['#ff9ad3', '#ff76c3', '#c44f8f', '#5a1f40', '#7fa86a'];
const CREAM = '#f3f6f9', MOON = '#c9c3ee', GOLD = '#e0c15a';

// Shapes are built in pixels for the window (the panda's head radius is R),
// so their outlines keep an even width.
const oval = (R, cx, cy, rx, ry, rot = 0, n = 24) => {
  const p = path(), c = Math.cos(rot), s = Math.sin(rot);
  for (let i = 0; i < n; i++) {
    const a = i / n * TAU, x = rx * Math.cos(a), y = ry * Math.sin(a);
    const X = (cx + x * c - y * s) * R, Y = (cy + x * s + y * c) * R;
    if (i) p.lineTo(X, Y); else p.moveTo(X, Y);
  }
  return p.close();
};
const shapeOf = (R, pts) => {
  const p = path().moveTo(pts[0] * R, pts[1] * R);
  for (let i = 2; i < pts.length; i += 2) p.lineTo(pts[i] * R, pts[i + 1] * R);
  return p.close();
};
const curve = (out, c, n) => { // n points along a quadratic, after its start
  for (let k = 1; k <= n; k++) {
    const t = k / n, s = 1 - t;
    out.push(s * s * c[0] + 2 * s * t * c[2] + t * t * c[4], s * s * c[1] + 2 * s * t * c[3] + t * t * c[5]);
  }
  return out;
};
const scaled = (R, pts) => pts.map(v => v * R);

// The head's outline: round, a little wider at the cheeks than at the crown.
const headAt = (a, k) => [1.1 * Math.cos(a) * (1 + .07 * Math.sin(a)) * k, .96 * Math.sin(a) * k];
// A crescent inside the head between two angles, thickest in the middle:
// the shadow on the side away from the moon.
const crescent = (R, from, to, deep) => {
  const pts = [], n = 18;
  for (let i = 0; i <= n; i++) { const p = headAt(lerp(from, to, i / n), .985); pts.push(p[0], p[1]); }
  for (let i = n; i >= 0; i--) { const p = headAt(lerp(from, to, i / n), .985 - deep * Math.sin(Math.PI * i / n)); pts.push(p[0], p[1]); }
  return shapeOf(R, pts);
};
// The tuft of hair on his crown and the fluff on his cheeks, in head radii.
const TUFT = [-.11, -.91, -.07, -1.05, -.02, -.95, .015, -1.1, .055, -.95, .1, -1.04, .13, -.9];
const FLUFF = [1.1, .1, 1.2, .17, 1.12, .23, 1.21, .32, 1.1, .37, 1.15, .47, 1.02, .5];

const pandaOf = (W, H) => {
  const R = Math.min(H * .17, W * .12), head = path();
  for (let i = 0; i < 48; i++) {
    const p = headAt(i / 48 * TAU, 1);
    if (i) head.lineTo(p[0] * R, p[1] * R); else head.moveTo(p[0] * R, p[1] * R);
  }
  head.close();
  const body = curve(curve(curve(curve([-1.8, 3.2, -1.62, 1.85],
    [-1.62, 1.85, -1.5, 1.2, -.92, 1.02], 6), [-.92, 1.02, 0, 1.3, .92, 1.02], 6),
    [.92, 1.02, 1.5, 1.2, 1.62, 1.85], 6), [1.62, 1.85, 1.7, 2.6, 1.8, 3.2], 3);
  const collar = curve(curve(curve(curve([-1.02, .86], [-1.02, .86, -.6, 1.24, 0, 1.2], 6), [0, 1.2, .6, 1.24, 1.02, .86], 6),
    [1.02, .86, .75, 1.52, 0, 1.46], 6), [0, 1.46, -.75, 1.52, -1.02, .86], 6);
  const fluffL = FLUFF.map((v, i) => (i % 2 ? v : -v));
  return {
    R, x: W * .835, y: H - R * 1.72,
    hood: oval(R, 0, .72, 1.12, .56), hoodIn: oval(R, 0, .84, .86, .34),
    head, shadow: crescent(R, -.3 * Math.PI, .82 * Math.PI, .2), shadow2: crescent(R, -.2 * Math.PI, .74 * Math.PI, .34),
    glow: oval(R, -.36, -.5, .44, .2, -.5), muzzle: oval(R, 0, .37, .42, .27),
    fluff: [shapeOf(R, fluffL), shapeOf(R, FLUFF)], fluffLine: [scaled(R, fluffL), scaled(R, FLUFF)],
    ear: oval(R, 0, 0, .37, .37), earIn: oval(R, 0, .03, .2, .2, 0, 16), earLit: oval(R, -.14, -.17, .15, .06, -.75, 12),
    tuft: shapeOf(R, TUFT), tuftLine: scaled(R, TUFT),
    patch: [oval(R, -.44, .01, .3, .385, .42), oval(R, .44, .01, .3, .385, -.42)],
    sheen: [oval(R, -.55, -.2, .11, .05, -.9, 12), oval(R, .33, -.24, .11, .05, -.2, 12)],
    rim: oval(R, 0, 0, .19, .19, 0, 20), eye: oval(R, 0, 0, .17, .17, 0, 20), iris: oval(R, 0, 0, .14, .14, 0, 18),
    pupil: oval(R, 0, 0, .095, .095, 0, 14), reflex: oval(R, 0, .1, .075, .028, 0, 10),
    spark: oval(R, .058, -.068, .06, .06, 0, 12), spark2: oval(R, -.06, .045, .026, .026, 0, 8),
    nose: oval(R, 0, .25, .115, .078, 0, 16), noseLit: oval(R, -.03, .222, .045, .02, 0, 8),
    mouth: scaled(R, [-.24, .41, -.19, .47, -.11, .49, -.04, .46, 0, .41, .04, .46, .11, .49, .19, .47, .24, .41]),
    tongue: oval(R, 0, .5, .075, .055, 0, 12), blush: [oval(R, -.7, .32, .15, .09, 0, 14), oval(R, .7, .32, .15, .09, 0, 14)],
    body: shapeOf(R, body), collar: shapeOf(R, collar),
    shoulder: oval(R, -1, 1.5, .46, .13, -.62, 16), shoulder2: oval(R, .98, 1.5, .4, .1, .62, 14), side: oval(R, 1.12, 2.3, .46, .8, 0, 16),
    collarLit: shapeOf(R, curve(curve([-.94, .96], [-.94, .96, -.55, 1.27, 0, 1.24], 6), [0, 1.24, -.5, 1.4, -.94, .96], 6)),
    folds: [scaled(R, curve([-.72, 1.5], [-.72, 1.5, -1.02, 1.9, -.98, 2.7], 6)), scaled(R, curve([.72, 1.5], [.72, 1.5, 1.0, 1.9, .96, 2.7], 6)),
      scaled(R, curve([-1.3, 1.7], [-1.3, 1.7, -1.18, 2.1, -1.3, 2.7], 5))],
    sleeve: shapeOf(R, [0, -.32, 1.05, -.32, 1.22, -.3, 1.3, -.18, 1.3, .18, 1.22, .3, 1.05, .32, 0, .32, -.2, .2, -.26, 0, -.2, -.2]),
    sleeveLit: shapeOf(R, [.05, -.27, 1, -.27, 1, -.12, .05, -.14]),
    cuff: shapeOf(R, [1.06, -.33, 1.24, -.31, 1.32, -.18, 1.32, .18, 1.24, .31, 1.06, .33]),
    paw: oval(R, 1.52, 0, .34, .33, 0, 22), pawLit: oval(R, 1.46, -.2, .16, .06, .25, 12), pad: oval(R, 1.5, .03, .15, .13, 0, 12),
    toes: [oval(R, 1.72, -.15, .055, .05, 0, 8), oval(R, 1.78, .02, .055, .05, 0, 8), oval(R, 1.72, .18, .055, .05, 0, 8)],
  };
};

// A rose petal 1 unit across, falling.
const PETAL = path().moveTo(-.5, 0).lineTo(-.3, -.32).lineTo(0, -.42).lineTo(.3, -.32).lineTo(.5, 0).lineTo(.25, .3).lineTo(0, .36).lineTo(-.25, .3).close();
// The rose on the chest, in head radii: five petals round a spiral heart,
// on a stem with a leaf.
const chestRose = R => {
  const petals = [], spiral = [];
  for (let k = 0; k < 5; k++) {
    const a = k / 5 * TAU - Math.PI / 2;
    petals.push(oval(R, .62 + .14 * Math.cos(a), 1.84 + .14 * Math.sin(a), .17, .13, a, 14));
  }
  for (let k = 0; k <= 18; k++) {
    const a = k / 18 * TAU * 1.6, r = .02 + .1 * k / 18;
    spiral.push((.62 + r * Math.cos(a)) * R, (1.84 + r * Math.sin(a)) * R);
  }
  return { petals, spiral, heart: oval(R, .62, 1.84, .1, .085, 0, 12),
    stem: scaled(R, [.62, 1.98, .6, 2.14, .55, 2.3]), leaf: oval(R, .7, 2.16, .11, .045, -.5, 10) };
};

// Rose bushes: [x, width (share of the height), depth 0 far … 2 near].
const BUSHES = [[.04, .16, 0], [.18, .2, 0], [.34, .17, 0], [.5, .19, 0], [.64, .16, 0], [.8, .18, 0], [.95, .17, 0],
  [.1, .2, 1], [.28, .24, 1], [.46, .18, 1], [.62, .22, 1], [.98, .2, 1],
  [-.02, .26, 2], [.16, .2, 2], [1.02, .26, 2]];
// Per depth: leaves dark and lit, roses (light, petal, deep), opacity.
const BUSH_TONE = [['#1a2342', '#26345c', ['#8a5a86', '#6e4570', '#4f3052'], .6],
  ['#203058', '#34507f', ['#e48ac0', '#c45f9c', '#8a3c6c'], .9],
  ['#27396a', '#46679e', ROSE, 1]];

let LAY;
const layoutOf = (W, H) => {
  if (LAY && LAY.W === W && LAY.H === H) return LAY;
  const bushes = BUSHES.map((b, i) => {
    const w = H * b[1], d = b[2], top = H * (d === 0 ? .62 : d === 1 ? .7 : .8) - w * .2 * hash(i, 1);
    // A bush: overlapping clumps of leaves, as one path.
    const clumps = [], roses = [];
    const n = 6 + Math.floor(hash(i, 2) * 4);
    for (let k = 0; k < n; k++) {
      const x = (hash(i, k, 3) - .5) * w, y = hash(i, k, 4) * .55 * (H - top), r = w * (.22 + .14 * hash(i, k, 5));
      clumps.push({ x, y, rx: r, ry: r * .8, id: i * 17 + k });
      const m = d === 0 ? 1 : 1 + Math.floor(hash(i, k, 6) * 2);
      for (let j = 0; j < m; j++) roses.push({ x: x + (hash(i, k, j, 7) - .5) * r * 1.2, y: y + (hash(i, k, j, 8) - .7) * r,
        r: H * (d === 0 ? .01 : d === 1 ? .016 : .026) * (.8 + .4 * hash(i, k, j, 9)), id: i * 31 + k * 7 + j });
    }
    return { x: W * b[0], top, d, clumps, roses, i };
  });
  const stars = [];
  for (let i = 0; i < 40; i++) stars.push({ x: hash(i, 81) * W, y: hash(i, 82) * H * .55, r: .6 + 1.2 * hash(i, 83), p: hash(i, 84) * TAU });
  const P = pandaOf(W, H);
  P.y = H - P.R * 2.2;
  return LAY = { W, H, bushes, stars, panda: P, rose: chestRose(P.R) };
};

const bush = (g, b, t, gust) => {
  const T = BUSH_TONE[b.d], al = T[3], sway = (2 + 3 * b.d) * gust;
  for (let k = 0; k < b.clumps.length; k++) {
    const c = b.clumps[k], x = b.x + c.x + sway * noise(c.id * .3, t * .25) * (1 - c.y / (g.height - b.top + 1)), y = b.top + c.y;
    g.ellipse(x, y, c.rx, c.ry, T[0], al);
    g.ellipse(x - c.rx * .25, y - c.ry * .3, c.rx * .55, c.ry * .4, T[1], al * .6);
  }
  for (let k = 0; k < b.roses.length; k++) {
    const r = b.roses[k], x = b.x + r.x + sway * noise(r.id * .41, t * .3) * .6, y = b.top + r.y, q = r.r;
    // A rose from the front: three outer petals, a shaded cup, a bright heart.
    g.circle(x - q * .45, y + q * .1, q * .62, T[2][1], al);
    g.circle(x + q * .45, y + q * .1, q * .62, T[2][1], al);
    g.circle(x, y - q * .4, q * .62, T[2][1], al);
    g.circle(x, y, q * .6, T[2][2], al);
    g.circle(x - q * .1, y - q * .08, q * .32, T[2][0], al);
    g.circle(x + q * .08, y + q * .06, q * .14, T[2][2], al * .8);
  }
};

SCENES['gentle-panda'] = {
  draw(g, t) {
    const W = g.width, H = g.height, Y = layoutOf(W, H), f = clamp(H / 800, .65, 1.4);
    const gust = .6 + .5 * noise(t * .08, 5.5);

    // The night: stars twinkling, a lavender moon and its glow.
    for (let i = 0; i < Y.stars.length; i++) {
      const s = Y.stars[i], b = .35 + .65 * (.5 + .5 * Math.sin(t * (.6 + s.r * .4) + s.p));
      g.circle(s.x, s.y, s.r * f, '#dfe4ff', .25 + .55 * b);
    }
    g.glow(W * .12, H * .16, H * .6, MOON, .16);
    g.circle(W * .12, H * .16, H * .055, '#e8e4ff', .9);
    g.circle(W * .12 - H * .015, H * .16 - H * .012, H * .012, '#cfc8f0', .5);
    g.circle(W * .12 + H * .02, H * .16 + H * .015, H * .008, '#cfc8f0', .45);
    g.gradient(0, H * .5, W, H * .5, 180, '#2a2350' + '00', '#2a2350', .35);

    // The garden: far bushes, a mist, nearer ones.
    for (let i = 0; i < Y.bushes.length; i++) if (Y.bushes[i].d === 0) bush(g, Y.bushes[i], t, gust);
    g.gradient(0, H * .6, W, H * .4, 180, '#3a3266' + '00', '#3a3266', .25);
    for (let i = 0; i < Y.bushes.length; i++) if (Y.bushes[i].d === 1) bush(g, Y.bushes[i], t, gust);

    // Fireflies, breathing golden light.
    for (let i = 0; i < 14; i++) {
      const x = hash(i, 31) * W + 40 * Math.sin(t * .17 * (1 + hash(i, 32)) + i), y = H * (.25 + .6 * hash(i, 33)) + 26 * Math.cos(t * .13 * (1 + hash(i, 34)) + i * 2);
      const b = clamp(Math.sin(t * (.5 + .5 * hash(i, 35)) + i * 3) * 1.3 - .1, 0, 1);
      g.glow(x, y, 16 * f, GOLD, .1 + .4 * b);
      g.circle(x, y, 1.6 * f, '#f6e7a8', .2 + .8 * b);
    }
    g.gradient(0, H * .88, W, H * .12, 180, '#05070d00', '#05070d', .7);

    // ── The panda ──
    const P = Y.panda, R = P.R, pen = R * .024, breath = Math.sin(t * 1.5);
    // Waving: the paw comes up with a spring, swings, and goes back down.
    const wt = (t + 11) % 29, up = wt < .5 ? 1 + 2.70158 * (wt / .5 - 1) ** 3 + 1.70158 * (wt / .5 - 1) ** 2 : 1 - smoothstep(3.4, 4.1, wt);
    const happy = smoothstep(.5, .9, up), tilt = .05 * noise(t * .25, 9.1) + .07 * happy * Math.sin(wt * 5);
    // Eyes: a new place to look every few seconds, and a blink now and then.
    const lk = Math.floor(t / 3.1), lu = smoothstep(0, .12, t / 3.1 - lk);
    const lx = lerp(lerp(hash(lk - 1, 41), hash(lk, 41), lu) * 2 - 1, -.7, happy), ly = lerp(lerp(hash(lk - 1, 42), hash(lk, 42), lu) * 2 - 1, -.2, happy);
    const bk = Math.floor(t / 4.3), bp = (t / 4.3 - bk - .2 - .6 * hash(bk, 43)) * 4.3, open = bp < 0 || bp > .2 ? 1 : Math.abs(bp - .1) / .1;
    const ek = Math.floor(t / 7.7), ep = (t / 7.7 - ek - .5 * hash(ek, 44)) * 7.7, twitch = ep > 0 && ep < .5 ? Math.sin(ep * 38) * (1 - ep / .5) : 0;

    // The moon's rim of light around him, and the hood behind his head.
    g.glow(P.x - R * .3, P.y - R * .3, R * 2.6, MOON, .13);
    g.translate(P.x, P.y + breath * R * .012);
    g.rotate(tilt * .35);
    P.hood.fillGradient(180, HOOD[3], HOOD[4]);
    P.hood.stroke(HOOD[5], 1, pen);
    P.hoodIn.fill(HOOD[5], .7); // the dark inside of the hood, under the chin
    g.resetTransform();

    // Head: ears, face, features.
    g.translate(P.x, P.y + breath * R * .022);
    g.rotate(tilt);
    for (let side = -1; side <= 1; side += 2) {
      g.save();
      g.translate(side * R * .8, -R * .7);
      g.rotate(side * (.1 * twitch * (side < 0 ? 1 : .4) + .05 * happy));
      P.ear.fillGradient(180, '#2a2628', '#121011');
      P.ear.stroke(LINE, 1, pen);
      P.earIn.fill(SOFT, .9);
      P.earLit.fill('#6a6266', .55);
      g.restore();
    }
    for (let k = 0; k < 2; k++) {
      P.fluff[k].fill(k ? SHADE : WHITE);
      g.polyline(P.fluffLine[k], LINE, 1, pen * .8);
    }
    P.head.fillGradient(180, WHITE, SHADE);
    P.shadow2.fill(DEEP, .3);
    P.shadow.fill(DEEP, .5);
    P.glow.fill('#ffffff', .7);
    P.head.stroke(LINE, 1, pen);
    P.tuft.fill(WHITE);
    g.polyline(P.tuftLine, LINE, 1, pen * .8);
    P.muzzle.fill('#ffffff', .8);
    P.blush[0].fill('#f0a39a', .34 + .25 * happy);
    P.blush[1].fill('#f0a39a', .34 + .25 * happy);
    for (let k = 0; k < 2; k++) {
      const side = k ? 1 : -1, ex = side * R * .4, ey = -R * .03;
      P.patch[k].fillGradient(180, '#2b2729', '#0f0d0e');
      P.sheen[k].fill('#6a6266', .5);
      // Eyebrows lift a little when he is happy.
      g.line(side * R * .6, -R * (.46 + .05 * happy), side * R * .38, -R * (.54 + .06 * happy), LINE, .85, pen * 1.2);
      if (happy > .5) { // squinting with joy
        g.polyline(curve([ex - R * .14, ey + R * .05], [ex - R * .14, ey + R * .05, ex, ey - R * .16, ex + R * .14, ey + R * .05], 6), WHITE, .95, pen * 1.5);
        continue;
      }
      g.save();
      g.translate(ex, ey);
      g.scale(1, Math.max(.1, open));
      P.rim.fill('#75655a', .3);
      P.eye.fill('#120c0a');
      g.translate(lx * R * .03, ly * R * .022);
      P.iris.fillGradient(180, '#22130b', '#8a5a2e');
      P.pupil.fill('#050303');
      P.reflex.fill('#d9a066', .5);
      g.translate(-lx * R * .018, -ly * R * .012);
      P.spark.fill('#ffffff', .97);
      P.spark2.fill('#ffffff', .85);
      g.restore();
    }
    P.nose.fillGradient(180, '#3f393b', '#0d0b0c');
    P.noseLit.fill('#ffffff', .45);
    g.line(0, R * .32, 0, R * .41, LINE, 1, pen);
    if (happy > .5) P.tongue.fill('#e8857c');
    g.polyline(P.mouth, LINE, 1, pen);
    g.resetTransform();

    // Hoodie in front: shoulders with their light and folds, the collar
    // under the chin, the drawstrings.
    g.translate(P.x, P.y + breath * R * .012);
    g.rotate(tilt * .35);
    P.body.fillGradient(180, HOOD[2], HOOD[3]);
    P.side.fill(HOOD[4], .4);
    P.shoulder.fill(HOOD[0], .5);
    P.shoulder2.fill(HOOD[0], .22);
    for (let k = 0; k < 3; k++) g.polyline(P.folds[k], HOOD[5], .45, pen * 1.1);
    P.body.stroke(HOOD[5], 1, pen);
    P.collar.fillGradient(180, HOOD[1], HOOD[3]);
    P.collarLit.fill(HOOD[0], .55);
    P.collar.stroke(HOOD[5], 1, pen);
    for (let side = -1; side <= 1; side += 2) {
      const sx = side * R * (.2 + .02 * breath) + R * .05 * Math.sin(t * 1.1 + side);
      g.circle(side * R * .13, R * 1.44, pen * 1.6, HOOD[5]);
      g.line(side * R * .13, R * 1.44, sx, R * 2.02, CREAM, 1, pen * 1.5);
      g.line(side * R * .13 + pen * .5, R * 1.5, sx + pen * .5, R * 2.02, '#b9ad8c', .6, pen * .5);
      g.circle(sx, R * 2.05, pen * 1.6, CREAM);
    }
    // The rose on the chest.
    const C = Y.rose;
    g.polyline(C.stem, ROSE[4], 1, pen * 1.3);
    C.leaf.fill(ROSE[4]);
    for (let k = 0; k < 5; k++) {
      C.petals[k].fill(k % 2 ? ROSE[1] : ROSE[2]);
      C.petals[k].stroke(ROSE[3], .8, pen * .6);
    }
    C.heart.fill(ROSE[0]);
    g.polyline(C.spiral, ROSE[3], .9, pen * .7);
    // The waving arm, from the shoulder nearest the conversation.
    g.translate(-R * 1.42, R * 2.05);
    g.rotate(lerp(1.75, 4.3, up) + .3 * happy * Math.sin(wt * 9));
    P.sleeve.fillGradient(180, HOOD[2], HOOD[3]);
    P.sleeveLit.fill(HOOD[0], .4);
    P.sleeve.stroke(HOOD[5], 1, pen);
    P.paw.fillGradient(180, '#2e2a2c', '#0f0d0e');
    P.pawLit.fill('#6a6266', .5);
    P.paw.stroke(LINE, 1, pen);
    P.cuff.fillGradient(180, HOOD[1], HOOD[3]);
    P.cuff.stroke(HOOD[5], 1, pen);
    for (let k = -1; k <= 1; k++) g.line(R * 1.1, R * .17 * k, R * 1.29, R * .15 * k, HOOD[5], .5, pen * .7);
    P.pad.fill('#5d5356');
    for (let k = 0; k < 3; k++) P.toes[k].fill('#5d5356');
    g.resetTransform();

    // Near bushes, framing the edges, and petals falling through it all.
    for (let i = 0; i < Y.bushes.length; i++) if (Y.bushes[i].d === 2) bush(g, Y.bushes[i], t, gust);
    for (let i = 0; i < 16; i++) {
      const near = hash(i, 51) > .7, size = (near ? 18 : 8 + 6 * hash(i, 52)) * f, fall = near ? 34 : 15 + 10 * hash(i, 53), span = H + 80;
      const y = (hash(i, 54) * span + t * fall) % span - 40;
      const x = (hash(i, 55) * (W + 80) + t * fall * .35 + 46 * noise(i * 1.3, t * .09)) % (W + 80) - 40;
      g.translate(x, y);
      g.rotate(t * (.3 + .7 * hash(i, 56)) + i);
      g.scale(size, size * (.3 + .7 * Math.abs(Math.sin(t * .8 + i))));
      PETAL.fill(near ? ROSE[1] : ROSE[2], near ? .85 : .55);
      g.resetTransform();
    }
  },
};
