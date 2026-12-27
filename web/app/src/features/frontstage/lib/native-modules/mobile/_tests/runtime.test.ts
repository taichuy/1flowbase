import { compileNativeReactComponent } from '@1flowbase/page-runtime';
import { afterEach, expect, test, vi } from 'vitest';
import { evaluateFrontstageReactArtifact } from '../../modal/evaluator';
import { createFrontstageNativeReactModuleRegistry } from '../../registry';
import { installMobileBridge, mobile } from '../runtime';

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  vi.useRealTimers();
});

function host(main = true) {
  const listeners = new Map<string, EventListener>();
  const target = {
    get top(): object {
      return main ? this : window;
    },
    location: window.location,
    addEventListener: (key: string, fn: EventListener) =>
      listeners.set(key, fn),
    removeEventListener: (key: string) => listeners.delete(key)
  };
  dispose = installMobileBridge(target as unknown as Window);
  function connect(fields = {}) {
    const sent: string[] = [];
    const port = {
      postMessage: (data: string) => sent.push(data),
      close: vi.fn(),
      onmessage: null as ((event: { data: unknown }) => void) | null
    };
    listeners.get('message')?.({
      isTrusted: true,
      source: null,
      origin: '',
      data: '1flowbase.mobile.v1',
      ports: [port],
      ...fields
    } as unknown as MessageEvent);
    const receive = port.onmessage;
    return {
      port,
      sent,
      reply: (value: unknown) => receive?.({ data: JSON.stringify(value) }),
      raw: (data: unknown) => receive?.({ data })
    };
  }
  return {
    connect,
    hide: () => listeners.get('pagehide')?.(new Event('pagehide'))
  };
}

const capabilities = ['share', 'camera.capture', 'settings.open'];

test('compiles and resolves the named mobile import without Android', async () => {
  const registry = createFrontstageNativeReactModuleRegistry();
  const compiled = compileNativeReactComponent(
    `
    import React from 'react';
    import { mobile } from '@1flowbase/mobile';
    export default function Block() {
      return <button disabled={!mobile.supports('share')} onClick={() => mobile.share({ text: 'ok' })} />;
    }`,
    registry.definitions
  );
  if (!compiled.ok) throw new Error(JSON.stringify(compiled.diagnostics));
  const evaluated = await evaluateFrontstageReactArtifact(
    compiled.artifact,
    registry
  );
  expect(evaluated.ok).toBe(true);
});

test('rejects subframes, web senders and synthetic or malformed handshakes', async () => {
  host(false).connect().reply({ capabilities });
  expect(mobile.supports('share')).toBe(false);
  dispose?.();
  const { connect } = host();
  for (const fields of [
    { source: window },
    { isTrusted: false },
    { origin: 'https://other.example' },
    { data: '1flowbase.mobile.v2' },
    { ports: [] },
    { ports: [{}, {}] }
  ]) {
    connect(fields).reply({ capabilities });
    expect(mobile.supports('share')).toBe(false);
  }
  await expect(mobile.settings.open()).rejects.toThrow();
});

test('uses JSON strings, capability snapshots and per-id out-of-order replies', async () => {
  const { reply, raw, sent } = host().connect();
  raw({ capabilities });
  raw('bad json');
  expect(mobile.supports('share')).toBe(false);
  reply({ capabilities: ['share'] });
  expect(mobile.supports('share')).toBe(true);
  await expect(mobile.camera.capture()).rejects.toThrow();
  reply({ capabilities });
  const share = mobile.share({ text: 'hello' });
  const photo = mobile.camera.capture();
  const settings = mobile.settings.open();
  const requests = sent.map((data) => JSON.parse(data));
  expect(requests).toEqual(
    capabilities.map((method) => ({
      id: expect.any(String),
      method,
      params: method === 'share' ? { text: 'hello' } : {}
    }))
  );
  const ids = requests.map((request) => request.id);
  expect(new Set(ids).size).toBe(3);
  const jpeg = 'data:image/jpeg;base64,/9j/';
  reply({ id: ids[2], error: 'denied' });
  reply({ id: ids[1], result: jpeg });
  reply({ id: ids[0], result: true });
  await expect(settings).rejects.toThrow('denied');
  await expect(photo).resolves.toBe(jpeg);
  await expect(share).resolves.toBe(true);
  const invalid = mobile.camera.capture();
  reply({ id: JSON.parse(sent[3]!).id, result: true });
  await expect(invalid).rejects.toThrow();
});

test('timeout, replacement and pagehide retire requests and ignore stale messages', async () => {
  vi.useFakeTimers();
  const { connect, hide } = host();
  const first = connect();
  first.reply({ capabilities });
  const timeout = expect(mobile.settings.open()).rejects.toThrow(/timeout/i);
  vi.runAllTimers();
  await timeout;
  const pending = mobile.camera.capture();
  const second = connect();
  await expect(pending).rejects.toThrow();
  first.reply({ capabilities });
  expect(mobile.supports('share')).toBe(false);
  second.reply({ capabilities });
  const last = mobile.settings.open();
  hide();
  await expect(last).rejects.toThrow();
  expect(second.port.close).toHaveBeenCalled();
  expect(mobile.supports('share')).toBe(false);
  expect(vi.getTimerCount()).toBe(0);
});
