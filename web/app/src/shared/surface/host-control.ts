// Private platform port. Never register this module with the block evaluator.
export type Pressure = 'moderate' | 'high' | 'critical';
export interface HostSnapshot {
  seq: number;
  documentId: number;
  state: {
    foreground: boolean;
    settingsVisible: boolean;
    resumeSeq: number;
    network: { online: boolean | null; networkSeq: number };
    memory: { pressure: Pressure | 'none'; pressureSeq: number };
  };
}
let snapshot: HostSnapshot | undefined;
export const hostState = () => snapshot;
const listeners = new Set<(value: HostSnapshot) => void>();
const backHandlers = new Set<() => boolean>();
const pressureHandlers = new Set<(level: Pressure) => void>();
function subscribe<T>(set: Set<T>, fn: T) {
  set.add(fn);
  return () => {
    set.delete(fn);
  };
}
export const subscribeHost = (fn: (value: HostSnapshot) => void) =>
  subscribe(listeners, fn);
export const registerHostBack = (fn: () => boolean) =>
  subscribe(backHandlers, fn);
export const subscribePressure = (fn: (level: Pressure) => void) =>
  subscribe(pressureHandlers, fn);

export function installHostControl(target: Window) {
  let port: MessagePort | undefined;
  let applied = 0;
  function close() {
    port?.close();
    port = undefined;
    snapshot = undefined;
    applied = 0;
  }
  function connect(e: MessageEvent) {
    const trustedOrigin =
      (e.source === null &&
        ['', 'null', target.location.origin].includes(e.origin)) ||
      (e.source === target &&
        target.location.origin !== 'null' &&
        e.origin === target.location.origin);
    if (
      target !== target.top ||
      !e.isTrusted ||
      !trustedOrigin ||
      e.data !== '1flowbase.host.v1' ||
      e.ports.length !== 1
    )
      return;
    e.stopImmediatePropagation?.();
    close();
    const local = e.ports[0];
    port = local;
    const post = (type: string, fields: object = {}) =>
      local.postMessage(
        JSON.stringify({
          type,
          protocolVersion: 1,
          documentId: snapshot?.documentId,
          ...fields
        })
      );
    local.onmessage = ({ data }) => {
      if (port !== local || typeof data !== 'string') return;
      let msg;
      try {
        msg = JSON.parse(data);
      } catch {
        return;
      }
      if (
        msg?.protocolVersion !== 1 ||
        !Number.isSafeInteger(msg.documentId) ||
        (snapshot && msg.documentId !== snapshot.documentId)
      )
        return;
      if (
        msg.type === 'app.back' &&
        snapshot &&
        Number.isSafeInteger(msg.requestId)
      ) {
        const handled = [...backHandlers].reverse().some((fn) => fn());
        post('app.back.result', { requestId: msg.requestId, handled });
        return;
      }
      const value = msg as HostSnapshot;
      const s = value.state;
      if (
        msg.type !== 'host.snapshot' ||
        !Number.isSafeInteger(value.seq) ||
        value.seq <= (snapshot?.seq ?? 0) ||
        typeof s?.foreground !== 'boolean' ||
        typeof s.settingsVisible !== 'boolean' ||
        !Number.isSafeInteger(s.network?.networkSeq) ||
        !Number.isSafeInteger(s.memory?.pressureSeq)
      )
        return;
      snapshot = value;
      const { pressure, pressureSeq } = s.memory;
      if (
        s.foreground &&
        !s.settingsVisible &&
        pressureSeq > applied &&
        ['moderate', 'high', 'critical'].includes(pressure)
      ) {
        for (const sweep of pressureHandlers) sweep(pressure as Pressure);
        applied = pressureSeq;
      }
      post('host.ack', { seq: value.seq, pressureSeq: applied });
      for (const changed of listeners) changed(value);
    };
    post('host.ready');
  }
  target.addEventListener('message', connect, true);
  target.addEventListener('pagehide', close);
  return () => {
    target.removeEventListener('message', connect, true);
    target.removeEventListener('pagehide', close);
    close();
  };
}
