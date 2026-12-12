// SPDX-License-Identifier: MIT
// PC only. Bind the YouTube media clock to the simultaneous frame observations.
import assert from 'node:assert/strict';
import {readFileSync, statSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {screenStats, panelSample} from './screen-stats.mjs';

const timestamp = /^(\d{1,10}(?:\.\d{1,3})?) /;
const ms = s => Math.round(Number(s) * 1000);

function readPosition(line, panelLine) {
    const prefix = line.match(timestamp);
    assert.ok(prefix && line.length <= 512 && prefix[1] === panelLine.match(timestamp)?.[1],
        'unpaired observation');
    let row;
    try { row = JSON.parse(line.slice(prefix[0].length)); } catch { throw Error('invalid position'); }
    assert.ok(Array.isArray(row) && (row.length === 2 || row.length === 3) &&
        row.every(x => typeof x === 'string'), 'invalid position fields');
    const [status, time, buffer] = row.map(x => x.trim());
    const s = status.match(/^s:(\d{1,4})$/);
    const t = time.match(/^t:(\d{1,10}\.\d{1,3})$/);
    assert.ok(s && t, 'invalid position fields');
    const b = buffer?.match(/^b:(\d{1,10}\.\d{1,3})-(\d{1,10}\.\d{1,3})$/);
    assert.ok(buffer === undefined || (b && ms(b[1]) <= ms(b[2])), 'invalid range');
    return {clock: ms(prefix[1]), state: Number(s[1]), at: ms(t[1]),
        start: b ? ms(b[1]) : null, end: b ? ms(b[2]) : null};
}

export function playhead(panelLog, positionsLog, seconds, options = {}) {
    assert.ok(Number.isInteger(seconds) && seconds >= 60 && seconds <= 10800, 'invalid duration');
    const lines = panelLog.replace(/\n$/, '').split('\n');
    const positions = positionsLog.replace(/\n$/, '').split('\n');
    assert.ok(lines.length >= 2 && lines.length <= 12000 && positions.length === lines.length,
        'unpaired observation count');
    const observations = positions.map((line, i) => readPosition(line, lines[i]));
    const failures = new Set();
    let panel = null;
    // The player may replace the final frame counters with an error. Preserve
    // evidence of the preceding hold without accepting a truncated frame log.
    let partial;
    try {
        panel = screenStats(panelLog, seconds, options);
    } catch {
        failures.add('invalid frame panel');
        partial = {validRows: 0, maxDropped: null, lastFrames: null};
        for (const line of lines) {
            let entry;
            try { entry = panelSample(line, options.live === true); } catch { continue; }
            partial.validRows++;
            partial.maxDropped = Math.max(partial.maxDropped ?? 0, entry.lost);
            partial.lastFrames = entry.frames;
        }
        if (partial.maxDropped > 0) failures.add('dropped frames');
    }
    for (const failure of panel?.failures ?? []) failures.add(failure);

    const first = observations[0];
    let heldSince = first, longestHold = null, minRemaining = Infinity;
    let low = 0, high = 0;
    for (const [i, current] of observations.entries()) {
        const {clock, at, start, end, state} = current;
        // Restrict acceptance to the observed initial and playing states.
        // Do not infer a reason for other state codes.
        if (state !== 8 && !(i === 0 && state === 4)) failures.add('unexpected player state');
        if (end === null || at < start || at >= end) failures.add('missing buffered position');
        else minRemaining = Math.min(minRemaining, end - at);
        const offset = (at - first.at) - (clock - first.clock);
        low = Math.min(low, offset);
        high = Math.max(high, offset);
        if (!i) continue;
        const previous = observations[i - 1];
        assert.ok(clock > previous.clock, 'invalid observation clock');
        if (clock - previous.clock > 5500) failures.add('observation gap');
        if (at < previous.at) failures.add('playhead reset');
        if (at !== previous.at) {
            heldSince = current;
            continue;
        }
        failures.add('stalled playhead');
        const observedSeconds = (clock - heldSince.clock) / 1000;
        if (!longestHold || longestHold.observedSeconds < observedSeconds) {
            longestHold = {at: at / 1000, observedSeconds,
                firstEnd: heldSince.end === null ? null : heldSince.end / 1000,
                lastEnd: end === null ? null : end / 1000, state};
        }
    }
    const reset = failures.has('playhead reset');
    const videoSeconds = reset ? null : (observations.at(-1).at - first.at) / 1000;
    if (!reset && videoSeconds < seconds) failures.add('short playhead interval');
    if (!reset && high - low > 2500) failures.add('playhead drift');
    return {videoSeconds, driftSeconds: reset ? null : (high - low) / 1000, longestHold,
        minRemainingSeconds: Number.isFinite(minRemaining) ? minRemaining / 1000 : null,
        panel, partial, failures: [...failures]};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    const args = process.argv.slice(2);
    const live = args[0] === '--live';
    if (live) args.shift();
    let handoff;
    if (args[0] === '--handoff') {
        args.shift();
        handoff = {begin: Number(args.shift()), end: Number(args.shift())};
    }
    assert.equal(args.length, 3, 'Expected [--live] [--handoff BEGIN END] PANEL POSITIONS SECONDS');
    function read(file) {
        const stat = statSync(file);
        assert.ok(stat.isFile() && stat.size <= 8 * 1024 * 1024, 'invalid log file');
        return readFileSync(file, 'utf8');
    }
    const result = playhead(read(args[0]), read(args[1]), Number(args[2]), {live, handoff});
    console.log(JSON.stringify(result));
    if (result.failures.length) process.exitCode = 1;
}
