const workbenchModule = (() => {
  const encoded = '__WORKBENCH_WASM_BASE64__';
  if (typeof Uint8Array.fromBase64 === 'function') {
    return new WebAssembly.Module(Uint8Array.fromBase64(encoded));
  }
  const binary = atob(encoded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < bytes.length; i++) bytes[i] = binary.charCodeAt(i);
  return new WebAssembly.Module(bytes);
})();
