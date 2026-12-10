import assert from 'node:assert/strict';
import test from 'node:test';
import {createContext,runInContext} from 'node:vm';
import {bindings,workbenchModule} from './wasm-fixture.mjs';

function node() {
  const listeners = new Map(), values = new Map();
  return {
    style:{setProperty:(k,v)=>values.set(k,v),removeProperty:k=>values.delete(k),getPropertyValue:k=>values.get(k) ?? ''},
    addEventListener(type, fn) { if (!listeners.has(type)) listeners.set(type,new Set()); listeners.get(type).add(fn); },
    removeEventListener(type, fn) { listeners.get(type)?.delete(fn); },
    emit(type, props={}) { for (const fn of listeners.get(type) ?? []) fn({...props,preventDefault(){}}); },
    setPointerCapture(id) { this.capture = id; },
    getBoundingClientRect() { return this.rect; },
  };
}

test('splitters retain legacy percentages and drag geometry, clamp both axes and stop resizing on release', () => {
  const elements=new Map(['account-layout','account-splitter','group-panel','group-height-splitter'].map(id=>[id,node()]));
  const key='home_group_panel_height', saved=new Map([[key,'81.75%']]);
  const localStorage={getItem:k=>saved.get(k),setItem:(k,v)=>saved.set(k,v),removeItem:k=>saved.delete(k)};
  const mount=runInContext(bindings+'\nworkbenchRules.mountSplitters', createContext({workbenchModule,TextDecoder,localStorage,
    document:{querySelector:s=>elements.get(s.slice(1))}}));
  const [layout,col,group,row]=elements.values();
  group.rect={width:225.5,top:30,height:244};
  mount();
  const width=()=>layout.style.getPropertyValue('--group-panel-width');
  const share=()=>group.style.getPropertyValue('--group-list-share');
  assert.equal(share(),'81.75%');
  col.emit('pointerdown',{pointerId:2,clientX:40});row.emit('pointerdown',{pointerId:3,clientY:100});
  assert.deepEqual([col.capture,row.capture],[2,3]);
  group.rect={width:360,height:44,top:0};
  for(const [x,w] of [[39,'225px'],[400,'360px'],[-50,'170px']]){
    col.emit('pointermove',{clientX:x});assert.equal(width(),w);
  }
  for(const [y,v] of [[0,'24%'],[169,'51%'],[400,'78%']]){
    row.emit('pointermove',{clientY:y});assert.equal(share(),v);assert.equal(saved.get(key),v);
  }
  // A second contact on the same handle shares its next move and release.
  const writes=[];
  const write=layout.style.setProperty;
  layout.style.setProperty=(k,v)=>{writes.push(v);write(k,v);};
  col.emit('pointerdown',{pointerId:5,clientX:100});
  col.emit('pointermove',{clientX:70});
  assert.deepEqual(writes,['256px','330px']);
  col.emit('pointerup');row.emit('pointerup');
  col.emit('pointermove',{clientX:90});row.emit('pointermove',{clientY:100});
  assert.deepEqual([width(),share()],['330px','78%']);
  col.emit('dblclick');assert.equal(width(),'');assert.equal(saved.get(key),'78%');
  row.emit('dblclick');assert.equal(share(),'');assert.equal(saved.has(key),false);
  localStorage.setItem=()=>{throw Error('full');};
  row.emit('pointerdown',{pointerId:4});row.emit('pointermove',{clientY:38.6});assert.equal(share(),'60%');
});

test('blocked storage leaves the splitter usable for dragging and resetting the visible layout',()=>{
  const elements=new Map(['account-layout','account-splitter','group-panel','group-height-splitter'].map(id=>[id,node()]));
  const disabled=()=>{throw Error('storage unavailable');};
  const mount=runInContext(bindings+'\nworkbenchRules.mountSplitters',createContext({
    workbenchModule,TextDecoder,localStorage:{getItem:disabled,setItem:disabled,removeItem:disabled},
    document:{querySelector:s=>elements.get(s.slice(1))},
  }));
  const group=elements.get('group-panel'), handle=elements.get('group-height-splitter');
  group.rect={width:230,top:30,height:244};
  mount();
  handle.emit('pointerdown',{pointerId:4,clientY:120});
  handle.emit('pointermove',{clientY:168});
  assert.equal(group.style.getPropertyValue('--group-list-share'),'50%');
  handle.emit('pointerup');
  handle.emit('dblclick');
  assert.equal(group.style.getPropertyValue('--group-list-share'),'');
});
