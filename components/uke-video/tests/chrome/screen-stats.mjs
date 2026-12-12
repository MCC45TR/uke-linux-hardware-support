// SPDX-License-Identifier: MIT
// PC only. Read redacted, ordered observations of a single YouTube stats panel.
import assert from 'node:assert/strict';
import {readFileSync, statSync} from 'node:fs';
import {pathToFileURL} from 'node:url';

const uhd = '3840x2160@60 / 3840x2160@60';
const vp9 = /^vp09\.00\.\d{2}\.08(?:\.\d{2}){5} \(315\)(?: \/ (?:opus|mp4a\.40\.2) \(\d+\))?$/;

function sample(line, live) {
    const entry = line.match(/^(\d+(?:\.\d+)?) (\[.*\])$/);
    assert.ok(entry && line.length <= 1024, 'invalid observation');
    const time = Number(entry[1]);
    assert.ok(Number.isFinite(time), 'invalid clock');
    let fields;
    try { fields = JSON.parse(entry[2]); } catch { throw Error('invalid panel fields'); }
    assert.ok(Array.isArray(fields) && fields.every(s => typeof s === 'string'));
    const [viewport, resolution, codec, ...stats] = fields.map(s => s.trim());
    // Some live panels omit color. A VP9 profile cannot identify the transfer function.
    const color = live && /^\d+(?:\.\d+)? (?:Kbps|Mbps)$/.test(stats[0]) ? null : stats.shift();
    const [speed, activity, buffer, ...extra] = stats;
    const match = viewport?.match(/^[1-9]\d*x[1-9]\d*(?:\*\d+(?:\.\d+)?)? \/ (\d+) dropped of (\d+)$/);
    assert.ok(match, 'missing frame counters');
    const lost = Number(match[1]), frames = Number(match[2]);
    assert.ok(Number.isSafeInteger(frames) && Number.isSafeInteger(lost) && lost <= frames, 'invalid counters');
    assert.ok(resolution === uhd && vp9.test(codec) && (color === null || color === 'bt709 / bt709'),
        'unexpected rendition');
    assert.ok(/^\d+(?:\.\d+)? (?:Kbps|Mbps)$/.test(speed) &&
        /^\d+(?:\.\d+)? (?:KB|MB)$/.test(activity), 'missing transfer fields');
    assert.ok(/^\d+(?:\.\d+)? s$/.test(buffer), 'missing buffer health');
    assert.ok(extra.length <= 2 && extra.every(s => /^\d+(?:\.\d+)? s$/.test(s)), 'unexpected extra fields');
    const buffered = parseFloat(buffer);
    assert.ok(Number.isFinite(buffered), 'invalid buffer health');
    return {time, frames, lost, buffered, color, codec, viewport: viewport.split(' / ')[0]};
}

export function screenStats(log, seconds, {live = false} = {}) {
    assert.equal(typeof live, 'boolean');
    assert.ok(Number.isInteger(seconds) && seconds >= 60 && seconds <= 10800, 'invalid duration');
    const lines = log.replace(/\n$/, '').split('\n');
    assert.ok(lines.length >= 2 && lines.length <= 12000, 'invalid sample count');
    const samples = lines.map(line => sample(line, live));
    const first = samples[0], last = samples.at(-1);
    const elapsedSeconds = last.time - first.time;
    const failures = new Set();
    if (elapsedSeconds < seconds) failures.add('short interval');
    let previous, maxGapSeconds = 0, minBufferSeconds = Infinity, maxDropped = 0;
    let unchangedSince = first.time, longestHold = null;
    for (const current of samples) {
        if (current.viewport !== first.viewport) failures.add('viewport changed');
        if (current.codec !== first.codec) failures.add('codec changed');
        if (!current.codec.includes(' / ')) failures.add('missing audio track');
        if (current.color !== first.color) failures.add('color changed');
        if (previous) {
            const gap = current.time - previous.time;
            maxGapSeconds = Math.max(maxGapSeconds, gap);
            if (gap <= 0) failures.add('clock reset');
            if (gap > 5.5) failures.add('observation gap');
            if (current.lost < previous.lost || current.frames < previous.frames) failures.add('counter reset');
            if (current.frames === previous.frames) {
                failures.add('stalled counter');
                const observedSeconds = current.time - unchangedSince;
                if (!longestHold || observedSeconds > longestHold.observedSeconds)
                    longestHold = {frames: current.frames, observedSeconds};
            } else {
                unchangedSince = current.time;
            }
        }
        if (current.lost !== 0) failures.add('dropped frames');
        if (current.buffered === 0) failures.add('buffer empty');
        maxDropped = Math.max(maxDropped, current.lost);
        minBufferSeconds = Math.min(minBufferSeconds, current.buffered);
        previous = current;
    }

    // One clock for the entire trace. Include departures in the middle even
    // when the frame count catches up before the last observation.
    const [fit] = [60, 60000 / 1001].map(cadence => {
        let min = 0, max = 0;
        for (const point of samples) {
            const offset = (point.frames - first.frames) / cadence - (point.time - first.time);
            min = Math.min(min, offset);
            max = Math.max(max, offset);
        }
        return {cadence, driftSeconds: max - min};
    }).sort((a, b) => a.driftSeconds - b.driftSeconds);
    if (fit.driftSeconds > 2.5) failures.add('clock drift');
    if (last.frames - first.frames < Math.floor(seconds * 60000 / 1001)) failures.add('short frame count');
    return {samples: samples.length, elapsedSeconds, initialFrames: first.frames,
        viewport: first.viewport, codec: first.codec, color: first.color,
        totalFrames: last.frames, maxDropped, minBufferSeconds, maxGapSeconds, longestHold,
        ...fit, failures: [...failures]};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    const args = process.argv.slice(2);
    const live = args[0] === '--live';
    if (live) args.shift();
    assert.equal(args.length, 2, 'Expected [--live] PANEL_LOG and SECONDS');
    const [file, seconds] = args;
    const stat = statSync(file);
    assert.ok(stat.isFile() && stat.size <= 8 * 1024 * 1024, 'invalid log file');
    const result = screenStats(readFileSync(file, 'utf8'), Number(seconds), {live});
    console.log(JSON.stringify(result));
    if (result.failures.length) process.exitCode = 1;
}
