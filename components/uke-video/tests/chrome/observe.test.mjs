// SPDX-License-Identifier: MIT
// Drive the serialized page observer with deterministic, synthetic events.
import test from 'node:test';
import assert from 'node:assert/strict';
import {runInNewContext} from 'node:vm';
import {observe} from './observe.mjs';
import {openEncoder} from './encoder.mjs';
import {checkSample} from './hdr-contract.mjs';

async function simulate(inject = '', codec = '', sdr = false, seconds = 60) {
    const id = 'abcdefghijk';
    let now = 0, frame = 0, handle, next, closed = 0, encoderClosed = false;
    const colorSpace = sdr ? {primaries: 'bt709', transfer: 'bt709', matrix: 'bt709'}
        : {primaries: 'bt2020', transfer: 'pq', matrix: 'bt2020-ncl'};
    const v = Object.assign(new EventTarget(), {
        videoWidth: 3840, videoHeight: 2160, readyState: 4, playbackRate: 1,
        paused: false, ended: false, seeking: false, isConnected: true,
        buffered: {length: 0}, getClientRects: () => [1],
        getVideoPlaybackQuality: () => ({totalVideoFrames: frame + 1,
            droppedVideoFrames: inject === 'drop' && frame > 99 ? 1 : 0}),
        requestVideoFrameCallback(fn) { next = fn; return handle = frame + 1; },
        cancelVideoFrameCallback(h) { assert.equal(h, handle); next = undefined; }
    });
    const host = {querySelector: () => v, getVideoData: () => ({video_id: id}),
        classList: {contains: () => false}, getPlaybackQuality: () => 'hd2160',
        getStatsForNerds: () => ({resolution: '3840x2160@60',
            codecs: sdr ? 'vp09.00.51.08' : 'vp09.02.51.10', color: sdr ? 'bt709 / bt709' : 'PQ'})};
    const document = Object.assign(new EventTarget(), {hidden: false, querySelector: () => host,
        fullscreenElement: {contains: el => el === v}});
    const hdr = Object.assign(new EventTarget(), {matches: !sdr});
    const [mediaShift, submissionShift] = {
        hole: [0, 1], sparse: [4, 4], missing: [2, 0], mixed: [6, 3],
        duplicate: [-1, 0], long: [600, 599], reverse: [-2, 0],
        uneven: [0.5, 0], reset: [0, -1]
    }[inject] ?? [0, 0];
    const rate = inject === 'mixed' ? 60000 / 1001 : 60;
    const env = {document, matchMedia: () => hdr, performance: {now: () => now},
        clearTimeout() {},
        setTimeout(done, ms) {
            if (ms === 3000) return 42;
            assert.equal(ms, 1000);
            for (let i = 0; i < 60 && next; i++) {
                ++frame;
                const cb = next;
                next = undefined;
                if (frame === 3541 && inject === 'minute') v.dispatchEvent(new Event('waiting'));
                if (frame === 30 && inject === 'wait') v.dispatchEvent(new Event('waiting'));
                cb(now, {width: 3840, height: 2160,
                    mediaTime: inject === 'no-pts' ? NaN : (frame + (frame >= 33 ? mediaShift : 0)) / rate,
                    expectedDisplayTime: inject === 'no-time' ? undefined : frame * 1000 / rate,
                    processingDuration: inject === 'timing' ? (frame % 100) / 1000 : 0.012,
                    presentedFrames: inject === 'zero' ? 0 : frame + (frame >= 33 ? submissionShift : 0)});
            }
            now += ms;
            v.currentTime = now / 1000;
            done();
        },
        VideoFrame: class {
            constructor(video, options) {
                assert.equal(video, v);
                Object.assign(this, options, {colorSpace, displayWidth: 3840, displayHeight: 2160});
            }
            close() { ++closed; }
        },
        VideoEncoder: class {
            static async isConfigSupported() { return {supported: inject !== 'unsupported'}; }
            constructor({output}) { this.output = output; this.encodeQueueSize = 0; }
            configure(config) { assert.equal(config.hardwareAcceleration, 'prefer-hardware'); }
            encode({timestamp}) {
                if (frame === 17 && inject === 'loss') return;
                this.output({timestamp, byteLength: 10}, {decoderConfig: {
                    codec, codedWidth: 3840, codedHeight: 2160,
                    colorSpace: inject === 'color' ? {} : colorSpace}});
            }
            async flush() {}
            close() { encoderClosed = true; }
        }};
    v.currentTime = 0;
    const result = await runInNewContext('(' + observe + ')("' + id +
        '",' + seconds + ',"' + (sdr ? 'BT709' : 'PQ') + '",' + checkSample + ',"' + codec + '",' + openEncoder + ')', env);
    assert.equal(next, undefined);
    if (codec && inject !== 'unsupported') {
        assert.equal(closed, result.encoding.submitted);
        assert.ok(encoderClosed);
    }
    return result;
}

test('capture one minute and release all observer callbacks', async () => {
    const r = await simulate();
    assert.equal(r.samples.length, 61);
    assert.equal(r.frames.count, 3600);
    assert.equal(r.frames.discontinuities, 0);
    assert.equal(r.faults.length, 0);
});
test('stop on a single reported drop', async () => {
    const r = await simulate('drop');
    assert.match(r.faults[0], /dropped/);
    assert.equal(r.samples.length, 3);
});
test('catch a transient buffer wait', async () => {
    assert.equal((await simulate('wait')).faults[0], 'waiting');
});
test('separate callback holes from browser-reported loss', async () => {
    const r = await simulate('hole');
    assert.equal(r.frames.holes, 1);
    assert.equal(r.samples.at(-1).dropped, 0);
});
test('count submissions without callbacks independently of missing source intervals', async () => {
    const {frames, samples} = await simulate('sparse');
    assert.equal(frames.holes, 1);
    assert.equal(frames.unobservedSubmissions, 4);
    assert.equal(frames.missingIntervals, 0);
    assert.equal(frames.extraSubmissions, 0);
    assert.equal(frames.firstMismatch, null);
    assert.equal(samples.at(-1).dropped, 0);
});
for (const [name, missing, unseen, extra] of [
    ['missing', 2, 0, 0], ['mixed', 3, 3, 0], ['duplicate', 0, 0, 1], ['hole', 0, 1, 1]
]) {
    test('report a media clock mismatch with ' + name + ' submissions', async () => {
        const {frames, samples} = await simulate(name);
        assert.equal(frames.missingIntervals, missing);
        assert.equal(frames.unobservedSubmissions, unseen);
        assert.equal(frames.extraSubmissions, extra);
        assert.equal(frames.firstMismatch.submissions, unseen + 1);
        assert.equal(frames.firstMismatch.intervals, unseen + 1 + missing - extra);
        assert.ok(frames.firstMismatch.mediaTime >= 0.53);
        assert.equal(samples.at(-1).dropped, 0);
    });
}
for (const name of ['long', 'reverse', 'uneven']) {
    test('leave ambiguous timestamps unclassified for ' + name, async () => {
        const {frames} = await simulate(name);
        assert.equal(frames.unknownIntervals, 1);
        assert.equal(frames.missingIntervals, 0);
        assert.equal(frames.extraSubmissions, 0);
        assert.equal(frames.firstMismatch, null);
        assert.ok(frames.discontinuities > 0);
    });
}
for (const name of ['reset', 'zero', 'no-pts', 'no-time']) {
    test('stop on invalid submission metadata for ' + name, async () => {
        const {faults} = await simulate(name);
        assert.match(faults[0], /submission/);
    });
}
for (const codec of ['vp09.02.51.10', 'hvc1.2.4.L153.B0'])
    test('count encoded timestamps for ' + codec, async () => {
        const r = await simulate('', codec);
        assert.equal(r.faults.length, 0);
        assert.equal(r.encoding.encoded, 3600);
    });
for (const issue of ['unsupported', 'loss', 'color'])
    test('refuse encoder ' + issue, async () => {
        const r = await simulate(issue, 'vp09.02.51.10');
        assert.ok(r.faults.length > 0);
    });

for (const codec of ['', 'vp09.00.51.08', 'avc1.640034', 'hvc1.1.6.L153.B0'])
    test('verify SDR observer and ' + (codec || 'playback only'), async () => {
        const r = await simulate('', codec, true);
        assert.equal(r.faults.length, 0);
        assert.equal(r.frames.count, 3600);
        if (codec) assert.equal(r.encoding.encoded, 3600);
    });

test('report a transient wait at 59 seconds during a longer SDR observation', async () => {
    const run = await simulate('minute', '', true, 150);
    assert.equal(run.faults[0], 'waiting');
    assert.equal(run.events[0].type, 'waiting');
    assert.equal(run.events[0].mediaTime, 59);
    assert.equal(run.events[0].total, 3542);
    assert.equal(run.events[0].dropped, 0);
    assert.equal(run.events[0].buffered, 0);
});

test('measure 9000 seconds with one continuous callback sequence', async () => {
    const run = await simulate('', '', true, 9000);
    assert.equal(run.faults.length, 0);
    assert.equal(run.frames.count, 540000);
    assert.equal(run.frames.holes, 0);
    assert.equal(run.frames.unobservedSubmissions, 0);
    assert.equal(run.frames.missingIntervals, 0);
    assert.equal(run.frames.extraSubmissions, 0);
    assert.equal(run.frames.unknownIntervals, 0);
    assert.equal(run.frames.firstMismatch, null);
    assert.equal(run.frames.discontinuities, 0);
    assert.equal(run.frames.p95ProcessingMs, 12);
    assert.equal(run.samples.length, 9001);
});

test('count repeated processing durations at the original zero-based p95 rank', async () => {
    const run = await simulate('timing');
    assert.equal(run.frames.p95ProcessingMs, 95);
});
