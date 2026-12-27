// SPDX-License-Identifier: MIT
// PC analysis of two same-boot intervals. Battery power is whole-device power.
import assert from 'node:assert/strict';

const positive = x => Number.isFinite(x) && x > 0;
const sorted = points => points.every((s, i) => !i || points[i-1].at < s.at);
const watts = s => -s.microamps * s.microvolts / 1e12;

export function energy(run) {
    const {begin, end, samples, frames} = run;
    assert.ok(positive(begin) && positive(end) && end - begin >= 30, 'Need at least 30 seconds');
    assert.ok(Number.isSafeInteger(frames) && frames > 0 && run.expected === frames,
        'Incomplete picture count');
    assert.equal(run.dropped, 0, 'Dropped pictures');
    assert.equal(run.stalls, 0, 'Stalled playback');
    assert.equal(run.verified, true, 'Workload incomplete');
    assert.ok(Array.isArray(samples) && samples.length > 1 && sorted(samples),
        'Telemetry must be strictly monotonic');
    const firstAfter = samples.findIndex(s => s.at >= end);
    const lastBefore = samples.findLastIndex(s => s.at <= begin);
    assert.ok(firstAfter > lastBefore && lastBefore >= 0, 'Interval lacks bracketing samples');
    const points = samples.slice(lastBefore, firstAfter + 1);
    assert.ok(new Set(points.map(p => p.microamps)).size > 1, 'No current variation');
    let joules = 0;
    for (const [i, s] of points.entries()) {
        assert.ok(positive(s.at), 'Invalid sample time');
        assert.ok(s.status === 'Discharging' && s.external === false, 'External supply or charging');
        assert.ok(Number.isSafeInteger(s.microamps) && s.microamps < 0 &&
            Number.isSafeInteger(s.microvolts) && s.microvolts > 0, 'Invalid signed pack telemetry');
        assert.ok(Number.isInteger(s.brightness) && s.brightness >= 0 &&
            s.brightness === points[0].brightness, 'Brightness changed or missing');
        assert.ok(Number.isFinite(s.batteryC) && Number.isFinite(s.videoC) && Number.isFinite(s.gpuC),
            'Missing thermal sample');
        assert.ok(Number.isFinite(s.soc) && s.soc >= 0 && s.soc <= 100, 'Missing battery level');
        assert.equal(s.profile, run.profile, 'Power profile changed');
        if (!i) continue;
        const prev = points[i - 1];
        const span = s.at - prev.at;
        assert.ok(span <= 2, 'Sample gap over two seconds');
        // Interpolate at the boundaries, never charge unrelated work to the run.
        const left = Math.max(begin, prev.at);
        const right = Math.min(end, s.at);
        const interpolate = t => watts(prev) + (watts(s) - watts(prev)) * (t - prev.at) / span;
        joules += (interpolate(left) + interpolate(right)) * (right - left) / 2;
    }
    assert.ok(positive(joules), 'No usable energy observation');
    const duration = end - begin;
    const peak = key => Math.max(...points.map(p => p[key]));
    return {samples: points.length, frames, duration, fps: frames / duration, joules,
        watts: joules / duration, milliJoulesPerFrame: joules * 1000 / frames,
        brightness: points[0].brightness, startSoc: points[0].soc, startBatteryC: points[0].batteryC,
        startVideoC: points[0].videoC, startGpuC: points[0].gpuC, peakBatteryC: peak('batteryC'),
        peakVideoC: peak('videoC'), peakGpuC: peak('gpuC')};
}

export function compareEnergy(before, after) {
    for (const key of ['boot', 'kernel', 'slot', 'profile', 'display', 'source', 'workload', 'settings']) {
        assert.ok(typeof before[key] === 'string' && before[key].trim(), 'Missing ' + key);
        assert.equal(before[key], after[key], 'Different ' + key);
    }
    const a = energy(before), b = energy(after);
    assert.equal(a.frames, b.frames, 'Frame counts differ');
    assert.equal(a.brightness, b.brightness, 'Brightness differs');
    assert.ok(Math.abs(a.startSoc - b.startSoc) <= 3, 'Different battery levels');
    assert.ok(Math.abs(a.startBatteryC - b.startBatteryC) <= 1, 'Different battery temperatures');
    assert.ok(Math.abs(a.startVideoC - b.startVideoC) <= 5 &&
        Math.abs(a.startGpuC - b.startGpuC) <= 5, 'Different video or GPU temperatures');
    assert.ok([a,b].every(r => Math.abs(r.fps - 60) <= 0.6), 'Throughput differs from 60 fps');
    const change = (x,y) => (y / x - 1) * 100;
    return {before: a, after: b, wattsChangePercent: change(a.watts, b.watts),
        energyPerPictureChangePercent: change(a.milliJoulesPerFrame, b.milliJoulesPerFrame)};
}
