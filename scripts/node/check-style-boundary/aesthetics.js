const { createHash } = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {
  loadRootCredentials,
  openTemporaryConsoleSession
} = require('../page-debug/auth');

const scenes = [
  {
    name: 'sources',
    route: '/settings/data-models',
    root: '.data-model-panel__sources',
    rows: '.ant-table-row'
  },
  {
    name: 'main',
    route: '/settings/data-models?source=main',
    root: '.data-model-panel__models--main',
    rows: '.data-model-panel__models-table .ant-table-row, .data-model-panel__mobile-item'
  }
];

// Runs in Chromium. Intersect the viewport with actual scroll ports, not the full document.
async function measure(root, rows) {
  await document.fonts.ready;
  await new Promise((resolve) =>
    requestAnimationFrame(() => requestAnimationFrame(resolve))
  );
  const rendered = (node) =>
    node.getClientRects().length &&
    getComputedStyle(node).visibility === 'visible';
  const items = [...root.querySelectorAll(rows)].filter(rendered);
  if (!items.length) throw new Error('No rows to measure');
  let top = 0,
    bottom = innerHeight;
  for (let node = items[0].parentElement; node; node = node.parentElement) {
    if (getComputedStyle(node).overflowY === 'visible') continue;
    const rect = node.getBoundingClientRect();
    top = Math.max(top, rect.top);
    bottom = Math.min(bottom, rect.bottom);
  }
  const header = items[0].closest('table')?.tHead;
  if (header) top = Math.max(top, header.getBoundingClientRect().bottom);
  // Sticky headers can live in a different table from the body rows.
  const surface = items[0].closest(
    '.data-model-panel__sources-table, .data-table__scroll-area'
  );
  const cells = [...root.querySelectorAll('.ant-table-thead th')].filter(rendered);
  const headerMatchesSurface = items[0].matches('.data-model-panel__mobile-item')
    ? null
    : Boolean(surface && cells.length && cells.every((cell) =>
        getComputedStyle(cell).backgroundColor === getComputedStyle(surface).backgroundColor
      ));
  const heading = root.querySelector('.data-model-panel__manager-head');
  let headingGaps = null;
  if (heading) {
    const toolbar = root.querySelector('.data-model-panel__table-head').getBoundingClientRect();
    const list = root.querySelector('.data-model-panel__models-table, .data-model-panel__mobile-list');
    headingGaps = [
      toolbar.top - heading.getBoundingClientRect().bottom,
      list.getBoundingClientRect().top - toolbar.bottom
    ];
  }
  const rects = items.map((item) => item.getBoundingClientRect());
  const action = items[0].querySelector('button');
  const box = action?.getBoundingClientRect();
  const hit =
    box &&
    document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
  const controls = [
    ...root.querySelectorAll('button, input, a[href], [role="button"]')
  ]
    .filter(rendered)
    .map((node) => [
      node.tagName,
      node.type,
      node.getAttribute('role'),
      node.getAttribute('aria-label') ||
        (node.tagName === 'BUTTON' ? node.innerText : ''),
      node.disabled
    ]);
  const fonts = [...root.querySelectorAll('*')]
    .filter(
      (node) =>
        rendered(node) &&
        [...node.childNodes].some(
          (child) =>
            child.nodeType === Node.TEXT_NODE && child.textContent.trim()
        )
    )
    .map((node) => getComputedStyle(node).fontSize);
  return {
    headerMatchesSurface,
    headingGaps,
    heights: rects.map((rect) => rect.height),
    fonts,
    controls,
    completeRows: rects.filter(
      (rect) => rect.top >= top && rect.bottom <= bottom
    ).length,
    firstActionVisible: Boolean(hit && action.contains(hit)),
    overflow: Math.max(
      0,
      document.documentElement.scrollWidth - innerWidth,
      root.scrollWidth - root.clientWidth
    )
  };
}

function summarize({ heights, fonts, controls, ...metrics }) {
  const mean = heights.reduce((a, b) => a + b, 0) / heights.length;
  const variance =
    heights.reduce((sum, h) => sum + (h - mean) ** 2, 0) / heights.length;
  const counts = new Map();
  for (const f of fonts) counts.set(f, (counts.get(f) || 0) + 1);
  let entropy = 0;
  for (const count of counts.values()) {
    const p = count / fonts.length;
    entropy -= p * Math.log2(p);
  }
  return {
    ...metrics,
    rowCount: heights.length,
    meanHeight: mean,
    heightCV:
      heights.length > 1 && mean > 0 ? Math.sqrt(variance) / mean : null,
    fontEntropyBits: fonts.length ? entropy : null,
    controlCount: controls.length,
    controlSignature: createHash('sha256')
      .update(JSON.stringify(controls))
      .digest('hex')
  };
}

function compare(before, after) {
  const failures = [];
  if (after.overflow > 0) failures.push('unexpected horizontal overflow');
  if (!after.firstActionVisible)
    failures.push('first row action obscured');
  // These differences alone do not prove a task or a control is broken.
  const advisories = [];
  if (before.controlSignature !== after.controlSignature)
    advisories.push('control sequence changed; verify data and permissions');
  if (after.headerMatchesSurface === false)
    advisories.push('table header differs from surface');
  if (after.headingGaps) {
    const [above, below] = after.headingGaps;
    if (above !== below)
      advisories.push(`heading gaps differ: ${above}px / ${below}px`);
  }
  const delta = {};
  for (const key of [
    'completeRows',
    'meanHeight',
    'heightCV',
    'fontEntropyBits'
  ]) {
    if (Number.isFinite(before[key]) && Number.isFinite(after[key]))
      delta[key] = after[key] - before[key];
  }
  return { failures, advisories, delta };
}

async function verifyNavigation(page) {
  const [sources, main] = scenes;
  await page.locator(`${main.root} .data-model-panel__breadcrumb-link`).click();
  await page.waitForURL(
    (url) => url.pathname === sources.route && !url.searchParams.has('source')
  );
  await page.locator(`${sources.root} [data-row-key="main"] button`).click();
  await page.waitForURL((url) => url.pathname + url.search === main.route);
  await page.locator(main.root).locator(main.rows).first().waitFor();
}

async function run(repoRoot, playwright, mode) {
  if (!['baseline', 'compare'].includes(mode))
    throw new Error('Expected baseline or compare');
  const output = path.join(
    repoRoot,
    'tmp/test-governance/aesthetics/data-models'
  );
  fs.mkdirSync(output, { recursive: true });
  const baseline =
    mode === 'compare'
      ? JSON.parse(fs.readFileSync(path.join(output, 'baseline.json'), 'utf8'))
      : null;
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'model-ui-'));
  const storageState = path.join(temp, 'state.json');
  let session, browser;
  try {
    session = await openTemporaryConsoleSession({
      playwright,
      storageStatePath: storageState,
      apiBaseUrl: 'http://127.0.0.1:7800',
      ...loadRootCredentials({ repoRoot })
    });
    browser = await playwright.chromium.launch({ channel: 'chrome' });
    const report = {};
    for (const width of [1440, 390]) {
      const page = await browser.newPage({
        storageState,
        viewport: { width, height: 900 }
      });
      for (const scene of scenes) {
        const key = `${scene.name}-${width}`;
        await page.goto(`http://127.0.0.1:3100${scene.route}`);
        const root = page.locator(scene.root);
        await root.locator(scene.rows).first().waitFor();
        await root
          .locator('.ant-spin-spinning')
          .first()
          .waitFor({ state: 'hidden' });
        const metrics = summarize(await root.evaluate(measure, scene.rows));
        if (baseline && !baseline[key])
          throw new Error(`Missing baseline: ${key}`);
        report[key] = baseline
          ? { ...metrics, ...compare(baseline[key], metrics) }
          : metrics;
        const nodes = [
          { id: 'panel', selector: scene.root },
          { id: 'header', selector: `${scene.root} .ant-table-thead` },
          { id: 'heading', selector: `${scene.root} .data-model-panel__manager-head` },
          { id: 'title', selector: `${scene.root} [aria-current="page"]` },
          { id: 'toolbar', selector: `${scene.root} .data-model-panel__table-head` },
          { id: 'breadcrumb', selector: `${scene.root} .ant-breadcrumb` }
        ];
        await require('./visual-regions').capture(page, nodes, output, mode, key);
        console.log(key, JSON.stringify(report[key]));
      }
      await verifyNavigation(page);
      console.log(`PASS ${width}: main → sources → main`);
      await page.close();
    }
    fs.writeFileSync(
      path.join(output, `${mode}.json`),
      JSON.stringify(report, null, 2) + '\n'
    );
    if (Object.values(report).some((item) => item.failures?.length))
      throw new Error(`Check ${output}/compare.json`);
  } finally {
    try {
      await browser?.close();
    } finally {
      try {
        await session?.dispose();
      } finally {
        fs.rmSync(temp, { recursive: true, force: true });
      }
    }
  }
}

module.exports = { summarize, compare, run };
