// SPDX-License-Identifier: MIT
// Synthetic telemetry for parser checks. No media file or playback.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {checkDuration, verify, hasMediaError} from './hdr-contract.mjs';

function fixture(transfer = 'PQ') {
    const id = 'abcdefghijk';
    const properties = {
        kResolution: '3840x2160', kVideoDecoderName: 'VaapiVideoDecoder',
        kIsPlatformVideoDecoder: 'true',
        kVideoTracks: JSON.stringify([{codec: 'vp9', profile: 'vp9 profile2',
            'natural size': '3840x2160', 'color space': {
                primaries: 'BT2020', transfer, matrix: 'BT2020_NCL'}}])
    };
    const samples = Array.from({length: 61}, (_, i) => ({
        id, wall: i * 1000, time: i, total: 600 + i * 60, dropped: 0,
        width: 3840, height: 2160, rate: 1, visible: true, fullscreen: true, hdrDisplay: true,
        ad: false, paused: false, seeking: false, ready: 4, error: false, ended: false,
        resolution: '3840x2160@60 / 3840x2160@60', quality: 'hd2160',
        codecs: 'vp09.02.51.10.01.09.' + (transfer === 'PQ' ? '16' : '18') + '.09.00 (337) / opus (251)'
    }));
    return {browser: 'Chrome/159.0', id, seconds: 60, properties, faults: [], samples,
        frames: {count: 3600, holes: 0, discontinuities: 0, maxGapMs: 20.8}};
}

for (const transfer of ['PQ', 'HLG'])
    test('accept consistent ' + transfer + ' metadata', () => {
        const result = verify(fixture(transfer));
        assert.equal(result.transfer, transfer);
        assert.equal(result.total, 3600);
    });

const bad = {
    'unreported interruption': r => r.events = [{type: 'waiting'}],
    'one dropped frame': r => r.samples.at(-1).dropped++,
    'startup loss hidden by delta': r => r.samples.forEach(s => s.dropped = 3),
    'browser decoder fallback': r => r.properties.kIsPlatformVideoDecoder = 'false',
    'stale hardware decoder': r => r.faults.push('decoder or format changed'),
    'incompatible track': r => r.properties.kVideoTracks = r.properties.kVideoTracks.replace('BT2020', 'BT709'),
    'unknown transfer': r => r.properties.kVideoTracks = r.properties.kVideoTracks.replace('PQ', 'unknown'),
    'conflicting PQ and HLG': r => r.samples.forEach(s => s.codecs = s.codecs.replace('.16.', '.18.')),
    'mismatched profile': r => r.samples[8].codecs = 'vp09.00.51.08',
    'unknown depth': r => r.samples[8].codecs = 'vp9',
    'lost HDR display': r => r.samples[7].hdrDisplay = false,
    'resolution switched': r => r.samples[10].width /= 2,
    'resolution changed briefly': r => r.faults.push('resize'),
    'unverified frame rate': r => r.samples[6].resolution = '3840x2160',
    'background playback': r => r.samples[4].visible = false,
    'ad during playback': r => r.samples[44].ad = true,
    'buffer wait': r => r.faults.push('waiting'),
    'missing counters': r => delete r.samples[30].total,
    'counter reset': r => r.samples[40].total = 1,
    'lost callback': r => r.frames.holes++,
    'insufficient presentations': r => r.frames.count -= 12,
    'presentation gap': r => r.frames.maxGapMs = 34,
    'media clock stopped': r => r.samples[55].time--,
    'short observation': r => r.samples.pop(),
};
for (const [name, change] of Object.entries(bad))
    test('reject ' + name, () => {
        const r = fixture();
        change(r);
        assert.throws(() => verify(r));
    });

test('empty Media.playerErrorsRaised snapshot carries no decoder failure', () => {
    assert.equal(hasMediaError({playerId: 'video', errors: []}), false);
});

test('real and malformed Media.playerErrorsRaised events fail closed', () => {
    for (const payload of [null, {}, {errors: {}}, {errors: [{code: 1}]}])
        assert.equal(hasMediaError(payload), true);
});

function sdr() {
    const r = fixture();
    r.range = 'sdr';
    const [track] = JSON.parse(r.properties.kVideoTracks);
    track.profile = 'vp9 profile0';
    track['color space'] = {primaries: 'BT709', transfer: 'BT709', matrix: 'BT709'};
    r.properties.kVideoTracks = JSON.stringify([track]);
    for (const s of r.samples) {
        s.hdrDisplay = false;
        s.codecs = 'vp09.00.51.08.01.01.01.01.00 (315) / opus (251)';
        s.color = 'bt709 / bt709';
    }
    return r;
}

test('SDR is explicit and does not depend on the HDR capability of the display', () => {
    const r = sdr();
    assert.equal(verify(r).transfer, 'BT709');
    r.samples.forEach(s => { s.hdrDisplay = true; });
    assert.equal(verify(r).total, 3600);
    delete r.range;
    assert.throws(() => verify(r));
    assert.throws(() => verify({...fixture(), range: 'sdr'}));
    assert.throws(() => verify({...fixture(), range: 'auto'}));
});

for (const [name, change] of Object.entries({
    'one dropped frame': bad['one dropped frame'],
    'startup loss': bad['startup loss hidden by delta'],
    'decoder fallback': bad['browser decoder fallback'],
    'presentation gap': bad['presentation gap'],
    'callback hole': bad['lost callback'],
    'buffer wait': bad['buffer wait'],
    'absent color': r => delete r.samples[12].color,
    'inconsistent colors': r => r.samples[5].color = 'smpte2084 (PQ) / bt2020',
    'unknown transfer': r => r.properties.kVideoTracks = r.properties.kVideoTracks.replace('"transfer":"BT709"', '"transfer":"unknown"'),
    '10 bit': r => r.samples.forEach(s => { s.codecs = 'vp09.00.51.10'; }),
    'wrong VP9 level': r => r.samples.forEach(s => { s.codecs = 'vp09.00.41.08'; }),
    'inconsistent codec color': r => r.samples.forEach(s => { s.codecs = 'vp09.00.51.08.01.09.16.09.00'; }),
    '30 fps': r => r.samples[8].resolution = '3840x2160@30 / 3840x2160@60'
})) test('SDR rejects ' + name, () => {
    const r = sdr();
    change(r);
    assert.throws(() => verify(r));
});

test('long windows are limited to playback, with the existing encoder bound', () => {
    for (const seconds of [NaN, 59, 60.1, 10801, Infinity])
        assert.throws(() => checkDuration(seconds));
    checkDuration(10800);
    checkDuration(240, 'vp09.00.51.08');
    assert.throws(() => checkDuration(241, 'vp09.00.51.08'));
});

test('accept 2.5 hours of continuous playback and reject a loss near the end', () => {
    const run = fixture();
    const first = run.samples[0];
    run.seconds = 9000;
    run.samples = Array.from({length: run.seconds + 1}, (_, i) =>
        ({...first, wall: i * 1000, time: i, total: first.total + i * 60}));
    run.frames.count = run.seconds * 60;
    assert.equal(verify(run).total, 540000);
    run.samples.at(-2).dropped = 1;
    assert.throws(() => verify(run), /reported dropped/);
    run.samples.at(-2).dropped = 0;
    run.samples[59].time -= 0.5;
    assert.throws(() => verify(run), /clock stalled/);
});
