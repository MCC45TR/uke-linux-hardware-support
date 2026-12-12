// SPDX-License-Identifier: MIT
// Synthetic telemetry for parser checks. No media file or playback.
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {verify, hasMediaError} from './hdr-contract.mjs';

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
