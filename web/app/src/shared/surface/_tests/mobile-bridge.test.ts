import { expect, test, vi } from 'vitest';
import { installMobileBridge, mobile } from '../mobile-bridge';

test('mobile bridge accepts both WebView (null source) and GeckoView (top-window same-origin) handshakes', async () => {
  let connect!: (event: unknown) => void;
  const target = {
    top: null as unknown,
    location: { origin: 'https://flow.example' },
    addEventListener: (key: string, fn: typeof connect) => {
      if (key === 'message') connect = fn;
    },
    removeEventListener: vi.fn()
  };
  target.top = target;
  const dispose = installMobileBridge(target as unknown as Window);

  for (const invalid of [
    { source: target, origin: '' },
    { source: target, origin: 'https://evil.example' },
    { source: {}, origin: 'https://flow.example' },
    { isTrusted: false, source: target, origin: 'https://flow.example' }
  ]) {
    const port = { postMessage: vi.fn(), close: vi.fn(), onmessage: null };
    connect({
      isTrusted: true,
      data: '1flowbase.mobile.v1',
      ports: [port],
      ...invalid
    });
    expect(port.onmessage).toBeNull();
  }

  const geckoPort = {
    postMessage: vi.fn(),
    close: vi.fn(),
    onmessage: null as null | ((ev: { data: string }) => void)
  };
  connect({
    isTrusted: true,
    source: target,
    origin: 'https://flow.example',
    data: '1flowbase.mobile.v1',
    ports: [geckoPort]
  });
  expect(geckoPort.onmessage).toBeTypeOf('function');
  geckoPort.onmessage!({
    data: JSON.stringify({ capabilities: ['share', 'settings.open'] })
  });
  expect(mobile.supports('share')).toBe(true);
  expect(mobile.supports('camera.capture')).toBe(false);

  const call = mobile.settings.open();
  const payload = JSON.parse(geckoPort.postMessage.mock.calls[0][0]);
  expect(payload.method).toBe('settings.open');
  geckoPort.onmessage!({
    data: JSON.stringify({ id: payload.id, result: true })
  });
  await expect(call).resolves.toBe(true);

  dispose();
  expect(mobile.supports('share')).toBe(false);
});
