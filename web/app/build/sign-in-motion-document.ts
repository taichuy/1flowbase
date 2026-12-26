import { readFileSync } from 'node:fs';
import path from 'node:path';
import { build, createServer } from 'vite';
import { publicSignInPlugin } from './public-sign-in.ts';
import { documentSceneId } from '../src/features/auth/components/hero/document-motion.ts';

async function renderDocumentScene(root: string): Promise<string> {
  // generateBundle runs in the client build environment, which has no SSR module
  // runner. Use a config-free, non-listening server only to evaluate the TSX scene.
  const renderer = await createServer({
    configFile: false,
    root,
    server: { middlewareMode: true, hmr: false, watch: null },
    optimizeDeps: { noDiscovery: true }
  });
  try {
    const { renderOpeningScene } = await renderer.ssrLoadModule(
      '/build/sign-in/opening-scene.tsx'
    );
    return renderOpeningScene();
  } finally {
    await renderer.close();
  }
}

export function openingStyles(root: string) {
  const frameCSS = readFileSync(
    path.join(root, 'src/features/auth/pages/sign-in-frame.css'),
    'utf8'
  );
  const loadingCSS = readFileSync(
    path.join(
      root,
      'src/features/auth/components/anonymous-loading/anonymous-loading.css'
    ),
    'utf8'
  );
  return `${frameCSS}\n${loadingCSS}`;
}

// Build the real scene's input/drawing loop as a closed graph: no React, theme,
// router or deferred UI dependency. Auth discovery starts in the same HTML wave.
export async function motionDocument(
  html: string,
  root: string,
  hints: string[]
) {
  const result = await build({
    configFile: false,
    publicDir: false,
    root,
    logLevel: 'silent',
    plugins: [publicSignInPlugin(root)],
    build: {
      write: false,
      copyPublicDir: false,
      lib: {
        entry: path.join(
          root,
          'src/features/auth/components/hero/start-document-motion.ts'
        ),
        formats: ['iife'],
        name: 'SignInDocumentMotion'
      }
    }
  });
  const output = Array.isArray(result) ? result[0] : result;
  if (
    !('output' in output) ||
    output.output.length !== 1 ||
    output.output[0].type !== 'chunk' ||
    output.output[0].imports.length ||
    output.output[0].dynamicImports.length
  )
    throw new Error('Document motion must be one self-contained script');
  // preprocessCSS is deliberately non-minifying in Vite 8.3. Use the public
  // build pipeline so inline CSS receives the same target-aware minifier as
  // emitted styles, without importing a transitive dependency or trimming CSS.
  const styleId = path.join(root, 'sign-in-opening.css');
  const minifyStyle = async (css: string) => {
    const result = await build({
      configFile: false,
      root,
      publicDir: false,
      logLevel: 'silent',
      plugins: [
        {
          name: '1flowbase-opening-css',
          resolveId: (id) => (id === styleId ? styleId : undefined),
          load: (id) => (id === styleId ? css : undefined)
        }
      ],
      build: {
        write: false,
        copyPublicDir: false,
        cssMinify: 'lightningcss',
        rolldownOptions: { input: styleId }
      }
    });
    const output = Array.isArray(result) ? result[0] : result;
    if (!('output' in output))
      throw new Error('Opening CSS build missing output');
    const style = output.output.find(
      (item) => item.type === 'asset' && item.fileName.endsWith('.css')
    );
    if (!style || style.type !== 'asset')
      throw new Error('Opening CSS build missing stylesheet');
    return { code: String(style.source).trimEnd() };
  };
  const documentCSS = `
    #${documentSceneId} { color: #16211d; font: 14px/1.5714285714285714 'IBM Plex Sans', 'Segoe UI', sans-serif }
    #${documentSceneId} * { box-sizing: border-box }
    #${documentSceneId} ~ #root { display: none }
    [data-opening-brand]:not([hidden]) { display: contents }
  `;
  const [styles, openingScene] = await Promise.all([
    minifyStyle(`${openingStyles(root)}\n${documentCSS}`),
    renderDocumentScene(root)
  ]);
  let scene = openingScene;
  // Hero's existing inline style literal has the same CSS-parser minification;
  // markup, geometry, keyframes and animation ownership remain unchanged.
  for (const match of [...scene.matchAll(/<style>([\s\S]*?)<\/style>/gu)]) {
    scene = scene.replace(
      match[0],
      `<style>${(await minifyStyle(match[1])).code}</style>`
    );
  }
  // The opening owns the loading skeleton; the hidden generic entry skeleton
  // is redundant. Keep base/reset and failure/retry styles for load failures.
  html = html
    .replace(
      /<style\s+data-document-(?:skeleton|opening)(?:="")?[^>]*>[\s\S]*?<\/style>/gu,
      ''
    )
    .replace(
      /<!-- document-skeleton:start -->[\s\S]*?<!-- document-skeleton:end -->/gu,
      ''
    );
  for (const match of [...html.matchAll(/<style>([\s\S]*?)<\/style>/gu)]) {
    html = html.replace(
      match[0],
      `<style>${(await minifyStyle(match[1])).code}</style>`
    );
  }
  // Vite's generated head hints belong to stage two; the static scene carries its own CSS.
  const deferred: string[] = [];
  const document = html.replace(
    /<link rel="(?:modulepreload|stylesheet)"[^>]*>/g,
    (link) => {
      deferred.push(link);
      return '';
    }
  );
  return document
    .replace('</head>', () => `<style>${styles.code}</style></head>`)
    .replace(
      '<body>',
      () =>
        `<body>${scene}<template id="sign-in-next-resources">${[...deferred, ...hints].join('\n')}</template><script>${output.output[0].code.replace(/<\/script/gi, '<\\/script')};document.head.append(document.getElementById('sign-in-next-resources').content)</script>`
    );
}
