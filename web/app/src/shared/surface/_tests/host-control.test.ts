import { expect, test, vi } from 'vitest';
import {
  installHostControl,
  hostState,
  registerHostBack,
  subscribePressure
} from '../host-control';
test('private port accepts ordered snapshots, acks pressure once and handles back', () => {
  let connect!: (event: unknown) => void;
  const target = {
    top: null as unknown,
    location: window.location,
    addEventListener: (key: string, fn: typeof connect) => {
      if (key === 'message') connect = fn;
    },
    removeEventListener: vi.fn()
  };
  target.top = target;
  const dispose = installHostControl(target as unknown as Window);
  const port = {
    postMessage: vi.fn(),
    close: vi.fn(),
    onmessage: null as null | ((ev: { data: string }) => void)
  };
  const message = {
    isTrusted: true,
    origin: '',
    source: null,
    data: '1flowbase.host.v1',
    ports: [port]
  };
  connect({ ...message, isTrusted: false });
  expect(port.onmessage).toBeNull();
  connect(message);
  const send = (data: object) =>
    port.onmessage!({
      data: JSON.stringify({ protocolVersion: 1, documentId: 8, ...data })
    });
  const pressure = vi.fn();
  const stop = subscribePressure(pressure);
  const snapshot = {
    type: 'host.snapshot',
    state: {
      foreground: true,
      settingsVisible: false,
      network: { online: true, networkSeq: 1 },
      memory: { pressure: 'high', pressureSeq: 1 }
    }
  };
  send({ ...snapshot, seq: 2 });
  send({ ...snapshot, seq: 1 });
  send({ ...snapshot, seq: 3 });
  send({ ...snapshot, seq: 4, documentId: 7 });
  expect(hostState()?.seq).toBe(3);
  expect(pressure).toHaveBeenCalledTimes(1);
  const back = vi.fn(() => true);
  const off = registerHostBack(back);
  send({ type: 'app.back', requestId: 9 });
  expect(back).toHaveBeenCalledOnce();
  expect(JSON.parse(port.postMessage.mock.lastCall![0])).toMatchObject({
    requestId: 9,
    handled: true
  });
  off();
  stop();
  dispose();
  expect(hostState()).toBeUndefined();
});

test('accepts same-origin top-window handshake (GeckoView) and rejects forged/cross-origin sources', () => {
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
  const dispose = installHostControl(target as unknown as Window);

  const rejectedPorts = [
    { source: target, origin: '' },
    { source: target, origin: 'null' },
    { source: target, origin: 'https://evil.example' },
    { source: {}, origin: 'https://flow.example' }
  ];
  for (const variant of rejectedPorts) {
    const port = { postMessage: vi.fn(), close: vi.fn(), onmessage: null };
    connect({
      isTrusted: true,
      data: '1flowbase.host.v1',
      ports: [port],
      ...variant
    });
    expect(port.onmessage).toBeNull();
  }

  const accepted = { postMessage: vi.fn(), close: vi.fn(), onmessage: null };
  connect({
    isTrusted: true,
    source: target,
    origin: 'https://flow.example',
    data: '1flowbase.host.v1',
    ports: [accepted]
  });
  expect(accepted.onmessage).toBeTypeOf('function');
  expect(JSON.parse(accepted.postMessage.mock.calls[0][0])).toMatchObject({
    type: 'host.ready',
    protocolVersion: 1
  });
  dispose();
});
