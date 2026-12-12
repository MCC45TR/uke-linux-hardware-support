// SPDX-License-Identifier: MIT
// Chrome Media domain and YouTube Stats for Nerds must agree on the stream.
import assert from 'node:assert/strict';

export function track(properties, range = 'hdr') {
    assert.ok(range === 'hdr' || range === 'sdr');
    assert.equal(properties.kVideoDecoderName, 'VaapiVideoDecoder', 'VA decoder inactive');
    assert.equal(String(properties.kIsPlatformVideoDecoder), 'true', 'non-platform decoder');
    assert.equal(properties.kResolution, '3840x2160');
    const tracks = JSON.parse(properties.kVideoTracks);
    assert.equal(tracks.length, 1);
    const t = tracks[0];
    assert.equal(t.codec, 'vp9');
    assert.equal(t['natural size'], '3840x2160');
    const color = t['color space'];
    if (range === 'sdr') {
        assert.equal(t.profile, 'vp9 profile0');
        for (const field of ['primaries', 'transfer', 'matrix']) assert.equal(color[field], 'BT709');
        return 'BT709';
    }
    assert.equal(t.profile, 'vp9 profile2');
    assert.equal(color.primaries, 'BT2020');
    assert.match(color.matrix, /^BT2020_?NCL$/);
    if (/^(PQ|SMPTEST2084|SMPTE_ST_2084)$/.test(color.transfer)) return 'PQ';
    if (/^(HLG|ARIB_STD_B67)$/.test(color.transfer)) return 'HLG';
    throw Error('Missing PQ or HLG transfer');
}

// This function is also serialized into the inspected page. Keep it standalone.
export function checkSample(s, transfer, id) {
    const sdr = transfer === 'BT709';
    if (!sdr && transfer !== 'PQ' && transfer !== 'HLG') throw Error('Unknown transfer');
    if (s.id !== id || s.visible !== true || s.fullscreen !== true || (!sdr && s.hdrDisplay !== true) || s.ad !== false ||
        s.width !== 3840 || s.height !== 2160 || s.rate !== 1 || ![3, 4].includes(s.ready) ||
        s.paused !== false || s.seeking !== false || s.ended !== false || s.error !== false || s.quality !== 'hd2160')
        throw Error('YouTube playback, visibility, display or resolution changed');
    if (!/^3840x2160@(?:60|59\.94)(?:\s*\/|$)/.test(s.resolution))
        throw Error('Missing current 2160p60 stream');
    const video = s.codecs?.split(/\s+/)[0] ?? '';
    if (sdr) {
        if (!/^vp09\.00\.51\.08(?:\.0[01]\.01\.01\.01\.0[01])?$/.test(video) ||
            !/^bt709\s*\/\s*bt709$/i.test(s.color))
            throw Error('Expected VP9 Profile 0 8-bit BT.709');
    } else {
        const codec = /^vp09\.02\.\d{2}\.10(?:\.0[01]\.09\.(16|18)\.09\.0[01])?$/.exec(video);
        if (!codec || (codec[1] && codec[1] !== (transfer === 'PQ' ? '16' : '18')))
            throw Error('Expected VP9 Profile 2 10-bit with matching HDR transfer');
    }
    if (!Number.isSafeInteger(s.total) || s.total < 1 || !Number.isSafeInteger(s.dropped) ||
        s.dropped < 0 || !Number.isFinite(s.time) || !Number.isFinite(s.wall))
        throw Error('Missing browser counters');
    if (s.dropped !== 0) throw Error('Chrome reported dropped frames');
}

export function checkDuration(seconds, codec) {
    const limit = codec ? 240 : 3 * 60 * 60;
    assert.ok(Number.isSafeInteger(seconds) && seconds >= 60 && seconds <= limit,
        'Expected an observation of 60 to ' + limit + ' seconds');
}

export function verify(report) {
    const {browser, id, seconds, properties, faults, samples, frames} = report;
    assert.match(browser, /^Chrome\/\d+\./);
    assert.match(id, /^[\w-]{11}$/);
    checkDuration(seconds, report.codec);
    const transfer = track(properties, report.range);
    assert.deepEqual(faults, []);
    if (report.events !== undefined) assert.deepEqual(report.events, [], 'playback interrupted');
    assert.equal(samples.length, seconds + 1);
    const first = samples[0], last = samples.at(-1);
    for (const [i, s] of samples.entries()) {
        checkSample(s, transfer, id);
        assert.equal(s.codecs, first.codecs, 'representation changed');
        if (!i) continue;
        const prev = samples[i - 1];
        const dt = s.wall - prev.wall;
        assert.ok(dt > 500 && dt < 1500 && s.total > prev.total, 'interrupted sampling');
        assert.ok(Math.abs((s.time - prev.time) * 1000 - dt) < 100, 'media clock stalled');
    }
    const elapsed = (last.wall - first.wall) / 1000;
    assert.ok(elapsed >= seconds - 0.01 && elapsed < seconds + 1);
    assert.ok(Math.abs(last.time - first.time - elapsed) < 0.1);
    const count = last.total - first.total;
    assert.ok(count >= elapsed * 59.94 - 2 && count <= elapsed * 60 + 2, 'frame count');
    assert.equal(frames.holes, 0, 'incomplete compositor observations');
    assert.equal(frames.discontinuities, 0, 'source or presentation gap');
    assert.ok(Number.isSafeInteger(frames.count) && Math.abs(frames.count - count) <= 2);
    assert.ok(frames.maxGapMs > 0 && frames.maxGapMs < 1000 * 1.75 / 59.94);
    if (report.codec) {
        const enc = report.encoding;
        assert.equal(enc?.codec, report.codec);
        assert.equal(enc?.submitted, frames.count);
        assert.equal(enc?.encoded, frames.count);
        assert.ok(enc.configurations > 0);
    }
    return {browser, transfer, encoding: report.encoding, seconds: elapsed, total: count, dropped: last.dropped,
        presented: frames.count, maxGapMs: frames.maxGapMs, p95ProcessingMs: frames.p95ProcessingMs};
}

// Media.enable replays a snapshot for every existing player. Chrome may
// send an empty error list, including for a healthy newly selected track.
export function hasMediaError(payload) {
    return !Array.isArray(payload?.errors) || payload.errors.length > 0;
}
