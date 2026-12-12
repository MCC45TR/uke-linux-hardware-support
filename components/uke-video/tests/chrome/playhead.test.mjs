// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import {playhead} from './playhead.mjs';

function logs({modify = () => {}, duration = 64, offset = 0, period = 4} = {}) {
    const panel = [], positions = [];
    for (let i = 0; i <= duration; i += period) {
        const p = {clock: 200 + i, positionClock: 200 + i, frames: 4 + 60 * i,
            lost: 0, at: offset + i, start: offset + Math.max(0, i - 16), end: offset + i + 8,
            state: i ? 8 : 4, haveBuffer: true, havePanel: true};
        modify(p, i);
        const stats = p.havePanel ? [
            '1280x720*2.50 / ' + p.lost + ' dropped of ' + p.frames,
            '3840x2160@60 / 3840x2160@60',
            'vp09.00.51.08.01.01.01.01.00 (315) / opus (251)',
            'bt709 / bt709', '41500 Kbps', '0 KB', '8.00 s'
        ] : ['0.00 s'];
        panel.push(p.clock.toFixed(2) + ' ' + JSON.stringify(stats));
        const data = [' s:' + p.state, ' t:' + p.at.toFixed(2)];
        if (p.haveBuffer) data.push(' b:' + p.start.toFixed(3) + '-' + p.end.toFixed(3));
        positions.push(p.positionClock.toFixed(2) + ' ' + JSON.stringify(data));
    }
    return [panel.join('\n') + '\n', positions.join('\n') + '\n'];
}

test('both clocks must span the requested 2.5 hours', () => {
    const result = playhead(...logs({duration: 9000}), 9000);
    assert.deepEqual(result.failures, []);
    assert.equal(result.videoSeconds, 9000);
    assert.equal(result.panel.totalFrames, 540004);
    assert.equal(result.longestHold, null);
});

test('accept a nonzero live time with a moving seekable range', () => {
    const result = playhead(...logs({offset: 46780.1}), 60, {live: true});
    assert.deepEqual(result.failures, []);
    assert.equal(result.minRemainingSeconds, 8);
});

test('report a held near-end position even after the panel resets', () => {
    const run = logs({duration: 72, modify(p, t) {
        if (t >= 60) Object.assign(p, {at: 59.93, end: 60.001, frames: 3601, state: 9});
        if (t === 72) Object.assign(p, {at: 0, state: 80, haveBuffer: false, havePanel: false});
    }});
    const result = playhead(...run, 60);
    assert.ok(result.failures.includes('invalid frame panel'));
    assert.ok(result.failures.includes('playhead reset'));
    assert.ok(result.failures.includes('stalled playhead'));
    assert.ok(result.failures.includes('missing buffered position'));
    assert.deepEqual(result.longestHold, {at: 59.93, observedSeconds: 8,
        firstEnd: 60.001, lastEnd: 60.001, state: 9});
    assert.equal(result.minRemainingSeconds, 0.071);
    assert.equal(result.panel, null);
});

test('distinguish a stationary player with growing buffer from a fixed end', () => {
    const result = playhead(...logs({modify(p, t) {
        if (t > 48) p.at = 48;
    }}), 60);
    assert.ok(result.failures.includes('stalled playhead'));
    assert.equal(result.longestHold.firstEnd, 56);
    assert.equal(result.longestHold.lastEnd, 72);
    assert.ok(result.failures.includes('short playhead interval'));
});

for (const [name, change, failure] of [
    ['startup drop', (p) => { p.lost = 1; }, 'dropped frames'],
    ['one sample hold', (p) => { p.at -= 4; }, 'stalled playhead'],
    ['resume after a seek', (p) => { p.at -= 8; }, 'playhead reset'],
    ['lost time with catch-up', (p) => { p.at -= 3; }, 'playhead drift'],
    ['wrong player state', (p) => { p.state = 9; }, 'unexpected player state'],
    ['absent range', (p) => { p.haveBuffer = false; }, 'missing buffered position'],
    ['before the range', (p) => { p.start = 21; }, 'missing buffered position'],
    ['end reached', (p) => { p.end = p.at; }, 'missing buffered position'],
    ['stalled counter', (p) => { p.frames -= 240; }, 'stalled counter']
]) {
    test('reject ' + name, () => {
        const run = logs({modify(p, t) { if (t === 20) change(p); }});
        assert.ok(playhead(...run, 60).failures.includes(failure));
    });
}

test('reject a final clock that only covers 59.93 seconds', () => {
    const run = logs({duration: 60, modify(p, t) { if (t === 60) p.at = 59.93; }});
    assert.ok(playhead(...run, 60).failures.includes('short playhead interval'));
});

test('reject observations from different clocks or of unequal length', () => {
    const [frames, pos] = logs();
    assert.throws(() => playhead(frames, pos.replace('204.00 ', '204.01 '), 60));
    assert.throws(() => playhead(frames, pos.slice(pos.indexOf('\n') + 1), 60));
    assert.throws(() => playhead(frames, pos.replace('204.00 ', '200.00 '), 60));
});

test('malformed rows and extraneous content never enter a report', () => {
    for (const replace of ['[" t:0.00"]', '[" s:4"," t:0.00"," b:9.000-8.000"]',
        '[" s:4"," t:0.00"," b:0.000-8.000","private"]', '"private"', 'private', '[]']) {
        const [frames, pos] = logs();
        assert.throws(() => playhead(frames, pos.replace(/\[.*\]/, replace), 60),
            err => !err.message.includes('private'));
    }
});

test('retain losses from valid rows even if the counter later disappears', () => {
    const result = playhead(...logs({modify(p, t) {
        p.lost = t > 12 ? 7 : 1;
        if (t === 64) p.havePanel = false;
    }}), 60);
    assert.equal(result.panel, null);
    assert.ok(result.failures.includes('invalid frame panel'));
    assert.ok(result.failures.includes('dropped frames'));
    assert.deepEqual(result.partial, {validRows: 16, maxDropped: 7, lastFrames: 3604});
});

test('a single handoff must preserve both playback clocks', () => {
    const [panel, positions] = logs();
    const split = panel.split('\n').map((line, i) =>
        i < 8 ? line.replace('1280x720*2.50', '3840x2160') : line).join('\n');
    const options = {handoff: {begin: 230, end: 231}};
    assert.deepEqual(playhead(split, positions, 60, options).failures, []);
    const frozen = positions.replace('t:32.00', 't:28.00');
    assert.ok(playhead(split, frozen, 60, options).failures.includes('stalled playhead'));
    assert.ok(playhead(split, positions, 60).failures.includes('viewport changed'));
});

test('a live position reset produces no duration estimate', () => {
    const run = logs({offset: 46780.1, modify(p, t) {
        if (t === 64) Object.assign(p, {state: 80, haveBuffer: false, at: 0});
    }});
    const result = playhead(...run, 60, {live: true});
    assert.ok(result.failures.includes('playhead reset'));
    assert.equal(result.videoSeconds, null);
    assert.equal(result.driftSeconds, null);
});
