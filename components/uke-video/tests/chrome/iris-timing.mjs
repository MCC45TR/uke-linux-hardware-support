// SPDX-License-Identifier: MIT
// Host-only. One Iris direct VP9 stream and a bounded, filtered trace.
import assert from 'node:assert/strict';
import {readFileSync} from 'node:fs';
import {pathToFileURL} from 'node:url';

function classify(log, profile, frameBytes) {
    const roles = new Map();
    let frame, pending;
    for (const line of log.split('\n')) {
        const msg = line.split('iris-vaapi: ')[1];
        if (!msg) continue;
        let m;
        if ((m = msg.match(/^VP9 frame profile=([0-9]+) show=([01]) key=[01] bytes=(\d+)$/))) {
            assert.equal(m[1], profile, 'Unexpected VP9 profile');
            frame = {visible: m[2] === '1', bytes: Number(m[3])};
            pending = undefined;
        } else if (frame && (m = msg.match(/^VP9 invisible reference slot=[0-7] superframe bytes=(\d+)$/))) {
            assert(!frame.visible && !frame.wrapped, 'Unexpected reference suffix');
            const width = Math.max(1, Math.ceil(Math.log2(frame.bytes + 1) / 8));
            assert.equal(Number(m[1]), frame.bytes + 3 + 2 * width, 'Wrong superframe size');
            frame.wrapped = Number(m[1]);
        } else if ((m = msg.match(/^submit token=(\d+) bytes=(\d+)$/))) {
            pending = undefined;
            if (frame) {
                assert.equal(Number(m[2]), frame.visible ? frame.bytes : frame.wrapped, 'Wrong submit size');
                pending = {token: Number(m[1]), visible: frame.visible};
                frame = undefined;
            }
        } else if ((m = msg.match(/^direct VP9 token=(\d+) slot=(\d+) used=(\d+)$/))) {
            const token = Number(m[1]);
            assert.equal(pending?.token, token, 'Missing or reordered VP9 submission');
            assert.equal(Number(m[3]), frameBytes);
            assert(!roles.has(token), 'Ambiguous direct decoder sessions');
            roles.set(token, {visible: pending.visible, slot: Number(m[2])});
            pending = undefined;
        }
    }
    return roles;
}

function summary(values) {
    if (!values.length) return {count: 0};
    const sorted = values.toSorted((a, b) => a - b);
    const quantile = p => Number(sorted[Math.ceil(p * sorted.length) - 1].toFixed(3));
    return {count: values.length, over60fpsBudget: values.filter(t => t > 1000 / 60).length,
        medianMs: Number(((sorted[Math.floor((sorted.length - 1) / 2)] + sorted[Math.floor(sorted.length / 2)]) / 2).toFixed(3)), p95Ms: quantile(0.95)};
}

function traceCpu(line) {
    return line.match(/\[(\d+)\]\s+\S+\s+\d+\.\d+:/)?.[1];
}

export function timing(trace, log, range = 'hdr') {
    assert(range === 'hdr' || range === 'sdr', 'Expected hdr or sdr');
    const frameBytes = (range === 'sdr' ? 3840 : 7680) * 2176 * 3 / 2;
    const minor = trace.match(/^Iris_minor (\d+)$/m)?.[1];
    const loss = [...trace.matchAll(/^TRACE_LOSS (.*)$/gm)];
    assert(minor && /^TRACE_READY$/m.test(trace) && /^TRACE_DONE$/m.test(trace) &&
        loss.length && loss.every(m => m[1] === '0'), 'Incomplete trace or lost events');
    const roles = classify(log, range === 'sdr' ? '0' : '2', frameBytes);
    const visible = [], hidden = [], delivery = [];
    const total = [], reversed = [];
    let owner, current, previous, last = 0;
    for (const line of trace.split('\n')) {
        const match = line.match(/(\d+\.\d+): (v4l2_qbuf|vb2_buf_done|v4l2_dqbuf): (.*)/);
        if (!match) continue;
        const [, stamp, name, fields] = match;
        const time = Number(stamp);
        assert(Number.isFinite(time) && time >= last, 'Non-monotonic event time');
        last = time;
        const token = Number(fields.match(/timestamp = (\d+)/)?.[1]) / 1000;
        const slot = Number(fields.match(/index = (\d+)/)?.[1]);
        assert(Number.isSafeInteger(token) && token > 0 && Number.isInteger(slot), 'Bad event identity');
        if (name !== 'vb2_buf_done')
            assert.equal(fields.match(/minor = (\d+)/)?.[1], minor, 'Unexpected device');
        if (name === 'v4l2_qbuf') {
            assert(!current && (previous === undefined || token === previous + 1), 'Gap or overlap');
            assert(fields.includes('type = VIDEO_OUTPUT_MPLANE') && roles.has(token), 'Unknown input');
            current = {token, time, ...roles.get(token)};
        } else if (name === 'vb2_buf_done') {
            const id = fields.match(/owner = (\w+)/)?.[1];
            assert(id && (!owner || id === owner), 'Multiple queues');
            owner = id;
            assert.equal(current?.token, token, 'Unmatched completion');
            assert(fields.includes('type = 9,') && Number(fields.match(/bytesused = (\d+)/)?.[1]) === frameBytes);
            assert(current.slot === slot && current.done === undefined && time >= current.time);
            current.done = time;
            if (current.dequeue !== undefined) {
                // vb2_buffer_done() unlocks the done list before tracing it. A
                // second CPU can dequeue the buffer in that interval. Keep the
                // end-to-end time and report the skew outside service metrics.
                const cpu = traceCpu(line);
                assert(cpu && current.cpu && cpu !== current.cpu, 'Unverified tracepoint race');
                reversed.push((time - current.dequeue) * 1000);
            }
        } else {
            assert.equal(current?.token, token, 'Unmatched dequeue');
            assert(fields.includes('type = VIDEO_CAPTURE_MPLANE') && !/ERROR|LAST/.test(fields));
            assert(current.slot === slot && current.dequeue === undefined, 'Wrong slot or duplicate dequeue');
            current.dequeue = time;
            total.push((time - current.time) * 1000);
            if (current.done === undefined) {
                current.cpu = traceCpu(line);
            } else {
                (current.visible ? visible : hidden).push((current.done - current.time) * 1000);
                delivery.push((time - current.done) * 1000);
            }
        }
        if (current.done !== undefined && current.dequeue !== undefined) {
            previous = token;
            current = undefined;
        }
    }
    assert(!current && total.length && total.length === delivery.length + reversed.length, 'No complete interval');
    return {visible: summary(visible), hidden: summary(hidden), completionToDequeue: summary(delivery),
        queueToDequeue: summary(total), dequeueBeforeDone: summary(reversed)};
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    const args = process.argv.slice(2);
    const sdr = args[0] === '--sdr';
    if (sdr) args.shift();
    assert.equal(args.length, 2, 'Expected [--sdr] TRACE and chronological JOURNAL paths');
    console.log(JSON.stringify(timing(readFileSync(args[0], 'utf8'), readFileSync(args[1], 'utf8'),
        sdr ? 'sdr' : 'hdr')));
}
