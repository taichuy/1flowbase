const fs = require('node:fs');
const path = require('node:path');
const { createRequire } = require('node:module');

const {
  loadRootCredentials,
  openTemporaryConsoleSession,
} = require('./auth.js');
const { createConsoleCollector, writeEvidence } = require('./evidence.js');
const { waitForPageReady } = require('./readiness.js');
const {
  INLINE_SCRIPT_PREFIX,
  INLINE_STYLE_PREFIX,
  assignInlineArtifactPaths,
  assignLocalResourcePaths,
  buildMetaPayload,
  rewriteSnapshotHtml,
  writeSnapshotArtifacts,
} = require('./snapshot.js');

const DEFAULT_WEB_BASE_URL = 'http://127.0.0.1:3100';
const DEFAULT_API_BASE_URL = 'http://127.0.0.1:7800';
const DEFAULT_TIMEOUT = 15000;
const CHROMIUM_EXECUTABLE_ENV = 'PLAYWRIGHT_CHROMIUM_EXECUTABLE_PATH';
const MODES = new Set(['snapshot', 'open', 'login']);

function getRepoRoot() {
  return path.resolve(__dirname, '..', '..', '..');
}

function parseViewportSpec(raw) {
  const match = /^(\d+)x(\d+)(t?)$/iu.exec(String(raw ?? '').trim());
  if (!match) {
    throw new Error(`无效视口格式：${raw}（示例：1440x900 或 390x844t）`);
  }
  const width = Number.parseInt(match[1], 10);
  const height = Number.parseInt(match[2], 10);
  if (width <= 0 || height <= 0) {
    throw new Error(`视口宽高必须为正整数：${raw}`);
  }
  const touch = match[3].toLowerCase() === 't';
  return { width, height, isMobile: touch, hasTouch: touch };
}

function parseCliArgs(argv) {
  const options = {
    help: false,
    mode: 'snapshot',
    target: null,
    webBaseUrl: DEFAULT_WEB_BASE_URL,
    apiBaseUrl: DEFAULT_API_BASE_URL,
    outDir: null,
    headless: true,
    timeout: DEFAULT_TIMEOUT,
    account: null,
    password: null,
    waitForSelector: null,
    waitForUrl: null,
    viewport: null,
  };

  const args = [...argv];
  if (args.includes('-h') || args.includes('--help')) {
    return { ...options, help: true };
  }

  if (args[0] && MODES.has(args[0])) {
    options.mode = args.shift();
  }

  if (options.mode !== 'login' && args[0] && !args[0].startsWith('--')) {
    options.target = args.shift();
  }

  while (args.length > 0) {
    const arg = args.shift();
    const value = args[0];

    if (arg === '--web-base-url') {
      options.webBaseUrl = args.shift();
    } else if (arg === '--api-base-url') {
      options.apiBaseUrl = args.shift();
    } else if (arg === '--out-dir') {
      options.outDir = args.shift();
    } else if (arg === '--headless') {
      options.headless = value !== 'false' ? true : (args.shift(), false);
    } else if (arg === '--timeout') {
      options.timeout = Number.parseInt(args.shift(), 10);
    } else if (arg === '--account') {
      options.account = args.shift();
    } else if (arg === '--password') {
      options.password = args.shift();
    } else if (arg === '--wait-for-selector') {
      options.waitForSelector = args.shift();
    } else if (arg === '--wait-for-url') {
      options.waitForUrl = args.shift();
    } else if (arg === '--viewport') {
      options.viewport = parseViewportSpec(args.shift());
    } else {
      throw new Error(`未知参数：${arg}`);
    }
  }

  if (options.mode !== 'login' && !options.target) {
    throw new Error(`模式 ${options.mode} 需要提供目标路由或 URL`);
  }

  if (options.mode === 'open' && argv.includes('--headless') === false) {
    options.headless = false;
  }

  return options;
}

function resolveTargetUrl(webBaseUrl, target) {
  return /^https?:\/\//u.test(target) ? target : new URL(target, webBaseUrl).toString();
}

function createRunArtifacts({ repoRoot, mode, outDir, now = new Date() }) {
  if (mode === 'login') {
    return {
      runDir: null,
      metaPath: null,
      storageStatePath: null,
      htmlPath: null,
      screenshotPath: null,
      consoleLogPath: null,
    };
  }

  const timestamp = now.toISOString().replaceAll(':', '-').replaceAll('.', '-');
  const runDir = outDir
    ? path.resolve(repoRoot, outDir)
    : path.join(repoRoot, 'tmp', 'page-debug', timestamp);

  return {
    runDir,
    metaPath: path.join(runDir, 'meta.json'),
    storageStatePath: path.join(runDir, 'storage-state.json'),
    htmlPath: mode === 'snapshot' ? path.join(runDir, 'index.html') : null,
    screenshotPath: path.join(runDir, 'page.png'),
    consoleLogPath: path.join(runDir, 'console.ndjson'),
  };
}

function createSuccessResult({
  mode,
  requestedUrl,
  finalUrl,
  authenticated,
  readyState,
  artifacts,
  warnings,
}) {
  return {
    ok: true,
    mode,
    requestedUrl,
    finalUrl,
    authenticated,
    readyState,
    outputDir: artifacts.runDir,
    metaPath: artifacts.metaPath,
    storageStatePath: artifacts.storageStatePath,
    htmlPath: artifacts.htmlPath,
    screenshotPath: artifacts.screenshotPath,
    consoleLogPath: artifacts.consoleLogPath,
    warnings,
  };
}

function loadPlaywright(repoRoot) {
  const webRequire = createRequire(path.join(repoRoot, 'web', 'package.json'));
  return webRequire('playwright');
}

function buildChromiumLaunchOptions({ headless, env = process.env }) {
  const executablePath = env[CHROMIUM_EXECUTABLE_ENV]?.trim();

  return executablePath
    ? { headless, executablePath }
    : { headless };
}

function writeStdoutJson(payload) {
  process.stdout.write(`${JSON.stringify(payload)}\n`);
}

async function captureDomSnapshot(page) {
  return page.evaluate(
    ({ stylePrefix, scriptPrefix }) => {
      const px = (value) => Number.parseFloat(value) || 0;
      const isShown = (el) =>
        typeof el.checkVisibility === 'function'
          ? el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })
          : true;
      const describeEl = (el) => {
        const one = (node) =>
          node.tagName.toLowerCase() +
          (node.id
            ? `#${node.id}`
            : [...(node.classList ?? [])]
                .slice(0, 2)
                .map((cls) => `.${cls}`)
                .join(''));
        const parts = [];
        for (let cur = el; cur && cur !== document.body && parts.length < 3; cur = cur.parentElement) {
          parts.unshift(one(cur));
          if (cur.id) break;
        }
        return parts.join(' > ');
      };
      const scaleOf = (el) => {
        for (let cur = el; cur && cur !== document.documentElement; cur = cur.parentElement) {
          const style = getComputedStyle(cur);
          if (style.transform !== 'none' || style.scale !== 'none' || (style.zoom && style.zoom !== '1')) {
            const block = el.closest('*:not(a, span, em, strong, b, i, code, kbd, small, label)') ?? el;
            return block.offsetWidth > 0 ? block.getBoundingClientRect().width / block.offsetWidth : 1;
          }
        }
        return 1;
      };

      // Style-neutral physical geometry probe (advisory only; zero corner/radius opinion).
      const cjkRe = /[\u2E80-\u2FDF\u3040-\u30FF\u3100-\u312F\u3400-\u4DBF\u4E00-\u9FFF\uF900-\uFAFF]/u;
      const smallText = [];
      const seenText = new Set();
      if (document.body && typeof document.createTreeWalker === 'function') {
        const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
        for (let node = walker.nextNode(); node; node = walker.nextNode()) {
          const text = (node.textContent || '').trim();
          const el = node.parentElement;
          if (!text || !el || el.closest('script,style,noscript,template') || !isShown(el)) continue;
          const rect = el.getBoundingClientRect();
          if (rect.width < 2 || rect.height < 2) continue;
          const renderedSize = px(getComputedStyle(el).fontSize) * (el instanceof SVGElement ? 1 : scaleOf(el));
          const floor = cjkRe.test(text) ? 12 : 10;
          const key = `${describeEl(el)}|${renderedSize.toFixed(1)}`;
          if (renderedSize < floor - 0.05 && !seenText.has(key)) {
            seenText.add(key);
            smallText.push({
              element: describeEl(el),
              renderedPx: Number(renderedSize.toFixed(1)),
              floorPx: floor,
              sample: text.slice(0, 32),
            });
          }
        }
      }

      const occludedControls = [];
      const compactTargets = [];
      const selector =
        'a[href], button, input:not([type=hidden]), select, textarea, [role=button], [role=tab], [role=switch]';
      for (const el of document.querySelectorAll(selector)) {
        if (
          el.disabled ||
          el.getAttribute('aria-disabled') === 'true' ||
          el.closest('[inert]') ||
          !isShown(el) ||
          getComputedStyle(el).pointerEvents === 'none'
        ) {
          continue;
        }
        if (el.tagName === 'A' && getComputedStyle(el).display === 'inline') continue;
        const rect = el.getBoundingClientRect();
        if (rect.width < 2 || rect.height < 2) continue;
        if (rect.bottom <= 0 || rect.right <= 0 || rect.top >= window.innerHeight || rect.left >= window.innerWidth) {
          continue;
        }
        if (rect.width < 20 || rect.height < 20) {
          compactTargets.push({
            element: describeEl(el),
            box: `${Math.round(rect.width)}x${Math.round(rect.height)}`,
          });
        }
        const cx = Math.min(window.innerWidth - 1, Math.max(1, (rect.left + rect.right) / 2));
        const cy = Math.min(window.innerHeight - 1, Math.max(1, (rect.top + rect.bottom) / 2));
        const hit = typeof document.elementFromPoint === 'function' ? document.elementFromPoint(cx, cy) : null;
        const labels = [...(el.labels ?? [])];
        if (
          hit &&
          hit !== el &&
          !el.contains(hit) &&
          !hit.contains(el) &&
          !labels.some((label) => label === hit || label.contains(hit))
        ) {
          occludedControls.push({
            element: describeEl(el),
            coveredBy: describeEl(hit),
          });
        }
      }

      const docEl = document.documentElement;
      const horizontalOverflowPx = Math.max(0, Math.round(docEl.scrollWidth - docEl.clientWidth));
      const advisoryDiagnostics = {
        level: 'advisory',
        viewport: { width: window.innerWidth, height: window.innerHeight },
        horizontalOverflow: horizontalOverflowPx > 1,
        horizontalOverflowPx,
        smallTextCount: smallText.length,
        occludedControlCount: occludedControls.length,
        compactTargetCount: compactTargets.length,
        samples: {
          smallText: smallText.slice(0, 10),
          occludedControls: occludedControls.slice(0, 10),
          compactTargets: compactTargets.slice(0, 10),
        },
      };

      const clone = document.documentElement.cloneNode(true);
      const ownerDocument = clone.ownerDocument || document;
      const inlineStyles = [];
      const inlineScripts = [];

      clone.querySelectorAll('style').forEach((node, index) => {
        const placeholder = `${stylePrefix}${index + 1}__`;
        inlineStyles.push({ placeholder, content: node.textContent || '' });
        const link = ownerDocument.createElement('link');
        link.setAttribute('rel', 'stylesheet');
        link.setAttribute('href', placeholder);
        node.replaceWith(link);
      });

      clone.querySelectorAll('script:not([src])').forEach((node, index) => {
        const placeholder = `${scriptPrefix}${index + 1}__`;
        inlineScripts.push({ placeholder, content: node.textContent || '' });
        const script = ownerDocument.createElement('script');
        script.setAttribute('src', placeholder);
        node.replaceWith(script);
      });

      return {
        html: '<!DOCTYPE html>\n' + clone.outerHTML,
        inlineStyles,
        inlineScripts,
        advisoryDiagnostics,
      };
    },
    {
      stylePrefix: INLINE_STYLE_PREFIX,
      scriptPrefix: INLINE_SCRIPT_PREFIX,
    }
  );
}

function writeMetaFile(metaPath, meta) {
  fs.writeFileSync(metaPath, JSON.stringify(meta, null, 2) + '\n', 'utf8');
}

async function runPageDebug(options, deps = {}) {
  const repoRoot = deps.repoRoot || getRepoRoot();
  const playwright = deps.playwright || loadPlaywright(repoRoot);
  const resolveCredentials = deps.loadRootCredentials || loadRootCredentials;
  const emitStdout = deps.writeStdoutJson || writeStdoutJson;
  const createTemporarySession = deps.openTemporaryConsoleSession || openTemporaryConsoleSession;
  const credentials = resolveCredentials({
    repoRoot,
    accountOverride: options.account,
    passwordOverride: options.password,
  });
  const artifacts = createRunArtifacts({
    repoRoot,
    mode: options.mode,
    outDir: options.outDir,
  });
  const warnings = [];

  if (artifacts.runDir) {
    fs.mkdirSync(artifacts.runDir, { recursive: true });
  }

  if (options.mode === 'login') {
    const temporarySession = await createTemporarySession({
      playwright,
      apiBaseUrl: options.apiBaseUrl,
      account: credentials.account,
      password: credentials.password,
      storageStatePath: null,
    });
    const result = createSuccessResult({
      mode: 'login',
      requestedUrl: null,
      finalUrl: null,
      authenticated: true,
      readyState: 'authenticated_only',
      artifacts,
      warnings,
    });
    await temporarySession.dispose();
    emitStdout(result);
    return result;
  }

  const temporarySession = await createTemporarySession({
    playwright,
    apiBaseUrl: options.apiBaseUrl,
    account: credentials.account,
    password: credentials.password,
    storageStatePath: artifacts.storageStatePath,
  });

  let browser = null;
  let keepBrowserOpen = options.mode === 'open';

  try {
    browser = await playwright.chromium.launch(
      buildChromiumLaunchOptions({ headless: options.headless })
    );
    if (keepBrowserOpen) {
      browser.once('disconnected', () => {
        void temporarySession.dispose().catch((error) => {
          process.stderr.write(
            `[1flowbase-page-debug] 临时 console session 回收失败：${error instanceof Error ? error.message : String(error)}\n`
          );
        });
      });
    }
    const contextOptions = { storageState: artifacts.storageStatePath };
    if (options.viewport) {
      contextOptions.viewport = {
        width: options.viewport.width,
        height: options.viewport.height,
      };
      if (options.viewport.isMobile) {
        contextOptions.isMobile = true;
        contextOptions.hasTouch = true;
      }
    }
    const context = await browser.newContext(contextOptions);
    const page = await context.newPage();
    const collector = createConsoleCollector();
    const resourceRecords = [];
    const resourceTasks = new Set();

    collector.attach(page);
    page.on('response', (response) => {
      const captureTask = (async () => {
        const resourceType = response.request().resourceType();
        if (!['stylesheet', 'script'].includes(resourceType) || !response.ok()) {
          return;
        }

        try {
          resourceRecords.push({
            kind: resourceType,
            originalUrl: response.url(),
            body: await response.text(),
          });
        } catch (error) {
          warnings.push(
            `capture_response_failed:${response.url()}:${error instanceof Error ? error.message : String(error)}`
          );
        }
      })();

      resourceTasks.add(captureTask);
      captureTask.finally(() => {
        resourceTasks.delete(captureTask);
      });
    });

    const requestedUrl = resolveTargetUrl(options.webBaseUrl, options.target);
    await page.goto(requestedUrl, {
      waitUntil: 'domcontentloaded',
      timeout: options.timeout,
    });

    const ready = await waitForPageReady({
      page,
      requestedUrl: options.target,
      waitForUrl: options.waitForUrl,
      waitForSelector: options.waitForSelector,
      timeout: options.timeout,
    });

    await Promise.allSettled([...resourceTasks]);

    await writeEvidence({
      page,
      screenshotPath: artifacts.screenshotPath,
      consoleLogPath: artifacts.consoleLogPath,
      collector,
    });

    if (options.mode === 'snapshot') {
      const externalRecords = assignLocalResourcePaths(resourceRecords);
      const externalStyles = externalRecords.filter((entry) => entry.kind === 'stylesheet');
      const externalScripts = externalRecords.filter((entry) => entry.kind === 'script');
      const domSnapshot = await captureDomSnapshot(page);
      const inlineArtifacts = assignInlineArtifactPaths({
        inlineStyles: domSnapshot.inlineStyles,
        inlineScripts: domSnapshot.inlineScripts,
        externalStyles,
        externalScripts,
      });
      const html = rewriteSnapshotHtml(domSnapshot.html, {
        externalStyles,
        externalScripts,
        inlineStyles: inlineArtifacts.inlineStyles,
        inlineScripts: inlineArtifacts.inlineScripts,
      });
      const meta = buildMetaPayload({
        requestedUrl: options.target,
        finalUrl: ready.finalUrl,
        webBaseUrl: options.webBaseUrl,
        apiBaseUrl: options.apiBaseUrl,
        account: credentials.account,
        readyState: ready.readyState,
        storageStatePath: artifacts.storageStatePath,
        screenshotPath: artifacts.screenshotPath,
        consoleLogPath: artifacts.consoleLogPath,
        consoleEntries: collector.entries,
        resources: [...externalRecords, ...inlineArtifacts.inlineStyles, ...inlineArtifacts.inlineScripts],
        warnings,
        advisoryDiagnostics: domSnapshot.advisoryDiagnostics ?? null,
      });

      writeSnapshotArtifacts({
        runDir: artifacts.runDir,
        htmlPath: artifacts.htmlPath,
        metaPath: artifacts.metaPath,
        html,
        meta,
        externalStyles,
        externalScripts,
        inlineStyles: inlineArtifacts.inlineStyles,
        inlineScripts: inlineArtifacts.inlineScripts,
      });
    } else {
      writeMetaFile(
        artifacts.metaPath,
        buildMetaPayload({
          requestedUrl: options.target,
          finalUrl: ready.finalUrl,
          webBaseUrl: options.webBaseUrl,
          apiBaseUrl: options.apiBaseUrl,
          account: credentials.account,
          readyState: ready.readyState,
          storageStatePath: artifacts.storageStatePath,
          screenshotPath: artifacts.screenshotPath,
          consoleLogPath: artifacts.consoleLogPath,
          consoleEntries: collector.entries,
          resources: [],
          warnings,
        })
      );
    }

    const result = createSuccessResult({
      mode: options.mode,
      requestedUrl: options.target,
      finalUrl: ready.finalUrl,
      authenticated: true,
      readyState: ready.readyState,
      artifacts,
      warnings,
    });

    if (!keepBrowserOpen) {
      try {
        await browser.close();
      } finally {
        browser = null;
        await temporarySession.dispose();
      }
    }
    emitStdout(result);
    return result;
  } catch (error) {
    keepBrowserOpen = false;
    throw error;
  } finally {
    if (!keepBrowserOpen) {
      try {
        if (browser) {
          await browser.close();
        }
      } finally {
        await temporarySession.dispose();
      }
    }
  }
}

async function main(argv = process.argv.slice(2)) {
  const options = parseCliArgs(argv);
  if (options.help) {
    process.stdout.write('用法：node scripts/node/page-debug/cli.js [snapshot|open|login] <route-or-url>\n');
    return 0;
  }

  const result = await runPageDebug(options);
  return result.ok ? 0 : 1;
}

module.exports = {
  buildChromiumLaunchOptions,
  DEFAULT_API_BASE_URL,
  DEFAULT_TIMEOUT,
  DEFAULT_WEB_BASE_URL,
  createRunArtifacts,
  createSuccessResult,
  getRepoRoot,
  loadPlaywright,
  main,
  parseCliArgs,
  resolveTargetUrl,
  runPageDebug,
  writeStdoutJson,
};
