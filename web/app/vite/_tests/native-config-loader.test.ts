import { execFileSync } from 'node:child_process';
import { expect, test } from 'vitest';

test('the native loader resolves the app config and its public sign-in plugin', () => {
  // Start plain Node, not the Vitest module runner or an inherited preload.
  const names = execFileSync(
    process.execPath,
    [
      '--input-type=module',
      '-e',
      `
    import { loadConfigFromFile } from 'vite';
    const { config } = await loadConfigFromFile(
      { command: 'build', mode: 'production' }, 'vite.config.ts',
      process.cwd(), 'info', undefined, 'native'
    );
    console.log(JSON.stringify(config.plugins.flat(Infinity).map(plugin => plugin.name)));
  `
    ],
    {
      cwd: process.cwd(),
      encoding: 'utf8',
      env: { ...process.env, NODE_OPTIONS: '' }
    }
  );
  expect(JSON.parse(names)).toContain('1flowbase-public-sign-in');
});
