import { readFileSync } from 'node:fs';
import { runInNewContext } from 'node:vm';
import { gzipSync } from 'node:zlib';
import { expect, test } from 'vitest';
import { motionDocument } from '../sign-in-motion-document';
import { SIGN_IN_BUDGET } from '../sign-in-visual-boundary';

test('only the login document gets a self-starting animation before deferred runtime hints; no speculative form or visible tagline', async () => {
  const original = readFileSync('index.html', 'utf8').replace(
    '</head>',
    [
      '<style>.fixture-order { --proof-order: first; }</style>',
      '<style>.fixture-order { --proof-order: second; }</style>',
      '<link rel="stylesheet" crossorigin href="/assets/route.css"></head>'
    ].join('')
  );
  const page = await motionDocument(original, process.cwd(), [
    '<link rel="modulepreload" href="/deferred.js">'
  ]);
  const [head] = page.split('<body>');
  expect(head).not.toContain('href="/assets/route.css"');
  expect(
    [...head.matchAll(/<style>(\.fixture-order\{--proof-order:(\w+)\})<\/style>/gu)]
      .map((match) => match[2])
  ).toEqual(['first', 'second']);
  expect(page).not.toContain('<!--#');
  const opening = page.slice(
    page.indexOf('<body>'),
    page.indexOf('<div id="root">')
  );
  expect(original).not.toContain('sign-in-document-scene');
  expect(opening).toContain('data-hero-artwork');
  expect(opening).toMatch(/data-opening-brand="" hidden/);
  expect(opening).toContain('<canvas');
  expect(opening).toMatch(/class="auth-sign-in-footer" hidden/);
  expect(opening).toContain('Powered by 1flowbase');
  expect(opening).toContain('loading-state--compact');
  expect(opening).toContain('role="status"');
  expect(opening).not.toMatch(/<(?:form|input|button)\b/i);
  const motion = opening.match(/<script>([\s\S]+?)<\/script>/)?.[1] ?? '';
  expect(motion).toContain('requestAnimationFrame');
  expect(motion).toContain('mousemove');
  expect(motion).toContain('/api/public/system-metadata');
  expect(motion).not.toMatch(/\bimport\s*\(/);
  expect(motion).toContain('/api/console/session');
  expect(motion).toContain('/api/public/auth/login-entries');
  expect(page).not.toContain('data-css-hash');
  expect(page).not.toContain('application-bootstrap-shell');
  expect(page).not.toContain('data-document-skeleton');
  expect(page).toContain('application-bootstrap-failure');
  expect(original).toContain('application-bootstrap-shell');
  expect(Buffer.byteLength(page)).toBeLessThanOrEqual(SIGN_IN_BUDGET.htmlRaw);
  expect(gzipSync(page, { level: 9 }).byteLength).toBeLessThanOrEqual(
    SIGN_IN_BUDGET.htmlGzip
  );
  expect(opening).toMatch(
    /<template id="sign-in-next-resources">[\s\S]*?href="\/deferred.js"[\s\S]*?<\/template>/
  );
});

test('paints only a matching cached server theme before the application module', () => {
  const html = readFileSync('index.html', 'utf8');
  const script = html
    .split('</head>')[0]
    .match(/<script>([\s\S]*?)<\/script>/)?.[1];
  expect(script).toContain('1flowbase.ui.active_theme');
  const vars = { '--color-primary': '#7c3aed', '--bg-page': '#f5f7ff' };
  const seed = JSON.stringify({ id: 'violet' });
  const storage = new Map([
    ['1flowbase.ui.active_theme', seed],
    ['1flowbase.ui.active_theme_css', JSON.stringify([seed, vars])]
  ]);
  const applied = new Map<string, string>();
  const context = {
    localStorage: { getItem: (key: string) => storage.get(key) ?? null },
    document: {
      documentElement: {
        style: {
          setProperty: (name: string, value: string) => applied.set(name, value)
        }
      }
    }
  };
  runInNewContext(script!, context);
  expect(Object.fromEntries(applied)).toEqual(vars);
  applied.clear();
  storage.set('1flowbase.ui.active_theme', JSON.stringify({ id: 'new-theme' }));
  runInNewContext(script!, context);
  expect(applied.size).toBe(0);
  storage.set('1flowbase.ui.branding', JSON.stringify({ page_title: ' Team ', system_name: 'Fallback', logo_url: '/logo.PNG?v=2' }));
  const link = { href: '' };
  Object.assign(context.document, { querySelector: () => link });
  runInNewContext(script!, context);
  expect(context.document).toHaveProperty('title', 'Team');
  expect(link).toEqual({ href: '/logo.PNG?v=2' });
});
