import test from 'node:test';
import assert from 'node:assert/strict';
import {createContext,runInContext} from 'node:vm';
import {bindings,workbenchModule} from './wasm-fixture.mjs';

test('confirmation accepts only an explicit choice and older listeners cannot settle a later dialog', () => {
  const view=Object.fromEntries(WebAssembly.Module.imports(workbenchModule).map(i=>[i.name,()=>0]));
  const {exports:ui}=new WebAssembly.Instance(workbenchModule,{view});
  const first=ui.confirm_open(), second=ui.confirm_open();
  assert.notEqual(first,second);
  assert.equal(ui.confirm_result(first,0,false),-1); // Interior click.
  assert.equal(ui.confirm_result(first,4,false),-1); // Non-Escape key.
  assert.equal(ui.confirm_result(second,3,false),1);
  assert.equal(ui.confirm_result(second,1,false),-1);
  assert.equal(ui.confirm_result(first,4,true),0);
  for(const action of [0,1,2]) {
    const next=ui.confirm_open();
    assert.equal(ui.confirm_result(first,3,true),-1);
    assert.equal(ui.confirm_result(next,action,true),0);
  }
});

function node(tag,...children) {
  const events=new Map();
  return {
    tag,children,attrs:{},dataset:{},style:{},
    get firstElementChild(){return this.children[0];},
    append(...items){this.children.push(...items);},
    replaceChildren(...items){this.children=items;},
    setAttribute(key,value){this.attrs[key]=value;},
    addEventListener(type,listener,options){events.set(type,{listener,options});},
    dispatch(type,event={}){
      const registration=events.get(type);
      if (registration && !registration.options?.signal?.aborted) registration.listener(event);
    },
    focus(){this.focused=true;},
    remove(){this.removed=true;},
  };
}

function uiFixture(templates) {
  const document=node('document');
  document.body=node('body');
  document.createElement=tag=>node(tag);
  document.getElementById=id=>({content:{firstElementChild:{cloneNode:templates[id]}}});
  const context=createContext({TextDecoder,workbenchModule,AbortController,document,window:{}});
  runInContext(bindings+'\nworkbenchRules.mountUi()',context);
  return {document,context,run:code=>runInContext(code,context)};
}

test('public nodes preserve raw property order, event filtering and one-level child flattening',()=>{
  const {context,run}=uiFixture({'checkbox-view':()=>node('label',node('input'))});
  const raw={id:7}, handler=()=>context.called++;
  Object.assign(context,{raw,handler,called:0});
  const button = run(`window.ZUI.el('button',{
    id:undefined, name:null, value:raw, checked:null, className:'',
    text:'<标签>', attrs:{skip:null,flag:false}, dataset:{skip:undefined,key:'01'},
    on:{click:handler,change:'ignored'},style:{width:'20px'},
  },[0,false,'',true,['nested']],null,undefined)`);
  assert.equal(button.value,raw);
  assert.equal(button.checked,false);
  assert.equal(Object.hasOwn(button,'id'),false);
  assert.equal(Object.hasOwn(button,'name'),false);
  assert.equal(Object.hasOwn(button,'className'),false);
  assert.equal(button.textContent,'<标签>');
  assert.deepEqual(button.attrs,{flag:'false'});
  assert.deepEqual(button.dataset,{key:'01'});
  assert.deepEqual(button.style,{width:'20px'});
  assert.equal(JSON.stringify(button.children),'[0,"",true,["nested"]]');
  button.dispatch('click');
  button.dispatch('change');
  assert.equal(context.called,1);

  const checkbox=run("window.ZUI.Checkbox({label:'分组',value:'01',checked:true,className:'  keep　'})");
  assert.equal(checkbox.className,'checkbox-row   keep');
  assert.equal(checkbox.firstElementChild.value,'01');
  assert.equal(checkbox.firstElementChild.checked,true);
  assert.equal(checkbox.children[1].textContent,'分组');
});

test('confirmation renders original nodes and defaults, and explicit keyboard cancellation settles once',async()=>{
  function sheet() {
    const heading=node('h3'), close=node('button'), body=node('section');
    const cancel=node('button','取消'), accept=node('button','确定');
    const modal=node('div',node('section',node('header',heading,close),body,node('footer',cancel,accept)));
    modal.querySelector=selector=>({
      '.mac-sheet__header button':close,
      '.mac-sheet__footer button:first-child':cancel,
      '.mac-sheet__footer button:last-child':accept,
    })[selector];
    return Object.assign(modal,{heading,body,cancel,accept});
  }
  const {context,document,run}=uiFixture({'confirmation-view':sheet});
  const raw=node('b','原节点');
  context.raw=raw;
  const pending=run("window.ZUI.confirm({title:'操作',content:[false,0,raw],okText:[null,'继续'],danger:true})");
  const modal=document.body.children[0];
  assert.equal(modal.attrs['aria-labelledby'],modal.heading.id);
  assert.equal(modal.heading.textContent,'操作');
  assert.deepEqual(modal.body.children,[0,raw]);
  assert.deepEqual(modal.cancel.children,['取消']);
  assert.deepEqual(modal.accept.children,['继续']);
  assert.equal(modal.accept.className,'danger btn-sm');
  assert.equal(modal.accept.focused,true);
  modal.dispatch('click',{target:modal.body});
  assert.equal(modal.removed,undefined);
  const event={key:'Escape',preventDefault(){this.prevented=true;},stopPropagation(){this.stopped=true;}};
  document.dispatch('keydown',event);
  assert.equal(await pending,false);
  assert.equal(modal.removed,true);
  assert.equal(event.prevented && event.stopped,true);

  const next=run("window.ZUI.confirm({content:'<原文>',cancelText:''})");
  const second=document.body.children[1];
  assert.equal(second.body.children[0].tag,'p');
  assert.equal(second.body.children[0].className,'zui-confirm__content');
  assert.equal(second.body.children[0].textContent,'<原文>');
  assert.deepEqual(second.cancel.children,[]);
  second.accept.dispatch('click');
  assert.equal(await next,true);
});
