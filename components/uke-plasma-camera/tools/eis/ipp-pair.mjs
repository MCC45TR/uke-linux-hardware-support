// SPDX-License-Identifier: GPL-2.0-or-later
// PC only. Decode two IPP events from the same Uke capture session.
import assert from 'node:assert/strict';
import {readFileSync, realpathSync, writeFileSync} from 'node:fs';
import {basename, dirname, join} from 'node:path';
import {pathToFileURL} from 'node:url';
import {verifyCadence} from './o82-tuning.mjs';

function ns(text) {
    assert(typeof text === 'string' && /^[1-9][0-9]{0,18}$/.test(text), 'Expected a decimal clock reading');
    return BigInt(text);
}
function anchor({tick, beforeNs, afterNs, frequencyHz}) {
    const a = ns(beforeNs), b = ns(afterNs);
    assert(frequencyHz === 19200000 && b >= a && b - a < 5000n, 'Unqualified Uke clock reference');
    return {tick: ns(tick), boot: (a + b) / 2n};
}

export function decodePair(manifest, log) {
    const {geometry, kernelRelease, bootId, frames, csid, requestedFrequencyHz, gyroLog, anchors} = manifest;
    assert(['ov08d10', 'ov13b10'].includes(geometry.sensor) && Number.isSafeInteger(csid) && csid >= 0);
    assert(typeof bootId === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(bootId));
    assert(typeof kernelRelease === 'string' && /^[a-zA-Z0-9._+-]+$/.test(kernelRelease));
    assert(requestedFrequencyHz === 416 && manifest.readbackFrequencyHz === requestedFrequencyHz,
        'Use an independently acquired 416 Hz Linux series');
    verifyCadence(log, manifest);
    assert(log.startsWith('layout=le:s64/64:xyz+timestamp scale=') &&
        log.includes(' clock=boottime acquisition=1\n') && log.trimEnd().endsWith('\nrestored=1'));
    const scans = [...log.matchAll(/^scan=([a-f0-9]{64})$/gm)]
        .map(([, hex]) => Buffer.from(hex, 'hex').readBigInt64LE(24));
    assert(anchors.length === 2 && frames.length === 2);
    const [a, b] = anchors.map(anchor);
    const dt = b.tick - a.tick, elapsed = b.boot - a.boot;
    const nominal = dt * 1000000000n / 19200000n;
    assert(dt > 0n && elapsed > 0n && 100n * (elapsed - nominal) < nominal &&
        100n * (nominal - elapsed) < nominal, 'Clock discontinuity');
    function toBoot(tick) {
        assert(tick >= a.tick && tick <= b.tick, 'Tick outside anchors');
        return a.boot + (tick - a.tick) * elapsed / dt;
    }
    let offset;
    const result = frames.map(({path, sequence, index, timestampUs, eventHex}) => {
        assert(typeof eventHex === 'string' && /^[a-f0-9]{128}$/.test(eventHex));
        const data = Buffer.from(eventHex, 'hex');
        const mono = data.readBigUInt64LE(0), boot = data.readBigUInt64LE(8);
        offset ??= boot - mono;
        assert(boot - mono === offset, 'Suspend or clock mismatch within the capture');
        const start = data.readBigUInt64LE(16), end = data.readBigUInt64LE(24);
        const previous = data.readBigUInt64LE(32);
        assert(data.readUInt32LE(40) === sequence && data.readUInt32LE(44) === index &&
            data.readUInt32LE(48) === csid && ns(timestampUs) === mono / 1000n,
            'Event and capture buffer disagree');
        assert([1, 3].includes(data.readUInt32LE(52)) && data.readBigUInt64LE(56) === 0n &&
            previous > 0n && previous < start && start < end, 'Invalid or ambiguous receiver pair');
        const sof = toBoot(start), eof = toBoot(end);
        assert(scans[0] < sof && sof < eof && eof <= boot && boot < scans.at(-1) &&
            boot <= b.boot && boot >= mono, 'Inconsistent acquisition window');
        return {path, sequence, startBoottimeNs: String(sof), endBoottimeNs: String(eof),
            completionBoottimeNs: String(boot)};
    });
    assert(result[0].sequence < result[1].sequence && result[0].path !== result[1].path &&
        ns(result[0].completionBoottimeNs) < ns(result[1].startBoottimeNs));
    const {sensor, width, height, sensorFrameSize, ispCrop, rawFormat, horizontalFlip, verticalFlip} = geometry;
    return {source: 'chart-optical', frameClock: 'boottime', sensor, width, height, sensorFrameSize,
        ispCrop, rawFormat, horizontalFlip, verticalFlip, kernelRelease, bootId, gyroLog,
        requestedFrequencyHz, frames: result};
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
    assert(process.argv.length === 3, 'Usage: node ipp-pair.mjs CAPTURE_JSON');
    const input = realpathSync(process.argv[2]), dir = dirname(input);
    const manifest = JSON.parse(readFileSync(input, 'utf8'));
    function sibling(name) {
        assert(typeof name === 'string' && basename(name) === name && name !== '.' && name !== '..');
        const file = realpathSync(join(dir, name));
        assert(dirname(file) === dir);
        return file;
    }
    const result = decodePair(manifest, readFileSync(sibling(manifest.gyroLog), 'utf8'));
    for (const frame of result.frames) sibling(frame.path);
    writeFileSync(join(dir, 'frame-pairs.json'), JSON.stringify(result) + '\n', {flag: 'wx', mode: 0o600});
}
