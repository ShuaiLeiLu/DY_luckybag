import assert from 'node:assert/strict';
import test from 'node:test';
import {createContext,runInContext} from 'node:vm';
import {bindings,workbenchModule} from './wasm-fixture.mjs';

test('picker projects duplicate selected rows, hidden selections and empty menus independently', () => {
  const ctx = createContext({workbenchModule,TextDecoder});
  const picker = runInContext(bindings + '\nworkbenchRules.createMultiSelect()',ctx);
  const project = options => {
    const rows = [], tags = [], emptyStates = [];
    picker.render(options,{
      option(index,on,value,mark) { rows.push([index,on,value,mark]); },
      tag(index) { tags.push(index); },
      placeholder() { emptyStates.push('placeholder'); },
      empty() { emptyStates.push('empty'); },
    });
    return {rows,tags,emptyStates};
  };
  picker.replace(['2','missing']);
  const options = [{value:2},{value:'2'},{value:'other'}];
  assert.deepEqual(project(options),{
    rows:[[0,true,'2','✓'],[1,true,'2','✓'],[2,false,'other','']],tags:[0,1],emptyStates:[],
  });
  assert.deepEqual(project([]),{rows:[],tags:[],emptyStates:['placeholder','empty']});
  picker.replace([{value:2,disabled:true}],true);
  assert.deepEqual(Array.from(picker.selected()),[]);
  assert.deepEqual(project(options).emptyStates,['placeholder']);
});

test('the rendered multiselect handles activation, outside clicks, disabled options and tag removal', () => {
  function node(...children) {
    const events=new Map();
    return {
      children,attrs:{},classList:{toggle(){}},
      get firstElementChild(){return this.children[0];},
      get lastElementChild(){return this.children.at(-1);},
      contains(target){return target===this || this.children.some(child=>child.contains?.(target));},
      replaceChildren(...items){this.children=items;},
      setAttribute(key,value){this.attrs[key]=value;},
      addEventListener(type,listener){events.set(type,listener);},
      click(target=this){
        const event={target,stopped:false,stopPropagation(){this.stopped=true;}};
        events.get('click')?.(event);
        return event;
      },
    };
  }
  const page=node();
  const templates={
    'multiselect-view':()=>node(node(),node(node(),node()),Object.assign(node(),{hidden:true})),
    'multiselect-tag-view':()=>node(node(),node()),
    'multiselect-option-view':()=>node(node(),node()),
  };
  const added=[];
  const document={
    addEventListener:page.addEventListener,
    createElement:()=>node(),
    getElementById:id=>({content:{firstElementChild:{cloneNode:templates[id]}}}),
  };
  const context=createContext({document,window:{},workbenchModule,TextDecoder,added,
    Option:class { constructor(label,value,initial,selected){Object.assign(this,{label,value,selected});} },
  });
  runInContext(bindings,context);
  runInContext('workbenchRules.mountUi()',context);
  const picker=runInContext(`const picker=window.ZUI.MultiSelect({
    onTrigger:open=>picker.setOpen(!open),onChange:values=>added.push(Array.from(values)),
  }); picker.setOptions([{value:2,label:'甲\ud800'},{value:3,label:'乙',disabled:true}]); picker`,context);
  const [select,trigger,menu]=picker.root.children;
  assert.equal(trigger.click().stopped,true);
  assert.equal(trigger.attrs['aria-expanded'],'true');
  assert.equal(menu.hidden,false);
  page.click(menu.children[0]);
  assert.equal(menu.hidden,false);
  assert.equal(menu.children[1].click().stopped,true);
  assert.equal(added.length,0);
  assert.equal(menu.children[0].click().stopped,true);
  assert.equal(select.children[0].selected,true);
  const remove=trigger.firstElementChild.firstElementChild.lastElementChild;
  assert.equal(remove.attrs['aria-label'],'移除 甲\ud800');
  assert.equal(remove.click().stopped,true);
  assert.equal(select.children[0].selected,false);
  assert.deepEqual(added.map(values=>Array.from(values)),[['2'],[]]);
  page.click(node());
  assert.equal(trigger.attrs['aria-expanded'],'false');
  assert.equal(menu.hidden,true);
  picker.setOpen(true);
  picker.setDisabled(true);
  picker.setOpen(true);
  assert.equal(trigger.disabled,true);
  assert.equal(menu.hidden,true);
  picker.setDisabled(false);
  assert.equal(trigger.disabled,false);
  assert.equal(menu.hidden,true);
});
