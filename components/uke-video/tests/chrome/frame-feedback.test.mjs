// SPDX-License-Identifier: MIT
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {frameFeedback} from './frame-feedback.mjs';

const submit = 'VideoFrameSubmitter::SubmitFrame';
const stream = 'VideoFrameSubmitter';
const pre = 'Pre-submit buffering';
const quad = 'VideoFrameResourceProvider::AppendQuads';
const dropped = 'VideoFramesDropped';
const desc = 'format:PIXEL_FORMAT_NV12 storage_type:OPAQUE coded_size:3840x2160 visible_rect:0,0 3840x2160 natural_size:3840x2160 ';

function sample({pts = [0, 17000, 33000, 50000, 67000], gaps = [16667, 16666, 16667, 16667]} = {}) {
    const traceEvents = [];
    let at = 110000;
    for (const [i, time] of pts.entries()) {
        const pid = 147, tid = 7;
        const s = 100000 + 16667 * i;
        // These two IDs collapse to the same JavaScript Number.
        const id2 = {local: i % 2 ? '0xf000000000000002' : '0xf000000000000001'};
        const item = (name, ph, ts, extra) =>
            traceEvents.push({name, ph, pid, tid, ts, cat: 'media', args: {}, ...extra});
        item(stream, 'b', s - 500, {id2});
        item(pre, 'b', s - 500, {id2});
        item(submit, 'X', s, {dur: 75, args:{frame: desc + 'timestamp:' + time + ' color_space: {}'}});
        item(pre, 'e', s + 20, {id2});
        item(quad, 'X', s + 24, {dur: 28});
        if (i) at += gaps[i - 1];
        item(stream, 'e', at, {id2});
    }
    return {traceEvents, metadata:{trace_processor_stats:{traced_chunks_discarded:0, perf_aux_lost:0}}};
}

function of(t, name, ph) {
    return t.traceEvents.filter(e => e.name === name && (!ph || ph === e.ph));
}

test('orders the actual feedback endpoints and allows track reuse', () => {
    const t = sample();
    t.traceEvents.reverse();
    const result = frameFeedback(t);
    assert.equal(result.paired, 5);
    assert.equal(result.drops, 0);
    assert.equal(result.noQuad, 0);
    assert.equal(result.inFlight, 0);
    assert.equal(result.adjacent.count, 4);
    assert.equal(result.adjacent.maxUs, 16667);
    assert.equal(result.adjacent.atLeast25ms, 0);
});

test('measures a long interval even when the browser drop counter is zero', () => {
    const r = frameFeedback(sample({gaps:[16667, 27778, 6944, 16667]}));
    assert.equal(r.drops, 0);
    assert.equal(r.adjacent.atLeast25ms, 1);
    assert.equal(r.adjacent.minUs, 6944);
    assert.equal(r.adjacent.maxUs, 27778);
});

test('separates duplicate requests, skipped media timestamps and tail in flight', () => {
    const t = sample({pts:[0, 17000, 50000, 67000, 83000]});
    const duplicate = {...of(t, submit)[0], ts:100120};
    t.traceEvents.push(duplicate, {name:dropped, pid:147, tid:13, ts:187000, ph:'I', args:{count:1}});
    t.traceEvents = t.traceEvents.filter(e => e !== of(t, stream, 'e').at(-1));
    const r = frameFeedback(t);
    assert.equal(r.drops, 1);
    assert.equal(r.noQuad, 1);
    assert.equal(r.repeatedWithoutQuad, 1);
    assert.equal(r.mediaHoles, 1);
    assert.equal(r.inFlight, 1);
    assert.equal(r.adjacent.count, 2);
});

test('keeps zero and negative feedback intervals visible', () => {
    for (const gap of [0, -100]) {
        const r = frameFeedback(sample({gaps:[17000, 28000, gap, 16000]}));
        assert.equal(r.adjacent.nonIncreasing, 1);
    }
});

test('does not treat a still first picture as steady playback', () => {
    const t = sample({gaps:[216667,16666,16667,16667]});
    for (const e of t.traceEvents) if (e.name !== stream || e.ph !== 'e') {
        if (e.ts > 105000) e.ts += 200000;
    }
    const r = frameFeedback(t);
    assert.equal(r.adjacent.atLeast25ms, 1);
    assert.equal(r.afterFirst.adjacent.atLeast25ms, 0);
    assert.equal(r.afterFirst.adjacent.count, 3);
});

for (const [label, breakIt] of [
    ['missing health data', t => delete t.metadata],
    ['dropped trace data', t => t.metadata.trace_processor_stats.perf_aux_lost++],
    ['missing feedback in the middle', t => t.traceEvents.splice(5, 1)],
    ['no video', t => t.traceEvents = []],
    ['wrong screen size', t => of(t, submit)[0].args.frame = desc.replace('3840','1920') + 'timestamp:0'],
    ['30 fps instead of 60', t => of(t, submit).forEach((e,i)=>e.args.frame = desc + 'timestamp:' + Math.round(i*1e6/30))],
    ['video clock reversal', t => of(t, submit)[3].args.frame = desc + 'timestamp:10'],
    ['ambiguous quad', t => t.traceEvents.push(of(t, quad)[0])],
    ['second renderer', t => of(t, submit)[1].pid++],
    ['quad from another thread', t => of(t, quad)[0].tid++],
    ['timing outside submission', t => of(t, pre, 'e')[0].ts += 100],
    ['malformed trace id', t => of(t, stream, 'e')[0].id2 = {local: 1234}],
    ['wrong decode timestamp', t => of(t, pre, 'b')[1].ts++],
    ['non-integer drop count', t => t.traceEvents.push({name:dropped,pid:147,tid:12,ts:200000,ph:'I',args:{count:0.1}})],
]) test('rejects ' + label, () => {
    const t = sample();
    breakIt(t);
    assert.throws(() => frameFeedback(t));
});

test('flags a hole just before the last unconfirmed submission', () => {
    const t = sample({pts:[0,17000,33000,50000,83000]});
    t.traceEvents.pop();
    const r = frameFeedback(t);
    assert.equal(r.inFlight, 1);
    assert.equal(r.submittedMediaHoles, 1);
    assert.equal(r.mediaHoles, 0);
});

test('rejects a resource operation extending past the enclosing submit', () => {
    const t = sample();
    of(t, quad)[2].dur += 500;
    assert.throws(() => frameFeedback(t));
});

test('counts an attempted unique picture without its quad', () => {
    const t = sample({pts:[0,17000,50000,67000,83000]});
    t.traceEvents.push({...of(t, submit)[1], ts:121000, args:{frame:desc+'timestamp:33000'}});
    const r = frameFeedback(t);
    assert.equal(r.mediaHoles, 1);
    assert.equal(r.noQuad, 1);
    assert.equal(r.repeatedWithoutQuad, 0);
});

test('a wholly different pixel format within the same trace is rejected', () => {
    const t = sample();
    const s = of(t, submit)[2];
    s.args.frame = s.args.frame.replace('NV12','P010LE');
    assert.throws(() => frameFeedback(t));
});

test('summary omits unrelated trace content and source tags', () => {
    const t = sample();
    t.traceEvents.push({name:'Other', args:{url:'sensitive.example'}});
    for (const s of of(t, submit)) s.args.frame += ' opaque: sensitive.example';
    assert.doesNotMatch(JSON.stringify(frameFeedback(t)),/sensitive/);
});

test('keeps overlapping tracks separate when two pictures are awaiting feedback', () => {
    const t = sample();
    for (const item of of(t, stream, 'e')) item.ts += 10000;
    const r = frameFeedback(t);
    assert.equal(r.paired, 5);
    assert.equal(r.adjacent.maxUs, 16667);
});

test('rejects a new decode on an occupied track', () => {
    const t = sample();
    of(t, stream, 'e')[0].ts += 30000;
    assert.throws(() => frameFeedback(t));
});

const audioRender = 'AudioRendererImpl::Render';
const videoRender = 'VideoRendererImpl::Render';

function withAudio() {
    const t = sample();
    for (const ts of [100000,116667,133334,150001,166668]) {
        t.traceEvents.push({name:videoRender, cat:'media', ph:'X', pid:147, tid:10, ts, dur:12, args:{id:3}});
    }
    for (const [i,delay] of [70,70,70,60,60,60,60,60].entries()) {
        const ts = 90000 + 10000*i;
        t.traceEvents.push({name:audioRender, cat:'media', ph:'X', pid:147, tid:11, ts, dur:76,
            args:{id:3,'delay_timestamp (ms)':ts/1000, 'playout_delay (ms)':delay}});
    }
    return t;
}

const withClock = t => frameFeedback(t, {audioClock:true}).audioClock;
function loss(t, ts, count = 1) {
    t.traceEvents.push({name:dropped, ph:'I', pid:147, tid:12, ts, args:{id:3, count}});
}

test('reports audio timing only on request', () => {
    const t = withAudio();
    assert.deepEqual(frameFeedback(t), frameFeedback(sample()));
    assert.throws(() => withClock(sample()));
    const a = withClock(t);
    assert.equal(a.callbacks,8);
    assert.equal(a.medianPeriodUs,10000);
    assert.deepEqual(a.delayUs,{min:60000,median:60000,max:70000});
    assert.deepEqual(a.stepErrorUs,{min:-10000,median:0,max:0});
    assert.equal(a.largeSteps,1);
    assert.equal(a.dropsWithinOneFrame,0);
    assert.equal(a.dropsOutsideAudio,0);
});

test('pairs drop counts with preceding changes on one media clock', () => {
    const t = withAudio();
    loss(t,119999);
    loss(t,120000,2);
    loss(t,136666,3);
    loss(t,136667,4);
    loss(t,161000,5);
    t.traceEvents.reverse();
    const a = withClock(t);
    assert.equal(a.dropsWithinOneFrame,5);
    assert.equal(a.dropsOutsideAudio,5);
    assert.equal(frameFeedback(t).drops,15);
});

test('uses microseconds, includes delay rises and counts overlapping windows once', () => {
    const t = withAudio();
    const rows = of(t,audioRender);
    for (const [i,e] of rows.entries()) {
        e.args['playout_delay (ms)'] = [45,45,45,53.334,45,45,45,45][i];
        e.ts += i === 2 ? 999 : 0;
    }
    loss(t,130010,2);
    const a = withClock(t);
    assert.equal(a.largeSteps,2);
    assert.equal(a.dropsWithinOneFrame,2);
    assert.equal(a.stepErrorUs.max,8334);
    assert.equal(a.stepErrorUs.min,-8334);
    rows[3].args['playout_delay (ms)'] = 53.333;
    assert.equal(withClock(t).largeSteps,0);
});

test('ignores unrelated data and never returns audio or video identifiers', () => {
    const t = withAudio();
    of(t,audioRender)[1].args.url = 'private.example';
    for(const e of t.traceEvents)if(e.args.id!==undefined)e.args.id=91584173;
    assert.doesNotMatch(JSON.stringify(withClock(t)),/private|91584173/);
});

for (const [reason, change] of [
    ['renderer process', (a) => { a[2].pid++; }],
    ['audio thread', (a) => { a[2].tid++; }],
    ['audio player', (a) => { a[2].args.id++; }],
    ['video player', (a,v) => { v[3].args.id++; }],
    ['video timing', (a,v) => { v[2].ts=NaN; }],
    ['missing video renderer', (a,v) => { for(const e of v)e.name='other'; }],
    ['missing player', (a) => { delete a[4].args.id; }],
    ['loss from a different player', (a,v,d) => { d[0].args.id++; }],
    ['too few samples', (a) => { for (const e of a.slice(3))e.name='other'; }],
    ['invalid phase', (a) => { a[0].ph='B'; }],
    ['bad clock', (a) => { a.at(-1).args['delay_timestamp (ms)']='NaN'; }],
    ['clock reset', (a) => { a.at(-1).args['delay_timestamp (ms)']=55; }],
    ['negative delay', (a) => { a.at(-1).args['playout_delay (ms)']=-1; }],
    ['overflow', (a) => { a.at(-1).args['playout_delay (ms)']=Number.MAX_SAFE_INTEGER; }],
    ['timestamp collision', (a) => { a[1].ts = a[0].ts; }],
    ['disjoint audio', (a) => { for(const e of a)e.ts+=300000; }],
]) {
    test('rejects ambiguous audio timing for '+reason, () => {
        const t=withAudio();
        loss(t,125000);
        change(of(t,audioRender), of(t,videoRender), of(t,dropped));
        assert.throws(() => withClock(t));
    });
}

const update = 'VideoFrameCompositor::UpdateCurrentFrame';
function deadlines() {
    const t = withAudio();
    for (const [i, width] of [16667, 16666, 16750, 16750, 16750].entries()) {
        const start = 110000 + Math.round(i * 1e6 / 60);
        t.traceEvents.push({name:update, ph:'X', pid:147, tid:7, ts:start - 12000, dur:125,
            args:{deadline_min:start, deadline_max:start + width}});
    }
    return t;
}
const deadlineClock = t => frameFeedback(t, {deadlines:true}).deadlines;

test('separates video deadline widths from the actual step in their start times', () => {
    const t = deadlines();
    const d = deadlineClock(t);
    assert.deepEqual(frameFeedback(t), frameFeedback(sample()));
    assert.equal(d.width.count, 5);
    assert.equal(d.width.minUs, 16666);
    assert.equal(d.width.medianUs, 16750);
    assert.equal(d.step.count, 4);
    assert.equal(d.step.medianUs, 16667);
    assert.equal(d.medianDifferenceUs, 83);
    assert.equal(d.outsideRounding, 3);
    assert.deepEqual(frameFeedback(t, {deadlines:true, audioClock:true}).audioClock, withClock(t));
    assert.deepEqual(deadlineClock({...t, traceEvents:t.traceEvents.toReversed()}), d);
});

test('keeps a missed deadline visible with unchanged widths', () => {
    const t = deadlines();
    const rows = of(t,update);
    for (const e of rows) e.args.deadline_max = e.args.deadline_min + 16666;
    rows.at(-1).args.deadline_min += 16666;
    rows.at(-1).args.deadline_max += 16666;
    const d = deadlineClock(t);
    assert.equal(d.outsideRounding, 0);
    assert.equal(d.step.atLeast25ms, 1);
    assert.equal(d.step.maxUs, 33333);
});

for (const [reason, change] of [
    ['no updates', rows => { for (const e of rows) e.name='other'; }],
    ['insufficient coverage', rows => { for (const e of rows.slice(2)) e.name='other'; }],
    ['wrong process', rows => { rows[1].pid++; }],
    ['wrong thread', rows => { rows[0].tid++; }],
    ['invalid phase', rows => { rows[1].ph='I'; }],
    ['overlap', rows => { rows[0].dur=50000; }],
    ['disjoint interval', rows => { for (const e of rows) e.ts+=500000; }],
    ['unsafe timestamp', rows => { rows[1].ts=Number.MAX_SAFE_INTEGER; }],
    ['missing deadline', rows => { delete rows[2].args.deadline_min; }],
    ['wrong units', rows => { rows[0].args.deadline_max=16750.1; }],
    ['backwards window', rows => { rows[1].args.deadline_max=1; }],
    ['clock reset', rows => { rows[2].args.deadline_min=1000; }],
]) {
    test('rejects a deadline trace with '+reason, () => {
        const t = deadlines();
        change(of(t,update));
        assert.throws(() => deadlineClock(t));
    });
}
