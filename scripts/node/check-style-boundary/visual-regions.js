const fs = require('node:fs');
const path = require('node:path');
const { review, collectSemantics } = require('./visual-semantics');

// Pure kernel, also evaluated in an isolated blank browser page. Input is opaque sRGB.
function analyze({ width, height, data }, regions) {
  const linear = Array.from({ length: 256 }, (_, i) => {
    const v = i / 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  });
  // D65 sRGB -> OKLab, Ottosson's 2021 matrices (https://bottosson.github.io/posts/oklab/).
  const lab = new Float32Array(width * height * 3);
  for (let i = 0, p = 0; i < data.length; i += 4, p += 3) {
    const r = linear[data[i]],
      g = linear[data[i + 1]],
      b = linear[data[i + 2]];
    const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
    const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
    const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
    lab[p] = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    lab[p + 1] = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    lab[p + 2] = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
  }
  function region(bounds) {
    if (!bounds) return null;
    const [x0, y0, x1, y1] = bounds.map((v, i) =>
      Math.max(0, Math.min(i % 2 ? height : width, Math.round(v)))
    );
    const w = x1 - x0,
      h = y1 - y0;
    if (w <= 0 || h <= 0) return null;
    const meanLab = [0, 0, 0],
      mass = [0, 0, 0, 0],
      areas = [0, 0, 0, 0];
    let total = 0,
      mx = 0,
      my = 0;
    // Second moment of edge vectors; the sum of principal minors measures
    // independent contrast directions. Parallel (e.g. grayscale) edges cancel.
    let ll = 0,
      aa = 0,
      bb = 0,
      la = 0,
      lb = 0,
      ab = 0;
    function distance(i, j) {
      const l = lab[i] - lab[j],
        a = lab[i + 1] - lab[j + 1],
        b = lab[i + 2] - lab[j + 2];
      ll += l * l;
      aa += a * a;
      bb += b * b;
      la += l * a;
      lb += l * b;
      ab += a * b;
      return Math.sqrt(l * l + a * a + b * b);
    }
    for (let y = y0; y < y1; y++)
      for (let x = x0; x < x1; x++) {
        const i = (y * width + x) * 3;
        for (let k = 0; k < 3; k++) meanLab[k] += lab[i + k];
        // Attribute half of each internal edge to each endpoint (mirror invariant).
        const e =
          ((x > x0 ? distance(i, i - 3) : 0) +
            (x + 1 < x1 ? distance(i, i + 3) : 0) +
            (y > y0 ? distance(i, i - width * 3) : 0) +
            (y + 1 < y1 ? distance(i, i + width * 3) : 0)) /
          2;
        const u = (x - x0 + 0.5) / w,
          v = (y - y0 + 0.5) / h;
        const z = Number(u >= 0.5) + 2 * Number(v >= 0.5);
        areas[z]++;
        mass[z] += e;
        total += e;
        mx += u * e;
        my += v * e;
      }
    const zones = mass.map((value, i) => (areas[i] ? value / areas[i] : null));
    const featureSpread =
      Math.sqrt(
        Math.max(0, ll * aa + ll * bb + aa * bb - la * la - lb * lb - ab * ab)
      ) /
      (2 * w * h);
    return {
      featureSpread,
      bounds: [x0, y0, x1, y1],
      meanLab: meanLab.map((n) => n / (w * h)),
      edgeDensity: total / (w * h),
      zones,
      center: total ? [mx / total, my / total] : null,
      effectiveZones:
        total && areas.every(Boolean)
          ? total ** 2 / mass.reduce((s, x) => s + x * x, 0)
          : null
    };
  }
  return Object.fromEntries(
    Object.entries({ ...regions, viewport: [0, 0, width, height] }).map(
      ([id, bounds]) => [id, region(bounds)]
    )
  );
}

function compareRegions(before, after) {
  const diff = (a, b) => (a == null || b == null ? null : b - a);
  return Object.fromEntries(
    [...new Set([...Object.keys(before), ...Object.keys(after)])].map((id) => {
      const a = before[id],
        b = after[id];
      if (!a || !b)
        return [id, { status: a ? 'removed' : b ? 'added' : 'not-visible' }];
      return [
        id,
        {
          deltaEOK: Math.hypot(...b.meanLab.map((n, i) => n - a.meanLab[i])),
          featureSpread: diff(a.featureSpread, b.featureSpread),
          edgeDensity: b.edgeDensity - a.edgeDensity,
          zones: b.zones.map((n, i) => diff(a.zones[i], n)),
          center:
            a.center && b.center
              ? b.center.map((n, i) => n - a.center[i])
              : null,
          effectiveZones: diff(a.effectiveZones, b.effectiveZones)
        }
      ];
    })
  );
}

async function capture(page, nodes, output, mode, key) {
  const prefix = path.join(output, `${mode}-${key}`);
  const reference = path.join(output, `baseline-${key}.regions.json`);
  if (mode === 'compare' && !fs.existsSync(reference))
    throw new Error(`Missing region baseline: ${reference}`);
  const before =
    mode === 'compare'
      ? JSON.parse(fs.readFileSync(reference, 'utf8')).regions
      : null;
  await page.evaluate(() => document.fonts.ready.then(() => true));
  const advisories = review(await page.evaluate(collectSemantics));
  for (const {code,index} of advisories) console.log(`[semantic review] ${key}: ${code} #${index}`);
  const png = await page.screenshot({
    path: prefix + '.png',
    scale: 'css',
    animations: 'disabled'
  });
  const boxes = Object.fromEntries(
    await Promise.all(
      nodes.map(async ({ id, selector }) => {
        const node = page.locator(selector).first();
        const box = (await node.isVisible()) ? await node.boundingBox() : null;
        return [
          id,
          box ? [box.x, box.y, box.x + box.width, box.y + box.height] : null
        ];
      })
    )
  );
  // No screenshot or baseline is passed into the application origin.
  const decoder = await page.context().browser().newPage();
  try {
    await decoder.evaluate(async (encoded) => {
      const image = new Image();
      image.src = 'data:image/png;base64,' + encoded;
      await image.decode();
      const canvas = new OffscreenCanvas(image.width, image.height);
      const ctx = canvas.getContext('2d');
      ctx.drawImage(image, 0, 0);
      globalThis.pixels = ctx.getImageData(0, 0, image.width, image.height);
    }, png.toString('base64'));
    const handle = await decoder.evaluateHandle(() => globalThis.pixels);
    const regions = await handle.evaluate(analyze, boxes);
    if (
      before &&
      String(before.viewport.bounds) !== String(regions.viewport.bounds)
    )
      throw new Error('Viewport differs from baseline');
    const delta = before ? compareRegions(before, regions) : undefined;
    fs.writeFileSync(
      prefix + '.regions.json',
      JSON.stringify({ regions, delta, advisories }, null, 2) + '\n'
    );
    const changes = Object.entries(delta || {})
      .flatMap(([name, v]) =>
        (v.zones || []).map((change, index) => ({ name, index, change }))
      )
      .filter((v) => v.change > 0)
      .sort((a, b) => b.change - a.change);
    const peak = changes[0];
    const tint = Object.entries(delta || {})
      .filter(([, v]) => v.deltaEOK > 0)
      .sort((a, b) => b[1].deltaEOK - a[1].deltaEOK)[0];
    if (tint)
      console.log(
        `[visual review] ${key}: largest mean-color ΔEOK ${tint[1].deltaEOK.toPrecision(3)} ${tint[0]}`
      );
    console.log(
      `[visual review] ${key}: ${peak ? `largest edge change +${peak.change.toPrecision(3)} ${peak.name}/${['TL', 'TR', 'BL', 'BR'][peak.index]}` : before ? 'no increase' : 'baseline'} → ${prefix}.regions.json`
    );
  } finally {
    await decoder.close();
  }
}
module.exports = { analyze, compareRegions, capture };
