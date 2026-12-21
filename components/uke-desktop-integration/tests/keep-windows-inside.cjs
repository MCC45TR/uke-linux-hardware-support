const vm=require('node:vm'),fs=require('fs'),assert=require('assert/strict');
const signal=()=>({connect(f){this.fire=f}});
const timers=[];
class QTimer{constructor(){timers.push(this);this.timeout=signal()} start(){} stop(){}}
let a={x:0,y:0,width:1208,height:806};
const w={internalId:1,normalWindow:true,moveable:true,maximizeMode:0,resizeable:true,minSize:{width:150,height:120},frameGeometry:{x:800,y:50,width:400,height:350},interactiveMoveResizeFinished:signal(),output:{name:'DSI-1'}};
const workspace={clientArea:()=>a,windowList:()=>[w],windowAdded:signal(),windowRemoved:signal(),virtualScreenGeometryChanged:signal(),screensChanged:signal()};
vm.runInNewContext(fs.readFileSync(__dirname + '/../src/keep-windows-inside/contents/code/main.js','utf8'),{workspace,KWin:{MaximizeArea:1},QTimer});
const settle=()=>{timers[1].timeout.fire();timers[0].timeout.fire()};
settle(); const landscape=a;
a={x:0,y:0,width:806,height:1208};workspace.screensChanged.fire();settle();assert.equal(w.frameGeometry.x,406);
a=landscape;workspace.screensChanged.fire();settle();assert.equal(w.frameGeometry.x,800);
console.log('PASS portrait fit and landscape restoration');
a={...a,x:1920};workspace.screensChanged.fire();settle();
console.log('same area shifted by 1920, expected relative x=800, actual',w.frameGeometry.x-a.x);assert.equal(w.frameGeometry.x-a.x,800);
a={...a,x:-1208,y:48};workspace.virtualScreenGeometryChanged.fire();settle();
assert.equal(w.frameGeometry.x,-408);assert.equal(w.frameGeometry.y,98);
for(const key of ['tile','fullScreen','maximizeMode','deleted','move','resize']){
  const original={x:-3000,y:-100,width:1900,height:1200};
  w[key]=true;w.frameGeometry=original;workspace.screensChanged.fire();settle();
  assert.equal(w.frameGeometry,original);w[key]=0;
}
workspace.windowRemoved.fire(w);
w.frameGeometry={x:-3000,y:-100,width:1900,height:1200};
workspace.screensChanged.fire();settle();
assert.deepEqual({...w.frameGeometry},a);
workspace.windowRemoved.fire(w);w.resizeable=false;
w.frameGeometry={x:-3000,y:-100,width:1900,height:1200};
workspace.screensChanged.fire();settle();
assert.deepEqual({...w.frameGeometry},{...a,width:1900,height:1200});
console.log('PASS offsets, exclusions, removed windows and fixed sizes');
