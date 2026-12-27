// SPDX-License-Identifier: MIT
import assert from 'node:assert/strict';
import test from 'node:test';
import {energy, compareEnergy} from './energy-window.mjs';

function trial() {
    return {boot:'same', kernel:'k', slot:'b', profile:'balanced', display:'DSI-on',
        source:'ramp', workload:'P010 encode', settings:'40 Mbps', expected:1920, frames:1920,
        verified:true, dropped:0, stalls:0, begin:11.5, end:43.5,
        samples: Array.from({length:37},(_,i)=>({at:10+i,microamps:-500000 - (i%2)*100000,
            microvolts:8000000,status:'Discharging',external:false,brightness:400,profile:'balanced',
            soc:64,batteryC:31,videoC:45,gpuC:44}))};
}
test('pack energy integrates clipped intervals and retains the sign of a change', () => {
    const a=trial(),b=trial();
    b.samples.forEach(s=>s.microamps/=2);
    const x=compareEnergy(a,b);
    assert.ok(Math.abs(x.before.joules-140.8)<1e-9);
    assert.ok(Math.abs(x.before.watts-4.4)<1e-9);
    assert.ok(Math.abs(x.before.milliJoulesPerFrame-4400/60)<1e-9);
    assert.equal(x.wattsChangePercent,-50);
    assert.equal(compareEnergy(b,a).energyPerPictureChangePercent,100);
});
test('linear interpolation clips both unsampled endpoints',()=>{
    const a=trial();
    for(const s of a.samples){s.microvolts=1000000;s.microamps=-100000*s.at;}
    assert.ok(Math.abs(energy(a).joules-88)<1e-9);
    a.samples.at(-1).status='Charging';
    assert.ok(Math.abs(energy(a).joules-88)<1e-9);
});
for(const [what,change] of Object.entries({
    'external input':a=>a.samples[12].external=true,
    'charging':a=>a.samples[6].status='Charging',
    'positive current':a=>a.samples[9].microamps=600000,
    'stale current':a=>a.samples.forEach(s=>s.microamps=-400000),
    'bad voltage':a=>a.samples[9].microvolts=NaN,
    'no coverage':a=>a.samples.pop() && a.samples.splice(-2),
    'out of order':a=>a.samples.reverse(),
    'time gap':a=>a.samples.splice(2,3),
    'partial count':a=>a.frames--,
    'too short':a=>a.begin=25,
    'dropped frames':a=>a.dropped++,
    'playback stall':a=>a.stalls++,
    'absent proof':a=>delete a.verified,
    'boot':a=>a.boot='different',
    'profile':a=>a.samples[10].profile='performance',
    'panel':a=>a.display='DP',
    'brightness':a=>a.samples[8].brightness=300,
    'source':a=>a.source='unrelated',
    'workload':a=>a.workload='AVC encode',
    'settings':a=>a.settings='50 Mbps',
    'slow output':a=>a.end=44.5,
    'thermal sample':a=>delete a.samples[6].videoC,
    'battery level':a=>a.samples.forEach(s=>s.soc=37),
    'hotter start':a=>a.samples.forEach(s=>s.videoC+=20),
    'battery drift':a=>a.samples.forEach(s=>s.batteryC+=3)
})) test('reject '+what,()=>{
    const b=trial();change(b);
    assert.throws(()=>compareEnergy(trial(),b));
});
