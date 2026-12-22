// SPDX-License-Identifier: GPL-2.0-or-later
import assert from 'node:assert/strict';
import {readFileSync} from "node:fs";
const recorded = process.argv[2] ? readFileSync(process.argv[2], "utf8").trim().split("\n").map(line => JSON.parse(line)) : null;
if (recorded) assert.equal(recorded.length, 4);
import {decodePair} from './ipp-pair.mjs';
const log = ['layout=le:s64/64:xyz+timestamp scale=0.000001 clock=boottime acquisition=1',
    ...Array.from({length: 416}, (_, i) => {
        const record = Buffer.alloc(32);
        record.writeBigInt64LE(1000000000n + BigInt(i) * 2403846n, 24);
        return 'scan=' + record.toString('hex');
    }), 'restored=1'].join('\n');
const anchors = [1n, 2n].map(i => ({frequencyHz: 19200000, tick: String(i * 19200000n),
    beforeNs: String(i * 1000000000n - 10n), afterNs: String(i * 1000000000n + 10n)}));
for (const [csid, sensor] of ['ov08d10', 'ov13b10'].entries()) {
    const frames = [0, 1].map(i => {
        const data = Buffer.alloc(64);
        const start = 1100000000n + BigInt(i) * 500000000n;
        const boot = start + 30000000n;
        const mono = boot - 100000000n;
        const sof = start * 192n / 10000n;
        [mono, boot, sof, sof + 400000n, sof - 100000n]
            .forEach((n, k) => data.writeBigUInt64LE(n, k * 8));
        [i + 10, i, csid, 1 + 2 * i].forEach((n, k) => data.writeUInt32LE(n, 40 + k * 4));
        return {sequence: i + 10, index: i, timestampUs: String(mono / 1000n),
            eventHex: data.toString('hex'), path: i + '.pgm'};
    });
    if (recorded) for (let i = 0; i < frames.length; i++) {
        const {path, ...expected} = frames[i];
        assert.deepEqual(recorded[csid * 2 + i], expected);
        frames[i] = {...recorded[csid * 2 + i], path};
    }
    const capture = {geometry: {sensor}, csid, frames, anchors, gyroLog: 'gyro.txt',
        kernelRelease: 'fixture', bootId: '00000000-0000-0000-0000-000000000000',
        requestedFrequencyHz: 416, readbackFrequencyHz: 416};
    const pair = decodePair(capture, log);
    assert.equal(pair.sensor, sensor);
    assert.equal(pair.frames[1].startBoottimeNs, '1600000000');
    for (const change of [
        c => { const data = Buffer.from(c.frames[1].eventHex, 'hex'); data.writeBigUInt64LE(1640000000n, 8); c.frames[1].eventHex = data.toString('hex'); },
        c => c.csid++, c => c.frames[0].sequence++, c => c.frames[0].index++,
        c => c.frames[0].timestampUs = '1', c => c.readbackFrequencyHz = 400,
        c => c.anchors[0].tick = '1', c => c.frames.reverse(),
        c => c.frames[0].eventHex = c.frames[0].eventHex.slice(0, 104) + '00'.repeat(12),
        c => c.frames[0].eventHex = c.frames[0].eventHex.slice(0, 126) + '01',
    ]) {
        const bad = structuredClone(capture);
        change(bad);
        assert.throws(() => decodePair(bad, log));
    }
}
console.log('IPP event pairing passed for both sensor labels and 20 inconsistent inputs');
