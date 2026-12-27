// SPDX-License-Identifier: MIT
// Serialize this function into an isolated localhost test page. No network,
// canvas readback, account data or concurrent VPU sessions are needed.
export async function roundtrip(codec, frames = 480, preference = 'prefer-hardware', rate = 60) {
    const width = 3840, height = 2160, pixels = width * height;
    const hevc = codec === 'hvc1.2.4.L153.B0';
    if ((!hevc && codec !== 'avc1.640034') || !Number.isInteger(frames) ||
        frames < 1 || frames > 960 || ![30, 60].includes(rate) ||
        !['prefer-hardware', 'prefer-software'].includes(preference))
        throw Error('Invalid 4K test configuration');
    const report = {codec, width, height, rate, frames, preference, hardwareVerified: false,
        encoded: 0, decoded: 0, bytes: 0, maxEncoderQueue: 0, maxDecoderQueue: 0,
        decodedFormats: []};
    const colorSpace = hevc ? {primaries: 'bt2020', transfer: 'pq', matrix: 'bt2020-ncl', fullRange: false}
        : {primaries: 'bt709', transfer: 'bt709', matrix: 'bt709', fullRange: false};
    const config = {codec, width, height, framerate: rate, bitrate: 40000000,
        hardwareAcceleration: preference, latencyMode: 'realtime'};
    if (!globalThis.isSecureContext || !globalThis.VideoEncoder || !globalThis.VideoDecoder)
        return {...report, error: 'WebCodecs unavailable'};
    const clock = index => Math.round(index * 1e6 / rate);
    const pool = [], chunks = [], configs = new Map(), pending = new Set();
    const encodedAt = [], decodedAt = [];
    function timing(times, start) {
        const gaps = times.slice(1).map((t, i) => t - times[i]).sort((a, b) => a - b);
        const span = times.at(-1) - times[0];
        return {firstMs: times[0] - start,
            fps: span > 0 ? (times.length - 1) * 1000 / span : null,
            p95GapMs: gaps[Math.ceil(0.95 * gaps.length) - 1] ?? null,
            maxGapMs: gaps.at(-1) ?? null};
    }
    const delay = ms => new Promise(resolve => setTimeout(resolve, ms));
    let enc, dec, failure, stage = 'encoder support';
    function check(test, msg) { if (!test) throw Error(msg); }
    function checkColor(c) {
        return c?.primaries === colorSpace.primaries && c?.transfer === colorSpace.transfer &&
            c?.matrix === colorSpace.matrix && c?.fullRange === false;
    }
    const stop = error => { failure ??= String(error.message || error).slice(0, 140); };
    function healthy() {
        if (failure) throw Error(failure);
        check(document.visibilityState === 'visible', 'Test page hidden');
    }
    async function drain(session) {
        let timer;
        try {
            await Promise.race([session.flush(), new Promise((_, reject) => {
                timer = setTimeout(() => reject(Error('Flush timeout')), 5000);
            })]);
            healthy();
        } finally { clearTimeout(timer); }
    }
    // Fixed-rate timestamps, with bounded catch-up. Never silently skip a frame.
    async function pace(session, field, start, index) {
        const until = start + index * 1000 / rate;
        if (until > performance.now()) await delay(until - performance.now());
        while (session[field] >= 6) {
            healthy();
            check(performance.now() - until < 2000, 'Queue stalled');
            await delay(2);
        }
        healthy();
        check(performance.now() - until < 2000, 'Submission more than two seconds late');
    }
    try {
        report.encoderOffered = (await VideoEncoder.isConfigSupported(config)).supported;
        if (!report.encoderOffered) throw Error('Requested encoder configuration unavailable');
        stage = 'input';
        // Four moving YUV test frames. Clone timestamps only in the timed region.
        for (let i = 0; i < 4; ++i) {
            const data = hevc ? new Uint16Array(pixels * 3 / 2) : new Uint8Array(pixels * 3 / 2);
            const scale = hevc ? 4 : 1;
            for (let x = 0; x < width; ++x)
                data[x] = scale * (16 + Math.floor(((x + 960 * i) % width) * 216 / width));
            for (let y = 1; y < height; ++y) data.copyWithin(y * width, 0, width);
            data.fill((112 + 8 * i) * scale, pixels, pixels * 5 / 4);
            data.fill((144 - 8 * i) * scale, pixels * 5 / 4);
            pool.push(new VideoFrame(data, {format: hevc ? 'I420P10' : 'I420',
                codedWidth: width, codedHeight: height, timestamp: 0, colorSpace,
                transfer: [data.buffer]}));
            check(checkColor(pool.at(-1).colorSpace), 'Input color mismatch');
        }
        stage = 'encode';
        enc = new VideoEncoder({error: stop, output(chunk, metadata) {
            if (failure) return;
            if (!pending.delete(chunk.timestamp) || !chunk.byteLength)
                return stop(Error('Unknown, duplicate or empty coded picture'));
            const d = metadata.decoderConfig;
            if (d) {
                report.signaled = {codec: d.codec, width: d.codedWidth, height: d.codedHeight,
                    color: d.colorSpace};
                if (d.codedWidth !== width || ![height, 2176].includes(d.codedHeight) ||
                    !(hevc ? /^(hvc1|hev1)\.2\./.test(d.codec) : /^avc1\.64/i.test(d.codec)))
                    return stop(Error('Coded profile or extent changed'));
                if (!checkColor(d.colorSpace)) report.colorMismatch = true;
                configs.set(chunks.length, {...d, hardwareAcceleration: preference});
            }
            report.bytes += chunk.byteLength;
            if (report.bytes > 96 * 1024 * 1024) return stop(Error('Coded storage limit'));
            chunks.push(chunk);
            encodedAt.push(performance.now());
            ++report.encoded;
        }});
        enc.configure(config);
        const encodeStart = performance.now();
        for (let i = 0; i < frames; ++i) {
            await pace(enc, 'encodeQueueSize', encodeStart, i);
            const timestamp = clock(i);
            const frame = new VideoFrame(pool[i % pool.length], {timestamp, duration: clock(i + 1) - timestamp});
            try {
                pending.add(timestamp);
                enc.encode(frame, {keyFrame: i % 120 === 0});
                report.maxEncoderQueue = Math.max(report.maxEncoderQueue, enc.encodeQueueSize);
            } finally { frame.close(); }
        }
        await drain(enc);
        report.encodeMs = performance.now() - encodeStart;
        enc.close();
        for (const f of pool.splice(0)) f.close();
        check(!pending.size && chunks.length === frames && chunks[0].type === 'key' && configs.has(0),
            'Encoder lost one or more pictures');
        report.encoderTiming = timing(encodedAt, encodeStart);
        stage = 'decoder support';
        for (const d of configs.values())
            check((await VideoDecoder.isConfigSupported(d)).supported, 'Requested decoder unavailable');
        stage = 'decode';
        dec = new VideoDecoder({error: stop, output(frame) {
            try {
                if (!pending.delete(frame.timestamp) || frame.displayWidth !== width ||
                    frame.displayHeight !== height) return stop(Error('Invalid decoded picture'));
                if (!checkColor(frame.colorSpace)) report.colorMismatch = true;
                // A GPU-backed frame may hide its pixel format. Keep that
                // uncertainty explicit without forcing a readback.
                const format = frame.format ?? 'opaque';
                if (!report.decodedFormats.includes(format)) report.decodedFormats.push(format);
                if (hevc && format !== 'opaque' && !['I420P10','P010'].includes(format))
                    return stop(Error('Expected 10-bit 4:2:0 output'));
                decodedAt.push(performance.now());
                ++report.decoded;
            } finally { frame.close(); }
        }});
        const decodeStart = performance.now();
        for (let i = 0; i < chunks.length; ++i) {
            if (configs.has(i)) dec.configure(configs.get(i));
            await pace(dec, 'decodeQueueSize', decodeStart, i);
            pending.add(chunks[i].timestamp);
            dec.decode(chunks[i]);
            report.maxDecoderQueue = Math.max(report.maxDecoderQueue, dec.decodeQueueSize);
        }
        await drain(dec);
        report.decodeMs = performance.now() - decodeStart;
        check(!pending.size && report.decoded === frames, 'Decoder lost one or more pictures');
        report.decoderTiming = timing(decodedAt, decodeStart);
        check(!report.colorMismatch, 'Color signaling was lost or changed');
        report.complete = true;
    } catch (error) {
        report.stage = stage;
        report.error = String(failure || error.message).slice(0, 160);
    } finally {
        for (const f of pool) f.close();
        for (const s of [enc, dec]) if (s && s.state !== 'closed') s.close();
    }
    return report;
}
