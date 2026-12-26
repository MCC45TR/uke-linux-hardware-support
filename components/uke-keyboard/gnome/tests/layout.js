import {assignments,defaults,choices} from "../extension/actions.js";
import {layout,emoji,preferences,languages,context,replacement,privateField,geometry,locale} from '../extension/model.js';
let passed=0;
function assert(value, label) {
    if(!value)throw Error(label);
    passed++;
}
const settings=preferences();
const state={lang:'tr',caps:false,shift:false,symbols:false};
const keys=()=>layout(state,settings).rows.flat();
for(const lang of Object.keys(languages).slice(1)){
    state.lang=lang;
    for(const desktop of [true,false])for(const symbols of [true,false])for(const shift of [true,false]){
        Object.assign(state,{desktop,symbols,shift});
        const row=keys();
        assert(row.includes('Return') && row.includes('BackSpace') && row.includes('space'),lang);
        assert(!row.includes(undefined) && row.length>20,lang);
    }
}
Object.assign(state,{lang:'tr',shift:false,symbols:false,desktop:false});
assert(keys().slice(0,12).join('')==='qwertyuıopğü','Turkish Q');
state.lang='tr+f';
assert(layout(state,settings).alternatives.get("d").includes("₺"),"Turkish currency");
assert(layout(state,settings).alternatives.get("a").includes("â"),"Turkish accents");
assert(keys().slice(0,12).join('')==='fgğıodrnhpqw','Turkish F');
state.shift=true;
assert(keys().includes('İ') && keys().includes('I'),'Turkish case');
assert(locale(state.lang)==='tr_TR@f','F dictionary');
state.private=true;
assert(!keys().includes('emoji'),'private');
state.terminal=true;
for(const key of ['Up','Down','Left','Right','Tab','Control_L','Alt_L','Super_L','Home','End'])assert(keys().includes(key),key);
state.numeric=true;
assert(keys().includes('0')&&!keys().includes('a'),'number entry');
for(const [purpose,hints] of [[8,0],[12,0],[0,64],[0,128]])assert(privateField(purpose,hints,false),'privacy');
assert(!privateField(0,0,false)&&privateField(0,0,true),'manual privacy');
assert(emoji(0).length===30,'emoji');
assert(context('word',1,1)===null && context('word',4,2)===null,'inside word or selection');
assert(JSON.stringify(replacement(context('😀 merh,',6,6),'merhaba'))==='[-4,4,"merhaba"]','multibyte');
assert(replacement(context('hi.',3,3),'World')[2]===' World ','punctuation');
assert(replacement(context('hel ',3,3),'hello')[1]===4,'space');
for(const mode of ['dock','float','desktop','static']){
    const {x,y,w,h}=geometry(mode,{x:30,y:40,width:1200,height:800},settings);
    assert(x>=30&&y>=40&&x+w<=1230&&y+h===840,mode);
}
assert(defaults.length===18 && choices.length===16,"action slots");
assert(assignments(["copy","bad"])[0]===defaults[0] && assignments(["copy","bad"])[1]===defaults[1],"reject invalid bindings");
assert(assignments(Array(18).fill("hidden"))[13]==="hidden","custom side button");
Object.assign(state,{desktop:true,numeric:false});
assert(keys().includes("Fn") && keys().includes("F12"),"function layer");
print(passed+' checks passed');
