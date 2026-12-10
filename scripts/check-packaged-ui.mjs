// Run from the project root after extracting the executable from a distribution archive.
import {execFileSync} from 'node:child_process';
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {inflateRawSync} from 'node:zlib';

const [buildLog, executable] = process.argv.slice(2);
if (!buildLog || !executable) throw Error('Usage: node scripts/check-packaged-ui.mjs <cargo JSON build log> <extracted desktop executable>');
const messages = readFileSync(buildLog,'utf8').trim().split(/\r?\n/).map(line => JSON.parse(line));
const desktop = messages.find(m => m.reason === 'compiler-artifact' && m.executable && m.target.name === 'zhisuan-desktop');
const build = desktop && messages.find(m => m.reason === 'build-script-executed' && m.package_id === desktop.package_id);
if (!build) throw Error('No desktop build-script output in the Cargo log');

const binary = readFileSync(executable);
function embedded(path) {
  const expected = readFileSync(path);
  const offset = binary.indexOf(expected);
  if (offset < 0) throw Error('Packaged executable has missing or stale content: ' + path);
  return binary.subarray(offset, offset + expected.length);
}

const wasm = inflateRawSync(embedded(join(build.out_dir,'workbench.deflate')));
if (!wasm.equals(readFileSync(join(build.out_dir,'workbench.wasm')))) {
  throw Error('Packaged WASM differs from Cargo build output');
}
if (binary.includes(wasm)) throw Error('Packaged executable also contains the uncompressed WASM');
const assets = messages.find(m => m.reason === 'compiler-artifact' && m.target.name === 'zhisuan_web_assets');
const assetBuild = assets && messages.find(m => m.reason === 'build-script-executed' && m.package_id === assets.package_id);
if (!assetBuild) throw Error('No embedded web assets in the Cargo log');
const packedText = embedded(join(assetBuild.out_dir,'web-text.deflate'));
const plainText = inflateRawSync(packedText);
let cursor = 0;
for (const name of readFileSync('frontend/web-assets.txt','utf8').trimEnd().split(/\r?\n/).sort()) {
  const path = join('frontend/web',name);
  if (name.endsWith('.mp3')) {
    embedded(path);
    continue;
  }
  const source = readFileSync(path);
  if (!plainText.subarray(cursor,cursor+source.length).equals(source)) throw Error('Packaged web asset differs: '+name);
  cursor += source.length;
}
if (cursor !== plainText.length) throw Error('Unexpected trailing bytes in packed web assets');
embedded('backend/rust-desktop/src/native/bridge.js');
const temp = mkdtempSync(join(tmpdir(),'workbench-packaged-ui-'));
try {
  const extracted = join(temp,'workbench.wasm');
  writeFileSync(extracted,wasm);
  execFileSync(process.execPath,['--test','backend/rust-desktop/tests/bridge.mjs','frontend/rust-ui/tests/workbench.mjs'],{
    stdio:'inherit',env:{...process.env,ZHISUAN_TEST_UI_WASM:extracted},
  });
} finally {
  rmSync(temp,{recursive:true,force:true});
}
