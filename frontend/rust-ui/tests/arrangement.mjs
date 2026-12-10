import test from 'node:test';
import assert from 'node:assert/strict';
import {createContext,runInContext} from 'node:vm';
import {bindings,workbenchModule} from './wasm-fixture.mjs';

test('arrangement reloads on open, restores focus only on Escape and preserves legacy numbers on invalid edits', async () => {
  const elements = new Map(), listeners = new Map(), messages = [], calls = [];
  function element(id) {
    if (!elements.has(id)) elements.set(id, {id,hidden:id==='window-arrange-panel',
      setAttribute(k,v){this[k]=v;}, focus(){document.activeElement=this;},
      contains(target){return target.id.startsWith('window-arrange-');},
      addEventListener(type,fn){listeners.set(id+'/'+type,fn);}});
    return elements.get(id);
  }
  const document = {querySelector:s=>element(s.slice(1)),getElementById:element,
    addEventListener(type,fn){listeners.set('document/'+type,fn);}};
  let saved=JSON.stringify({extra:12,windowBoundsConfig:{col:213.5,width:777}});
  const context=createContext({workbenchModule, TextDecoder,document,get:element,authenticated:true,
    localStorage:{
      getItem(key){assert.equal(key,'home_ui_state');return saved;},
      setItem(key,value){assert.equal(key,'home_ui_state');saved=value;},
    },showToast:msg=>messages.push(msg),
    window:{mygo:{call:async(method,args)=>{calls.push([method,args]);return {};}}},
    run:(_,__,action)=>action(),unwrap:x=>x,loadedTaskAccountWindows:()=>[{window:{id:'7'}}]});
  const layout=runInContext(bindings+'\nworkbenchRules.arrangement',context);
  layout.mount();
  const emit=(id,type,props={})=>listeners.get(id+'/'+type)({currentTarget:element(id),target:element(id),...props});
  const panel=element('window-arrange-panel'), toggle=element('window-arrange-toggle'), col=element('window-arrange-columns');
  assert.equal(col.value,'213.5');
  emit(toggle.id,'click'); assert.equal(panel.hidden,false);assert.equal(toggle['aria-expanded'],'true');
  emit('document','click',{target:col});emit('document','keydown',{key:'Enter'});assert.equal(panel.hidden,false);
  emit('document','click',{target:element('outside')});assert.equal(panel.hidden,true);assert.equal(document.activeElement,undefined);
  saved=JSON.stringify({...JSON.parse(saved),windowBoundsConfig:{col:12,width:777}});
  emit(toggle.id,'click'); assert.equal(col.value,'12');
  Object.assign(col,{min:'1',max:'200',valueAsNumber:0});
  emit(col.id,'change'); assert.equal(col.value,'12');assert.deepEqual(messages,['每行列数须为 1–200 的整数。']);
  col.valueAsNumber=6;await emit(col.id,'change');assert.equal(JSON.parse(saved).extra,12);
  emit('window-arrange-diagonal','click');
  await new Promise(setImmediate);
  assert.equal(calls.at(-1)[1].width,800); assert.equal(calls.at(-1)[1].col,6);
  emit('document','keydown',{key:'Escape'});assert.equal(panel.hidden,true);assert.equal(document.activeElement,toggle);
  saved='{';
  emit(toggle.id,'click');
  assert.equal(col.value,'5');
  context.authenticated=false;
  const sent=calls.length;
  col.valueAsNumber=8;
  emit(col.id,'change');
  assert.equal(calls.length,sent);
  assert.equal(saved,'{');
  context.loadedTaskAccountWindows=()=>[];
  emit('window-arrange-apply','click');
  assert.equal(messages.at(-1),'请先加载窗口');
  assert.equal(calls.length,sent);
  const failed=[];
  context.authenticated=true;
  context.loadedTaskAccountWindows=()=>[{window:{id:9}}];
  context.localStorage.setItem=()=>{throw Error('storage unavailable');};
  context.window.mygo.call=async(method,args)=>{
    failed.push([method,args]);
    if (method==='Workspace.SetWindowAutoArrangeConfig') throw Error('disconnected');
    return {};
  };
  emit('window-arrange-one-key','click');
  await new Promise(setImmediate);
  assert.deepEqual(failed.map(([method])=>method),['Workspace.SetWindowAutoArrangeConfig','Workspace.ArrangeAccountWindows']);
  assert.equal(failed[1][1].mode,'flexable');
  assert.equal(failed[1][1].col,8);

  saved=JSON.stringify({extra:12,windowAutoArrangeEnabled:true,windowBoundsConfig:{
    width:777,height:555,col:'003',offsetX:null,orderBy:'desc',
  }});
  emit(toggle.id,'click');
  emit(toggle.id,'click');
  assert.equal(col.value,'3');
  const dispatched=[];
  let releaseSave;
  context.window.mygo.call=(method,args)=>{
    dispatched.push([method,args]);
    if (method==='Workspace.SetWindowAutoArrangeConfig') return new Promise(resolve=>{releaseSave=resolve;});
    return Promise.resolve({});
  };
  context.loadedTaskAccountWindows=()=>[{window:{id:'7'}}];
  emit('window-arrange-apply','click');
  assert.equal(dispatched.length,1);
  assert.equal(dispatched[0][1].enabled,true);
  assert.equal(dispatched[0][1].width,777);
  assert.equal(dispatched[0][1].offsetX,0);
  assert.equal(dispatched[0][1].orderBy,'desc');

  context.loadedTaskAccountWindows=()=>[{window:{id:'09'}},{window:{id:8}}];
  saved=JSON.stringify({windowBoundsConfig:{width:902,col:18}});
  emit(toggle.id,'click');
  emit(toggle.id,'click');
  releaseSave({});
  await new Promise(setImmediate);
  assert.equal(dispatched[1][0],'Workspace.ArrangeAccountWindows');
  assert.deepEqual(JSON.parse(JSON.stringify(dispatched[1][1])),{
    mode:'box',ids:[9,8],startX:0,startY:0,width:902,height:378,col:18,spaceX:5,spaceY:5,
    offsetX:20,offsetY:20,orderBy:'asc',
  });
});
