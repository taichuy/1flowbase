type Capability = 'share' | 'camera.capture' | 'settings.open';
type Result = true | string;
const REQUEST_TIMEOUT_MS = 120_000;

let port: MessagePort | undefined;
let sequence = 0;
const capabilities = new Set<string>();
const pending = new Map<
  string,
  {
    method: Capability;
    timer: number;
    resolve: (result: Result) => void;
    reject: (error: unknown) => void;
  }
>();

function take(id: string) {
  const request = pending.get(id);
  if (request) {
    pending.delete(id);
    window.clearTimeout(request.timer);
  }
  return request;
}

function disconnect() {
  if (port) {
    port.onmessage = null;
    port.close();
    port = undefined;
  }
  capabilities.clear();
  for (const id of pending.keys()) {
    take(id)?.reject(new Error('Mobile host disconnected'));
  }
}

function receive(data: unknown) {
  if (typeof data !== 'string') return;
  let message: unknown;
  try {
    message = JSON.parse(data);
  } catch {
    return;
  }
  if (!message || typeof message !== 'object') return;
  if ('capabilities' in message) {
    const list = message.capabilities;
    if (!Array.isArray(list) || !list.every((item) => typeof item === 'string'))
      return;
    capabilities.clear();
    for (const item of list) capabilities.add(item);
    return;
  }
  if (!('id' in message) || typeof message.id !== 'string') return;
  const request = take(message.id);
  if (!request) return;
  if ('error' in message && typeof message.error === 'string') {
    request.reject(new Error(message.error));
    return;
  }
  const result = 'result' in message ? message.result : undefined;
  if (request.method === 'camera.capture') {
    if (
      typeof result === 'string' &&
      /^data:image\/jpeg;base64,[A-Za-z0-9+/]+={0,2}$/u.test(result)
    ) {
      request.resolve(result);
      return;
    }
  } else if (result === true) {
    request.resolve(true);
    return;
  }
  request.reject(new Error('Invalid mobile response'));
}

export function installMobileBridge(target: Window) {
  function connect(event: MessageEvent) {
    // WebView posts with source === null; GeckoView built-in extension posts from top window with exact origin.
    const trustedOrigin =
      (event.source === null &&
        ['', 'null', target.location.origin].includes(event.origin)) ||
      (event.source === target &&
        target.location.origin !== 'null' &&
        event.origin === target.location.origin);
    if (
      target !== target.top ||
      !event.isTrusted ||
      !trustedOrigin ||
      event.data !== '1flowbase.mobile.v1' ||
      event.ports.length !== 1
    )
      return;
    const channel = event.ports[0];
    disconnect();
    port = channel;
    channel.onmessage = ({ data }) => {
      if (channel === port) receive(data);
    };
  }
  target.addEventListener('message', connect);
  target.addEventListener('pagehide', disconnect);
  return () => {
    target.removeEventListener('message', connect);
    target.removeEventListener('pagehide', disconnect);
    disconnect();
  };
}

function request(method: 'camera.capture', params: object): Promise<string>;
function request(
  method: 'share' | 'settings.open',
  params: object
): Promise<true>;
function request(method: Capability, params: object): Promise<Result> {
  return new Promise((resolve, reject) => {
    if (!port || !capabilities.has(method)) {
      reject(new Error(`Mobile capability unavailable: ${method}`));
      return;
    }
    const id = String(++sequence);
    const timer = window.setTimeout(() => {
      take(id)?.reject(new Error(`Mobile request timeout: ${method}`));
    }, REQUEST_TIMEOUT_MS);
    pending.set(id, { method, timer, resolve, reject });
    try {
      port.postMessage(JSON.stringify({ id, method, params }));
    } catch (error) {
      take(id)?.reject(error);
    }
  });
}

export const mobile = Object.freeze({
  supports: (method: Capability) => capabilities.has(method),
  share: async ({ text }: { text: string }) => {
    if (typeof text !== 'string') throw new TypeError('Expected share text');
    return request('share', { text });
  },
  camera: Object.freeze({ capture: () => request('camera.capture', {}) }),
  settings: Object.freeze({ open: () => request('settings.open', {}) })
});
