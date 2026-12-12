// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import {screenStats} from './screen-stats.mjs';

function observation(seconds = 60, rate = 60, mutate = () => {}) {
    const lines = [];
    for (let t = 0; t <= seconds; t += 2) {
        const sample = {
            at: 3000 + t, frames: 5 + Math.round(t * rate), lost: 0, buffered: 8,
            quality: '3840x2160@60 / 3840x2160@60', codec: 'vp09.00.51.08.01.01.01.01.00 (315) / opus (251)',
            color: 'bt709 / bt709'
        };
        mutate(sample, t);
        const fields = [' 1280x720*2.50 / ' + sample.lost + ' dropped of ' + sample.frames,
            ' ' + sample.quality, ' ' + sample.codec, ' ' + sample.color, ' 50000 Kbps',
            ' 0 KB', ' ' + sample.buffered.toFixed(2) + ' s'];
        lines.push(sample.at.toFixed(2) + ' ' + JSON.stringify(fields));
    }
    return lines.join('\n') + '\n';
}

for (const rate of [60, 60000 / 1001]) {
    test('single 2.5 hour counter at ' + rate, () => {
        const result = screenStats(observation(9000, rate), 9000);
        assert.deepEqual(result.failures, []);
        assert.equal(result.totalFrames, 5 + Math.round(9000 * rate));
        assert.equal(result.elapsedSeconds, 9000);
        assert.equal(result.cadence, rate);
    });
}

test('a second time field never replaces buffer health', () => {
    const log = observation().replace('8.00 s"]', '0.00 s"," 14.00 s"]');
    assert.ok(screenStats(log, 60).failures.includes('buffer empty'));
});

test('an ordinary live AAC track is accepted with the same VP9 video', () => {
    const log = observation().replaceAll('opus (251)', 'mp4a.40.2 (140)');
    assert.deepEqual(screenStats(log, 60).failures, []);
});

for (const [name, mutate, fault] of [
    ['initial loss', s => { s.lost = 1; }, 'dropped frames'],
    ['last sample loss', (s, t) => { if (t === 60) s.lost = 1; }, 'dropped frames'],
    ['counter reset', (s, t) => { if (t === 30) s.frames = 3; }, 'counter reset'],
    ['freeze and recovery', (s, t) => { if (t === 60) s.frames -= 120; }, 'stalled counter'],
    ['persistent slow playback', (s, t) => { s.frames -= t * 4; }, 'clock drift'],
    ['sampling gap', (s, t) => { if (t >= 12) s.at += 5; }, 'observation gap'],
    ['reversed time', (s, t) => { if (t === 22) s.at -= 3; }, 'clock reset'],
    ['premature end', (s, t) => { if (t === 60) s.at -= 0.5; }, 'short interval']
]) {
    test(name, () => {
        const report = screenStats(observation(60, 60, mutate), 60);
        assert.ok(report.failures.includes(fault), JSON.stringify(report));
    });
}

test('reject a loss even if the counter clears after it', () => {
    const log = observation(60, 60, (s, t) => { if (t === 12) s.lost = 1; });
    const report = screenStats(log, 60);
    assert.ok(report.failures.includes('counter reset'));
    assert.ok(report.failures.includes('dropped frames'));
});

for (const [name, before, after] of [
    ['downgraded pixels', '3840x2160@60', '1920x1080@60'],
    ['downgraded frame rate', '3840x2160@60', '3840x2160@30'],
    ['wrong codec', 'vp09.00', 'av01.00'],
    ['wrong profile', 'vp09.00', 'vp09.02'],
    ['wrong format', '(315)', '(313)'],
    ['inconsistent transfer', 'bt709 / bt709', 'bt2020 / bt709'],
    ['impossible counters', '0 dropped of 5', '9 dropped of 5'],
    ['invalid time', '3000.00', 'NaN'],
    ['missing buffer', '8.00 s', 'none'],
    ['wrong track count', '8.00 s"]', '8.00 s"," 0 dropped of 8"]']
]) {
    test(name, () => assert.throws(() => screenStats(observation().replace(before, after), 60)));
}

test('do not splice an empty row, ad or hidden panel into an interval', () => {
    assert.throws(() => screenStats(observation() + '3060.50 []\n', 60));
    assert.throws(() => screenStats(observation().replace('\n', '\n\n'), 60));
});

test('reject unsupported sample bounds', () => {
    for (const duration of [0, 59, 60.5, 10801, Infinity, NaN])
        assert.throws(() => screenStats(observation(), duration));
});

test('report the lower bound of a repeated counter around one minute', () => {
    const data = observation(90, 60, (s, t) => {
        if (t >= 60 && t < 70) {
            s.frames = 3605;
            s.buffered = 0;
        }
    });
    const result = screenStats(data, 60);
    assert.deepEqual(result.longestHold, {frames: 3605, observedSeconds: 8});
    assert.ok(result.failures.includes('buffer empty'));
    assert.ok(result.failures.includes('clock drift'));
});

test('sparse readings after a freeze cannot establish a clean interval', () => {
    const result = screenStats(observation(90, 60, (s, t) => {
        if (t > 30 && t < 50) s.frames -= (t - 30) * 11;
    }), 60);
    assert.ok(result.failures.includes('clock drift'));
    assert.equal(result.longestHold, null);
});

test('live panel without a color row reports color as unavailable', () => {
    const log = observation().replaceAll('opus (251)', 'mp4a.40.2 (140)').replaceAll('" bt709 / bt709",', '');
    assert.throws(() => screenStats(log, 60));
    const result = screenStats(log, 60, {live: true});
    assert.deepEqual(result.failures, []);
    assert.equal(result.color, null);
    assert.equal(screenStats(observation(), 60).color, 'bt709 / bt709');
});

test('live mode still rejects an invalid transfer and a different video profile', () => {
    for (const log of [observation().replace('bt709 / bt709', 'bt2020 / bt709'),
        observation().replace('vp09.00', 'vp09.02')]) {
        assert.throws(() => screenStats(log, 60, {live: true}));
    }
});

for (const [what, after] of [
    ['player size', '735x413*2.50'],
    ['display scale', '1280x720*1.75']
]) {
    test('reject a temporary change of ' + what + ' even when the stream remains 4K60', () => {
        const log = observation().replace('1280x720*2.50 / 0 dropped of 125', after + ' / 0 dropped of 125');
        assert.ok(screenStats(log, 60).failures.includes('viewport changed'));
    });
}

test('report the viewport for both scaled and unscaled displays', () => {
    for (const viewport of ['1280x720*2.50', '3840x2160']) {
        const log = observation().replaceAll('1280x720*2.50', viewport);
        const result = screenStats(log, 60);
        assert.deepEqual(result.failures, []);
        assert.equal(result.viewport, viewport);
    }
});

test('reject a missing audio track even while the video counters advance', () => {
    const log = observation().replaceAll(' / opus (251)', '');
    assert.ok(screenStats(log, 60).failures.includes('missing audio track'));
});

test('detect an audio rendition switch inside a single measurement', () => {
    const log = observation().replace('opus (251)', 'mp4a.40.2 (140)');
    assert.ok(screenStats(log, 60).failures.includes('codec changed'));
});

function switchPanel(changeAt = 30, mutate) {
    return observation(60, 60, mutate).trimEnd().split('\n').map((line, i) =>
        2 * i < changeAt ? line.replace('1280x720*2.50', '3840x2160') : line
    ).join('\n') + '\n';
}

const handoff = {begin: 3029.02, end: 3029.35};

test('only a measured DP to panel transition may change the viewport', () => {
    const log = switchPanel();
    assert.ok(screenStats(log, 60).failures.includes('viewport changed'));
    const result = screenStats(log, 60, {handoff});
    assert.deepEqual(result.failures, []);
    assert.deepEqual(result.handoff, {before: 3028, after: 3030, target: '1280x720*2.50'});
    assert.equal(result.totalFrames, 3605);
    assert.equal(result.samples, 31);
});

test('the switch may span a sample as modesetting runs', () => {
    const log = switchPanel().replaceAll('3840x2160 / 0 dropped', '3840x2160*1.00 / 0 dropped');
    const result = screenStats(log, 60, {handoff: {begin: 3027, end: 3030.5}});
    assert.deepEqual(result.failures, []);
});

for (const [name, log] of [
    ['no change', observation()],
    ['external only', switchPanel(61)],
    ['early change', switchPanel(28)],
    ['late change', switchPanel(32)],
    ['non-native initial window', switchPanel().replace('3840x2160 /', '1920x1080 /')],
    ['temporary window', switchPanel().replace('1280x720*2.50', '918x516*2.50')],
    ['return to external', switchPanel().replace('1280x720*2.50 / 0 dropped of 2885', '3840x2160 / 0 dropped of 2885')],
    ['same window at a different scale', switchPanel().replaceAll('1280x720*2.50', '1280x720*1.50')]
]) {
    test('handoff fails on ' + name, () => {
        assert.ok(screenStats(log, 60, {handoff}).failures.includes('invalid display handoff'));
    });
}

test('a single end sample cannot prove continuing playback after transfer', () => {
    assert.ok(screenStats(switchPanel(60), 60, {handoff: {begin: 3059, end: 3059.2}})
        .failures.includes('invalid display handoff'));
});

test('a switch never clears losses or hides a pause or a counter reset', () => {
    const log = switchPanel(30, (s, t) => {
        if (t < 30) s.lost = 1;
        if (t === 30) { s.frames = 0; s.buffered = 0; }
    });
    const result = screenStats(log, 60, {handoff});
    for (const fault of ['dropped frames', 'buffer empty', 'clock drift', 'counter reset'])
        assert.ok(result.failures.includes(fault));
});

test('live handoff accepts omitted color without dropping the codec check', () => {
    const log = switchPanel().replaceAll('" bt709 / bt709",', '');
    assert.deepEqual(screenStats(log, 60, {live: true, handoff}).failures, []);
    const changed = log.replace('opus (251)', 'mp4a.40.2 (140)');
    assert.ok(screenStats(changed, 60, {live: true, handoff}).failures.includes('codec changed'));
});

test('reject invalid modeset clock bounds', () => {
    for (const interval of [true, {}, {begin: 30, end: 29}, {begin: -1, end: 0},
        {begin: Infinity, end: Infinity}, {begin: '3029', end: 3030}]) {
        assert.throws(() => screenStats(switchPanel(), 60, {handoff: interval}));
    }
});
