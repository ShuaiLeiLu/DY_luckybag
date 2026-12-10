(() => {
  'use strict';

  const pending = new Map();
  const page = Array.from(crypto.getRandomValues(new Uint32Array(4)), n => n.toString(16).padStart(8, '0')).join('');
  let id = 0;
  const call = (method, ...args) => new Promise((resolve, reject) => {
    const key = ++id;
    pending.set(key, { method, resolve, reject, chunks: [] });
    try {
      window.ipc.postMessage(JSON.stringify({ page, id: key, method, args }));
    } catch (error) {
      pending.delete(key);
      reject(error);
    }
  });

  window.addEventListener('pageshow', event => {
    if (!event.persisted) return;
    for (const request of pending.values()) {
      const error = new Error('the page was left before the call returned');
      error.name = 'CallError';
      error.method = request.method;
      request.reject(error);
    }
    pending.clear();
  });

  const listeners = new Map();
  const on = (name, listener) => {
    if (!listeners.has(name)) listeners.set(name, new Set());
    const group = listeners.get(name);
    group.add(listener);
    return () => group.delete(listener);
  };
  Object.defineProperty(window, '__zhisuanEmit', {
    value(name, payload) {
      for (const listener of listeners.get(name) || []) listener(payload);
    },
  });
  Object.defineProperty(window, 'mygo', { value: Object.freeze({ call, on }) });
  Object.defineProperty(window, '__zhisuanReceive', {
    value(document, key, text, done) {
      if (document !== page) return;
      const request = pending.get(key);
      if (!request) return;
      request.chunks.push(text);
      if (!done) return;
      pending.delete(key);
      try {
        request.resolve(JSON.parse(request.chunks.join('')));
      } catch (error) {
        request.reject(error);
      }
    },
  });
})();
