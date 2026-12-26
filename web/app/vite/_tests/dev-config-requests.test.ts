import { createServer } from 'node:http';
import { expect, test } from 'vitest';
import { devConfigRequestGuard } from '../dev-runtime';

test('rejects config reads before transformation, preserving modules, HMR and proxied resources', async () => {
  const guard = devConfigRequestGuard(['/api', '/v1']);
  const server = createServer((req, res) => {
    guard(req, res, () => res.end('next'));
  });
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve));
  try {
    const address = server.address();
    if (!address || typeof address === 'string')
      throw new Error('missing port');
    const base = `http://127.0.0.1:${address.port}`;
    for (const path of [
      '/vite.config.js',
      '/vite.config.ts?raw',
      '/@fs/project/web/vite.config.mjs?import',
      '/%76ite.config.cts',
      '/.env',
      '/.env.local?raw'
    ]) {
      const response = await fetch(base + path);
      expect(response.status, path).toBe(404);
      expect(await response.text()).toBe('');
    }
    for (const path of [
      '/src/main.tsx',
      '/src/vite.config.test.ts',
      '/@vite/client',
      '/src/component.ts?file=vite.config.js',
      '/api/files/.env',
      '/v1/vite.config.js',
      '/__1flowbase_dev_ready',
      '/src/%invalid.ts'
    ]) {
      expect(await (await fetch(base + path)).text(), path).toBe('next');
    }
  } finally {
    server.close();
  }
});
