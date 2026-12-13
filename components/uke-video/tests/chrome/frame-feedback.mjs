// SPDX-License-Identifier: MIT
// PC only. Summarize presentation feedback from one isolated UHD video trace.
import {readFileSync, statSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
import {gunzipSync} from 'node:zlib';

const submit = 'VideoFrameSubmitter::SubmitFrame';
const stream = 'VideoFrameSubmitter';
const pre = 'Pre-submit buffering';
const quad = 'VideoFrameResourceProvider::AppendQuads';
const dropped = 'VideoFramesDropped';
const names = new Set([submit, stream, pre, quad, dropped]);
const frame = /^format:PIXEL_FORMAT_(NV12|P010LE) storage_type:OPAQUE coded_size:3840x2160 visible_rect:0,0 3840x2160 natural_size:3840x2160 timestamp:(\d+)(?: |$)/;
const integer = x => Number.isSafeInteger(x) && x >= 0;

function check(ok, message) {
    if (!ok) throw Error(message);
}

function distribution(values) {
    values.sort((a, b) => a - b);
    const quantile = p => values[Math.floor(p * (values.length - 1))] ?? null;
    return {
        count: values.length, minUs: quantile(0), medianUs: quantile(.5),
        p95Us: quantile(.95), p99Us: quantile(.99), maxUs: quantile(1),
        atLeast25ms: values.filter(x => x >= 25000).length,
        nonIncreasing: values.filter(x => x <= 0).length,
    };
}

function intervals(pairs) {
    let mediaHoles = 0;
    const adjacent = [];
    for (let i = 1; i < pairs.length; i++) {
        const prev = pairs[i - 1], now = pairs[i];
        const diff = now.pts - prev.pts;
        const ticks = Math.round(diff * 60 / 1e6);
        check(ticks >= 1 && Math.abs(diff - ticks * 1e6 / 60) <= 1100, 'Unexpected video interval');
        mediaHoles += ticks - 1;
        if (ticks === 1 && integer(prev.feedback) && integer(now.feedback)) {
            adjacent.push(now.feedback - prev.feedback);
        }
    }
    return {mediaHoles, adjacent: distribution(adjacent)};
}

// A track begins at decode end, even if the trace event was emitted later.
// Track IDs are exact strings and can be reused after the matching feedback.
function linkTracks(events, submissions) {
    const pending = new Map();
    let index = 0;
    const inside = t => {
        while (index < submissions.length && submissions[index].until <= t) index++;
        const s = submissions[index];
        check(s && s.start <= t, 'Event outside submission');
        return s;
    };
    for (const e of events) {
        if (e.name === quad) {
            const s = inside(e.ts);
            check(e.ph === 'X' && integer(e.dur) && e.ts + e.dur <= s.until && !s.quad,
                'Invalid or ambiguous video quad');
            s.quad = true;
            continue;
        }
        if (e.name !== pre && e.name !== stream) continue;
        const id = e.id2?.local;
        check(typeof id === 'string' && /^0x[a-f0-9]{1,16}$/i.test(id), 'Invalid local track ID');
        if (e.ph === 'b') {
            const slot = pending.get(id) ?? {decoded: e.ts};
            check(slot.decoded === e.ts && !slot[e.name], 'Overlapping or mismatched track starts');
            slot[e.name] = true;
            pending.set(id, slot);
        } else {
            const slot = pending.get(id);
            check(e.ph === 'e' && slot?.[pre] && slot[stream], 'Missing track start');
            if (e.name === pre) {
                const s = inside(e.ts);
                check(!slot.sub && !s.started && slot.decoded <= s.start, 'Inconsistent submission');
                slot.sub = s;
                s.started = true;
            } else {
                check(slot.sub && e.ts >= slot.sub.start, 'Unpaired feedback');
                slot.sub.feedback = e.ts;
                pending.delete(id);
            }
        }
    }
    for (const slot of pending.values()) check(slot.sub, 'Truncated submission');
    return pending.size;
}

// Chrome reports both the sample time and the estimated time still queued.
// Compare successive sums with the observed median callback period. This
// measures timing changes without assuming a particular sample rate or sink.
function playbackClock(trace, owner, video, events) {
    const sound = 'AudioRendererImpl::Render';
    const picture = 'VideoRendererImpl::Render';
    const callbacks = trace.traceEvents.filter(e => e.name === sound).sort((a,b) => a.ts - b.ts);
    const renderer = trace.traceEvents.filter(e => e.name === picture);
    const losses = events.filter(e => e.name === dropped);
    check(callbacks.length >= 5 && renderer.length, 'Insufficient audio or video callbacks');
    const first = callbacks[0], last = callbacks.at(-1), player = first.args?.id;
    check(integer(player) && integer(first.tid), 'Missing audio player or thread');
    for (const e of [...callbacks, ...renderer, ...losses]) {
        check(e.pid === owner.pid && e.args?.id === player && integer(e.ts) &&
            (e.name === dropped || e.ph === 'X'), 'Expected one audio and video player');
    }
    check(renderer.some(e => first.ts <= e.ts && e.ts <= last.ts) &&
        first.ts <= video.at(-1).start && last.ts >= video[0].start, 'Disjoint media timelines');

    function micros(value) {
        const us = Math.round(value * 1000);
        check(Number.isFinite(value) && value >= 0 && integer(us), 'Invalid audio timing');
        return us;
    }
    function range(values) {
        const sorted = values.toSorted((a,b) => a - b);
        return {min:sorted[0], median:sorted[Math.floor((sorted.length - 1)/2)], max:sorted.at(-1)};
    }

    const delays = [], periods = [], steps = [];
    let previous;
    for (const e of callbacks) {
        const time = micros(e.args['delay_timestamp (ms)']);
        const delay = micros(e.args['playout_delay (ms)']);
        check(e.tid === first.tid && integer(time + delay), 'Inconsistent audio clock');
        if (previous) {
            check(time > previous.time && e.ts > previous.ts, 'Non-increasing audio time');
            periods.push(time - previous.time);
            steps.push(time + delay - previous.playout);
        }
        delays.push(delay);
        previous = {time, ts:e.ts, playout:time + delay};
    }
    const medianPeriodUs = range(periods).median;
    const errors = steps.map(step => step - medianPeriodUs);
    check(errors.every(Number.isSafeInteger), 'Audio step overflow');
    const changes = [];
    for (const [i,error] of errors.entries()) {
        if (Math.abs(error) >= 1e6/120) changes.push(callbacks[i + 1].ts);
    }
    let next = 0, dropsWithinOneFrame = 0, dropsOutsideAudio = 0;
    for (const e of losses) {
        if (e.ts < first.ts || e.ts > last.ts) {
            dropsOutsideAudio += e.args.count;
            continue;
        }
        while (next < changes.length && changes[next] <= e.ts) next++;
        if (next && e.ts - changes[next - 1] <= 1e6/60) dropsWithinOneFrame += e.args.count;
    }
    return {
        callbacks:callbacks.length, medianPeriodUs, delayUs:range(delays), stepErrorUs:range(errors),
        largeSteps:changes.length, dropsWithinOneFrame, dropsOutsideAudio,
    };
}

// The width requested by the renderer can differ from the observed
// cadence even when the compositor advances regularly. Keep both clocks.
function deadlineTiming(trace, owner, video) {
    const updates = trace.traceEvents.filter(e => e.name === 'VideoFrameCompositor::UpdateCurrentFrame')
        .sort((a,b) => a.ts - b.ts);
    check(updates.length >= 3, 'Insufficient video deadline updates');
    const widths = [], steps = [];
    let previous, until = 0;
    for (const e of updates) {
        const lo = e.args?.deadline_min, hi = e.args?.deadline_max;
        check(e.pid === owner.pid && e.tid === owner.tid && e.ph === 'X' &&
            integer(e.ts) && integer(e.dur) && e.dur > 0 && integer(e.ts + e.dur) &&
            e.ts >= until, 'Ambiguous video deadline update');
        check(integer(lo) && integer(hi) && hi > lo, 'Invalid deadline window');
        if (previous !== undefined) {
            check(lo > previous, 'Video deadline clock reset');
            steps.push(lo - previous);
        }
        widths.push(hi - lo);
        previous = lo;
        until = e.ts + e.dur;
    }
    check(updates[0].ts <= video.at(-1).start && until >= video[0].start,
        'Disjoint video deadline clock');
    const width = distribution(widths), step = distribution(steps);
    return {
        width, step, medianDifferenceUs: width.medianUs - step.medianUs,
        outsideRounding: widths.filter(w => Math.abs(w - step.medianUs) > 1).length,
    };
}

export function frameFeedback(trace, {audioClock = false, deadlines = false} = {}) {
    const stats = trace?.metadata?.trace_processor_stats;
    check(stats && Object.hasOwn(stats, 'traced_chunks_discarded') &&
        Object.entries(stats).every(([k,v]) => !/lost|overwr|drop|discard|evict|loss/i.test(k) || v === 0),
        'Missing or lossy trace statistics');
    check(Array.isArray(trace.traceEvents), 'Missing trace events');
    const events = trace.traceEvents.filter(e => names.has(e.name)).sort((a,b) => a.ts - b.ts);
    const owner = events.find(e => e.name === submit);
    check(owner && integer(owner.pid) && integer(owner.tid), 'Missing video submitter');
    const submissions = [];
    let drops = 0, format;
    for (const e of events) {
        check(e.pid === owner.pid && integer(e.ts) && (e.name === dropped || e.tid === owner.tid),
            'Ambiguous process, thread or time');
        if (e.name === dropped) {
            check(e.ph === 'I' && integer(e.args?.count), 'Invalid drop counter');
            drops += e.args.count;
            check(integer(drops), 'Drop counter overflow');
        }
        if (e.name !== submit) continue;
        const match = frame.exec(e.args?.frame);
        check(match && (!format || format === match[1]), 'Expected a single 3840x2160 video format');
        format = match[1];
        const pts = Number(match[2]);
        check(integer(pts) && e.ph === 'X' && integer(e.dur) && e.dur > 0 &&
            integer(e.ts + e.dur), 'Invalid submission timing');
        const last = submissions.at(-1);
        check(!last || (pts >= last.pts && e.ts >= last.until), 'Overlapping submissions or media clock reset');
        submissions.push({start:e.ts, until:e.ts + e.dur, pts});
    }
    const inFlight = linkTracks(events, submissions);
    const accepted = [], seen = new Set();
    let repeatedWithoutQuad = 0, noQuad = 0;
    for (const s of submissions) {
        check(Boolean(s.quad) === Boolean(s.started), 'Missing quad or submit trace');
        if (!s.quad) {
            noQuad++;
            if (seen.has(s.pts)) repeatedWithoutQuad++;
            continue;
        }
        seen.add(s.pts);
        accepted.push(s);
    }
    const paired = accepted.filter(s => s.feedback !== undefined);
    check(paired.length + inFlight === accepted.length && paired.every((s,i) => s === accepted[i]),
        'Missing intermediate feedback');
    const submittedMediaHoles = intervals(accepted).mediaHoles;
    const all = intervals(paired);
    check(all.adjacent.count >= 2, 'Insufficient adjacent 60 fps pictures');
    return {
        ...(deadlines ? {deadlines:deadlineTiming(trace, owner, submissions)} : {}),
        ...(audioClock ? {audioClock:playbackClock(trace, owner, submissions, events)} : {}),
        format, drops, submissions: submissions.length, noQuad, repeatedWithoutQuad, submittedMediaHoles,
        paired: paired.length, inFlight, ...all, afterFirst: intervals(paired.slice(1)),
    };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
    try {
        const args = process.argv.slice(2);
        const path = args.pop(), options = new Set(args);
        check(path && !path.startsWith('--') && options.size === args.length &&
            args.every(a => a === '--audio-clock' || a === '--deadlines'), 'Expected one trace');
        const stat = statSync(path);
        const limit = 96 * 1024 * 1024;
        check(stat.isFile() && stat.size > 0 && stat.size <= limit, 'Invalid trace file');
        const data = readFileSync(path);
        const raw = data[0] === 0x1f && data[1] === 0x8b ?
            gunzipSync(data, {maxOutputLength: limit}) : data;
        console.log(JSON.stringify(frameFeedback(JSON.parse(raw.toString('utf8')), {
            audioClock: options.has('--audio-clock'), deadlines: options.has('--deadlines'),
        })));
    } catch {
        // Keep arguments, private page metadata and JSON parse context out of logs.
        console.error('Cannot verify the single-stream 4K60 presentation trace.');
        process.exitCode = 2;
    }
}
