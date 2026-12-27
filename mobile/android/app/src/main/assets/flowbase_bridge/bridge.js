// pageshow follows module bootstrap and runs again on back/forward cache restore.
window.addEventListener('pageshow', () => {
  const native = browser.runtime.connectNative('flowbase_host');
  const ports = new Map();

  native.onMessage.addListener(({ channel, origin, data }) => {
    if (origin === location.origin) {
      const { port1, port2 } = new MessageChannel();
      ports.set(channel, port1);
      port1.onmessage = (event) => {
        if (typeof event.data === 'string') native.postMessage({ channel, data: event.data });
      };
      window.postMessage(`1flowbase.${channel}.v1`, origin, [port2]);
    } else {
      ports.get(channel)?.postMessage(data);
    }
  });

  function close() {
    for (const port of ports.values()) port.close();
    ports.clear();
  }
  native.onDisconnect.addListener(close);
  window.addEventListener('pagehide', () => {
    close();
    native.disconnect();
  }, { once: true });
});
