// SPDX-License-Identifier: MIT
import assert from 'node:assert/strict';
import {test} from 'node:test';
import {timing} from './iris-timing.mjs';

const header = 'Iris_minor 42\nTRACE_READY\nTRACE_LOSS 0\n';
const frame = (stamp, token, slot, done) => [
    stamp + '.000: v4l2_qbuf: minor = 42, index = 0, type = VIDEO_OUTPUT_MPLANE',
    stamp + '.' + done + ': vb2_buf_done: owner = aa, index = ' + slot + ', type = 9, bytesused = 25067520',
    stamp + '.040: v4l2_dqbuf: minor = 42, index = ' + slot + ', type = VIDEO_CAPTURE_MPLANE',
].map(line => line + ', timestamp = ' + token * 1000 + '\n').join('');
const trace = header + frame(3, 2, 4, '012') + frame(4, 3, 5, '035') + 'TRACE_DONE\n';
const log = [
    'VP9 frame profile=2 show=1 key=1 bytes=22',
    'submit token=2 bytes=22',
    'direct VP9 token=2 slot=4 used=25067520',
    'VP9 frame profile=2 show=0 key=0 bytes=256',
    'VP9 invisible reference slot=1 superframe bytes=263',
    'submit token=3 bytes=263',
    'direct VP9 token=3 slot=5 used=25067520',
].map(msg => 'iris-vaapi: ' + msg).join('\n');

test('separates visible and reference service time from delivery', () => {
    const result = timing(trace, log);
    assert.deepEqual(result.visible, {count: 1, over60fpsBudget: 0, medianMs: 12, p95Ms: 12});
    assert.deepEqual(result.hidden, {count: 1, over60fpsBudget: 1, medianMs: 35, p95Ms: 35});
    assert.equal(result.completionToDequeue.medianMs, 16.5);
});

for (const [name, from, to] of [
    ['loss', 'TRACE_LOSS 0', 'TRACE_LOSS 1'],
    ['wrong queue', 'owner = aa, index = 5', 'owner = bb, index = 5'],
    ['other device', 'minor = 42', 'minor = 11'],
    ['overlap', '3.012: vb2_buf_done', '3.012: v4l2_qbuf'],
    ['bad size', '25067520', '12'],
    ['slot mismatch', 'index = 4', 'index = 3'],
    ['mismatched timestamp', 'timestamp = 2000', 'timestamp = 3000'],
    ['missing completion', '3.012: vb2_buf_done', 'unrelated'],
    ['early completion', '3.012:', '2.999:'],
    ['driver error', 'VIDEO_CAPTURE_MPLANE', 'VIDEO_CAPTURE_MPLANE, flags = ERROR'],
    ['partial output', 'TRACE_DONE', '']
]) test('rejects ' + name, () => assert.throws(() => timing(trace.replace(from, to), log)));

test('rejects incomplete, ambiguous and malformed picture records', () => {
    for (const bad of [log.split('\n').reverse().join('\n'), log + '\n' + log,
        log.replace('bytes=263', 'bytes=261'), log.replace('show=0', 'show=1'),
        log.replace('used=25067520', 'used=0'), log.replace('submit token=2', 'submit token=3')])
        assert.throws(() => timing(trace, bad));
});

const nv12Trace = trace.replaceAll('25067520', '12533760');
const nv12Log = log.replaceAll('25067520', '12533760').replaceAll('profile=2', 'profile=0');

test('matches 2160p NV12 only when Profile 0 is selected for the entire observation', () => {
    assert.deepEqual(timing(nv12Trace, nv12Log, 'sdr'), timing(trace, log));
    assert.throws(() => timing(nv12Trace, nv12Log));
    assert.throws(() => timing(trace, log, 'sdr'));
    assert.throws(() => timing(nv12Trace, nv12Log, 'auto'));
});

test('rejects mixed profiles, cross-format completions and stale NV12 surfaces', () => {
    assert.throws(() => timing(nv12Trace, nv12Log.replace('profile=0', 'profile=2'), 'sdr'));
    assert.throws(() => timing(nv12Trace.replace('12533760', '25067520'), nv12Log, 'sdr'));
    assert.throws(() => timing(nv12Trace, nv12Log.replace('12533760', '25067520'), 'sdr'));
    assert.throws(() => timing(nv12Trace, nv12Log.replace('slot=5', 'slot=4'), 'sdr'));
    assert.throws(() => timing(trace, log.replace('profile=2', 'profile=0')));
});

const raced = trace.replace(/(3\.012: vb2_buf_done:.*\n)(3\.040: v4l2_dqbuf:.*\n)/,
    (_, done, dq) => '[003] ..... ' + dq + '[000] ..... ' + done.replace('3.012:', '3.040029:'));

test('accounts for a cross-CPU dequeue between VB2 unlock and the done tracepoint', () => {
    const result = timing(raced, log);
    assert.deepEqual(result.visible, {count: 0});
    assert.equal(result.hidden.count, 1);
    assert.equal(result.queueToDequeue.count, 2);
    assert.equal(result.completionToDequeue.count, 1);
    assert.equal(result.completionToDequeue.medianMs, 5);
    assert.equal(result.dequeueBeforeDone.count, 1);
    assert.equal(result.dequeueBeforeDone.medianMs, 0.029);
});

test('requires both matching events, monotonic times and different CPUs for reversed probes', () => {
    for (const invalid of [
        raced.replace('[003]', '[000]'),
        raced.replace('[000]', ''),
        raced.replace('3.040029:', '3.039999:'),
        raced.replace('3.040:', '2.999:'),
        raced.replace('3.040029: vb2_buf_done', 'unrelated'),
        raced.replace('index = 4', 'index = 1'),
        raced.replace(/(3\.040: v4l2_dqbuf:.*\n)/, '$1[003] ..... $1')
    ]) assert.throws(() => timing(invalid, log));
});
