import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const source = relative => fileURLToPath(new URL(relative, import.meta.url));
function loadModule() {
  if (process.env.ZHISUAN_TEST_UI_WASM) {
    return new WebAssembly.Module(readFileSync(process.env.ZHISUAN_TEST_UI_WASM));
  }
  const temp = mkdtempSync(join(tmpdir(), 'workbench-ui-test-'));
  try {
    const wasm = join(temp, 'workbench.wasm');
    execFileSync(process.env.RUSTC || 'rustc', ['--edition=2024', '--target=wasm32-unknown-unknown',
      '--crate-type=cdylib', '-Cpanic=abort', source('../src/lib.rs'), '-o', wasm]);
    return new WebAssembly.Module(readFileSync(wasm));
  } finally {
    rmSync(temp, {recursive:true, force:true});
  }
}
export const bindings = readFileSync(source('../../web/ui-bindings.js'), 'utf8');
export const workbenchModule = loadModule();
