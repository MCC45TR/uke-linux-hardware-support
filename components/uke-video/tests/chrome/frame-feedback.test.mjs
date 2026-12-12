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
