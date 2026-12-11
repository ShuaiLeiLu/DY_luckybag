import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { createContext, runInContext } from 'node:vm';

import { bindings, source, workbenchModule } from './wasm-fixture.mjs';


function fixture(record, key = 'rememberedUser', platform = 'Win32') {
  const storage = new Map([[key, JSON.stringify(record)]]);
  const username = { value: '' }, password = { value: '' }, remember = { checked: false };
  const fields = { username, password, 'remember-password': remember };
  const pending = [];
  const context = createContext({
    TextDecoder, workbenchModule, authenticated: false,
    document: { querySelector: () => null },
    get: id => fields[id] ?? null,
    navigator: { platform },
    localStorage: { getItem: name => storage.get(name) ?? null, setItem: (name,value) => storage.set(name,value) },
    unwrap: reply => reply.data,
    window: { mygo: { call(method, user, protectedPassword) {
      assert.equal(method, 'Workspace.RestoreRememberedPassword');
      assert.equal(user, record.userName);
      assert.equal(protectedPassword, record.protectedPassword);
      return new Promise((resolve, reject) => pending.push({ resolve, reject }));
    } } },
  });
  runInContext(bindings, context);
  runInContext("workbenchRules.shell.startPage('auth')",context);
  return { username, password, remember, pending, context, storage, restore: context.restoreRememberedLogin };
}

const protectedRecord = { userName: 'fixture', protectedPassword: 'fixture-cipher', rememberPassword: true };

test('a retired login sync reply neither expires a newer attempt nor releases its form',async()=>{
  const record={userName:'fixture',password:'fixture-value',rememberPassword:true};
  const f=fixture(record,'rememberedUser','Linux x86_64');
  const fields=new Map([['username',f.username],['password',f.password],['remember-password',f.remember]]);
  const get=id=>{
    if (!fields.has(id)) fields.set(id,{
      value:'',classList:{toggle(){}},setAttribute(){},removeAttribute(){},focus(){},
      addEventListener(event,listener){this[event]=listener;},
    });
    return fields.get(id);
  };
  for(const node of fields.values()) Object.assign(node,{
    classList:{toggle(){}},setAttribute(){},removeAttribute(){},focus(){},
    addEventListener(event,listener){this[event]=listener;},
  });
  const logins=[], syncs=[], actions=[], failures=[];
  let decoded=0;
  Object.assign(f.context,{
    get,busy:false,currentUserInfo:null,templateCacheKey:undefined,
    ZApp:{runResets(){}},setAuthStatus(){},restoreRememberedLogin:async()=>{},
    invoke:(command,payload)=>new Promise((resolve,reject)=>logins.push({command,payload,resolve,reject})),
    run:(_button,_status,operation)=>{
      const completion=operation().catch(error=>failures.push(error));
      actions.push(completion);
      return completion;
    },
    availableCollectionCookies:()=>['synthetic'],
    unwrap:reply=>{decoded++;return reply.data;},
  });
  f.context.document.querySelector=selector=>get(selector.slice(1));
  f.context.window.mygo.call=(method,items)=>new Promise(resolve=>syncs.push({method,items,resolve}));
  runInContext('workbenchRules.bindAuthControls()',f.context);
  function submit() {
    f.username.value=record.userName;
    f.password.value=record.password;
    f.remember.checked=true;
    get('auth-form').submit({preventDefault(){}});
  }
  submit();
  assert.deepEqual([logins[0].command,{...logins[0].payload}],['login',record]);
  logins[0].resolve({userName:'fixture'});
  await new Promise(setImmediate);
  assert.equal(syncs[0].method,'Workspace.SetScheduledCollectionCookies');
  assert.deepEqual(syncs[0].items,['synthetic']);
  f.context.showAuth();
  submit();
  syncs[0].resolve({code:401});
  await actions[0];
  assert.equal(decoded,0);
  assert.equal(f.username.disabled,true);
  assert.equal(f.context.authenticated,false);
  const failure=Object.assign(new Error('synthetic rejection'),{code:401});
  logins[1].reject(failure);
  await actions[1];
  assert.deepEqual(failures,[failure]);
  assert.equal(f.username.disabled,false);
  assert.equal(JSON.parse(f.storage.get('rememberedUser')).password,'');
});

test('cached template feedback is scoped to the current successful login attempt',()=>{
  const effects=[], requests=[];
  const imports=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(item=>[item.name,()=>0]));
  const decode=(p,n)=>new TextDecoder().decode(new Uint8Array(ui.memory.buffer,p,n));
  imports.auth_form_request=(p,n,kind,id)=>requests.push([decode(p,n),kind,id]);
  imports.auth_sync_collection=(id,p,n)=>effects.push(['sync',id,decode(p,n)]);
  imports.auth_decode_collection_sync=()=>effects.push('decode');
  imports.auth_persist_login=()=>effects.push('persist');
  imports.auth_has_template_store=()=>1;
  imports.auth_cached_templates=()=>1;
  imports.auth_render_cached_templates=()=>effects.push('cached');
  imports.auth_refresh_login_templates=id=>effects.push(['refresh',id]);
  imports.auth_template_warning=(p,n,detail)=>effects.push([decode(p,n),!!detail]);
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view:imports});
  ui.auth_start_request(false);
  const [command,kind,old]=requests[0];
  assert.deepEqual([command,kind],['login',0]);
  ui.auth_show_login(false,false);
  ui.auth_start_request(false);
  const next=requests[1][2];
  ui.auth_receive_login(old);
  ui.auth_receive_collection_sync(old);
  ui.auth_template_refresh_result(old,false,true,true,false);
  assert.deepEqual(effects,[]);
  ui.auth_receive_login(next);
  ui.auth_receive_collection_sync(next);
  ui.auth_template_refresh_result(next,false,true,false,false);
  ui.auth_template_refresh_result(next,false,true,true,false);
  assert.deepEqual(effects,[['sync',next,'Workspace.SetScheduledCollectionCookies'],
    'decode','persist','cached',['refresh',next],['任务模板同步失败，当前使用本地缓存',false]]);
});

test('writes preserve both existing record formats and the Windows credential boundary', () => {
  const legacy = 'zhisuan-remembered-login';
  for (const platform of ['Win32', 'Linux x86_64']) {
    const f = fixture({},legacy,platform);
    const save = value => {
      f.context.input = value;
      assert.equal(runInContext('writeRememberedLogin(input)',f.context),true);
      return JSON.parse(f.storage.get('rememberedUser'));
    };
    const record = {userName:'fixture',rememberPassword:true,password:'fixture-value'};
    const saved = save(record);
    assert.deepEqual(saved,{...record,password:platform === 'Win32' ? '' : record.password});
    assert.deepEqual(JSON.parse(f.storage.get(legacy)),{userName:record.userName,rememberPassword:true});
    assert.deepEqual(save({...record,...protectedRecord}),protectedRecord);
    assert.deepEqual(JSON.parse(f.storage.get(legacy)),protectedRecord);
    assert.equal(save({...record,rememberPassword:false}).password,'');
  }
});

test('a malformed primary record does not revive an older password', async () => {
  const f = fixture(protectedRecord,'zhisuan-remembered-login');
  f.storage.set('rememberedUser','{broken');
  await f.restore();
  assert.deepEqual([f.username.value,f.password.value,f.remember.checked,f.pending.length],['','',false,0]);
});

test('legacy records and explicitly typed usernames round-trip through the real WASM bindings', async () => {
  const f = fixture({ userName: 'fixture', password: 'fixture-value' }, 'zhisuan-remembered-login');
  f.username.value = 'other';
  await f.restore(true);
  assert.deepEqual([f.username.value, f.password.value, f.remember.checked], ['other', '', true]);
  await f.restore(false);
  assert.deepEqual([f.username.value, f.password.value, f.pending.length], ['fixture', 'fixture-value', 0]);
  const off = fixture({ ...protectedRecord, rememberPassword: false });
  await off.restore();
  assert.deepEqual([off.remember.checked, off.pending.length, off.password.value], [false, 0, '']);
});

test('a legacy record with both password fields fills the form before the protected reply arrives', async () => {
  const f = fixture({...protectedRecord,password:'legacy-fixture'});
  const pending = f.restore();
  assert.deepEqual([f.username.value,f.password.value,f.remember.checked,f.pending.length],
    ['fixture','legacy-fixture',true,1]);
  f.pending[0].resolve({data:'protected-fixture'});
  await pending;
  assert.equal(f.password.value,'legacy-fixture');
});

test('out-of-order decryptions for the same account cannot replace a newer attempt', async () => {
  const f = fixture(protectedRecord);
  const older = f.restore(), newer = f.restore();
  f.pending[0].resolve({ data: 'older' });
  await older;
  assert.equal(f.password.value, '');
  f.pending[1].resolve({ data: 'newer' });
  await newer;
  assert.equal(f.password.value, 'newer');
});

for (const [reason, change, expected] of [
  ['typed password', f => { f.password.value = 'typed'; }, 'typed'],
  ['account changed', f => { f.username.value = 'other'; }, ''],
  ['remember unchecked', f => { f.remember.checked = false; }, ''],
  ['already logged in', f => { f.context.authenticated = true; }, ''],
  ['registration tab', f => runInContext('workbenchRules.setAuthMode(true)', f.context), ''],
]) {
  test('a pending decrypt respects ' + reason, async () => {
    const f = fixture(protectedRecord);
    const restoring = f.restore();
    change(f);
    f.pending[0].resolve({ data: 'stale' });
    await restoring;
    assert.equal(f.password.value, expected);
  });
}

test('failed decryption leaves the field available for manual entry', async () => {
  const f = fixture(protectedRecord);
  const restoring = f.restore();
  f.password.value = 'typed';
  f.pending[0].reject(new Error('moved profile'));
  await restoring;
  assert.equal(f.password.value, 'typed');
});

test('the auth form validates before dispatch and reset runs only after confirmation', async () => {
  const fields = new Map(), requests = [], notices = [];
  let confirm;
  const strong = {};
  fields.set('auth-reset-prompt-view',{content:{firstElementChild:{cloneNode() {
    return {querySelector:() => strong};
  }}}});
  function get(id) {
    if (!fields.has(id)) {
      fields.set(id,{
        value:'', dataset:{}, listeners:{}, classList:{toggle() {}},
        focus() { this.focused = true; }, removeAttribute() {}, setAttribute() {},
        addEventListener(event,listener) { this.listeners[event] = listener; },
      });
    }
    return fields.get(id);
  }
  const context = createContext({
    TextDecoder,workbenchModule,get,busy:false,
    document:{querySelector:selector => get(selector.slice(1))},
    ZUI:{el:() => ({}),confirm:() => new Promise(resolve => { confirm = resolve; })},
    invoke:async (command,payload) => { requests.push([command,{...payload}]); },
    run:async (_,__,work) => work(),showToast:text => notices.push(text),
  });
  runInContext(bindings,context);
  runInContext("workbenchRules.shell.startPage('auth')",context);
  const submit = () => get('auth-form').listeners.submit({preventDefault() {}});
  submit();
  assert.equal(get('username-error').textContent,'请输入用户名');
  assert.equal(requests.length,0);
  runInContext('workbenchRules.setAuthMode(true)',context);
  get('username').value = '  Tester01  ';
  get('password').value = 'Secret01';
  get('confirm-password').value = 'mismatch';
  submit();
  assert.equal(get('confirm-password-error').textContent,'两次输入的密码不一致');
  assert.equal(requests.length,0);
  get('confirm-password').value = 'Secret01';
  get('invite-code').value = ' ABC ';
  submit();
  await new Promise(setImmediate);
  assert.deepEqual(requests.shift(),['register',{userName:'Tester01',password:'Secret01',inviteCode:'ABC'}]);
  assert.equal(get('auth-submit').focused,true);
  get('auth-reset-account').listeners.click({});
  assert.equal(strong.textContent,'Tester01');
  confirm(false);
  await new Promise(setImmediate);
  assert.equal(requests.length,0);
  get('auth-reset-account').listeners.click({});
  confirm(true);
  await new Promise(setImmediate);
  assert.deepEqual(requests.shift(),['unbindByCredentials',{userName:'Tester01',password:'Secret01'}]);
  assert.equal(notices.at(-1),'登录状态重置成功，请重新登录');
});

test('clearRememberedPasswordOnly recovers from corrupt storage and focusAuthEntry trims in Rust', () => {
  const store = new Map([['rememberedUser','{corrupt']]);
  const fields = new Map();
  function get(id) {
    if (!fields.has(id)) {
      fields.set(id,{
        value:'', textContent:'', hidden:false, focused:false,
        classList:{toggle(){},add(){},remove(){}},
        focus(){ this.focused = true; },
        addEventListener(){}, removeAttribute(){}, setAttribute(){},
      });
    }
    return fields.get(id);
  }
  const ctx = createContext({
    TextDecoder,workbenchModule,get,navigator:{platform:'Linux x86_64'},
    localStorage:{
      getItem:k=>store.has(k)?store.get(k):null,
      setItem:(k,v)=>store.set(k,v),
    },
    document:{querySelector:s=>get(s.slice(1))},
  });
  runInContext(bindings,ctx);
  runInContext('mountAuthPage()',ctx);
  runInContext("clearRememberedPasswordOnly('qa01')",ctx);
  assert.deepEqual(JSON.parse(store.get('rememberedUser')),{userName:'qa01',password:'',rememberPassword:false});
  get('username').value = ' \u3000 ';
  get('password').value = 'Secret01';
  runInContext('focusAuthEntry()',ctx);
  assert.equal(get('username').focused,true);
  get('username').focused = false;
  get('username').value = 'qa01';
  runInContext('focusAuthEntry()',ctx);
  assert.equal(get('auth-submit').focused,true);
});
