// SPDX-License-Identifier: GPL-2.0-or-later
// PC only. Never distribute the proprietary tuning files or copy them to a profile.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFileSync, statSync} from 'node:fs';
import {pathToFileURL} from 'node:url';

const sha256 = data => createHash('sha256').update(data).digest('hex');
const files = new Map([
    ['2c44eee5256bf14e806937837279d200355c3cdb065cab4d7f9ae418da6989e3',
        {sensor: 'ov08d10', hz: 416, sha: '45b3573ad195cfcd7771f3ba93816b54c8073b61aa78abb4ab50f42df2120d28'}],
    ['b3337c6e4ce4b21a8e001b95c2bb2a1900b1ee839e0dc1e37e1421cbb9206e30',
        {sensor: 'ov13b10', hz: 400, sha: '16f0716d701058708ad0be4587c4534da715306c4e8687c685f70cdbcadc9746'}],
]);

export function inspect(path) {
    const stat = statSync(path);
    assert(stat.isFile() && [4903299, 10957832].includes(stat.size), 'Unexpected tuning file');
    const data = readFileSync(path);
    const expected = files.get(sha256(data));
    assert(expected, 'Unrecognized O82 tuning revision');
    const word = offset => data.readUInt32LE(offset);
    assert.equal(data.toString('ascii', 0, 20), 'QTI Chromatix Header');
    assert.equal(word(0xa0), 0xa8);
    const sections = new Map();
    for (let pos = 0xa8; pos < 0xd8; pos += 12) {
        const start = word(pos + 4);
        const end = start + word(pos + 8);
        assert(end <= data.length && !sections.has(word(pos)));
        sections.set(word(pos), data.subarray(start, end));
    }
    const table = sections.get(0);
    const payload = sections.get(1);
    assert.equal(table.length % 60, 0);
    let match;
    for (let i = 0; i < table.length; i += 60) {
        if (table.toString('ascii', i + 4, i + 36).split('\0')[0] !== 'eis16_sw') continue;
        assert(!match && table.readUInt32LE(i) === table.readUInt32LE(i + 56));
        assert.equal(table.readUInt32LE(i + 36), 0x60001);
        const start = table.readUInt32LE(i + 48);
        const size = table.readUInt32LE(i + 52);
        assert(size === 59784 && start + size <= payload.length);
        const record = payload.subarray(start, start + size);
        assert.deepEqual([0, 4, 8].map(offset => record.readUInt32LE(offset)), [1, 6, 0]);
        assert.equal(sha256(record), expected.sha);
        // 20-byte serialized prefix, then the v1.6 payload's gyro frequency.
        const requestedFrequencyHz = record.readUInt32LE(20 + 116);
        assert.equal(requestedFrequencyHz, expected.hz);
        match = {sensor: expected.sensor, eis16Sha256: expected.sha, requestedFrequencyHz};
    }
    assert(match, 'Missing EIS record');
    return match;
}

export function verifyCadence(log, reference) {
    const times = [...log.matchAll(/^scan=([a-f0-9]{64})\r?$/gm)]
        .map(([, hex]) => Buffer.from(hex, 'hex').readBigInt64LE(24));
    assert(times.length >= 2 && times.every((t, i) => t > 0n && (!i || t > times[i - 1])),
        'Missing or unordered gyro timestamps');
    const measured = (times.length - 1) * 1e9 / Number(times.at(-1) - times[0]);
    // A tolerance checks the sample clock, never selects a replacement IIO rate.
    assert(Math.abs(measured / reference.requestedFrequencyHz - 1) <= 0.05,
        'Recorded gyro cadence disagrees with the requested rate');
    return measured;
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
    try {
        assert.equal(process.argv.length, 3, 'Usage: node o82-tuning.mjs TUNED_BIN');
        console.log(JSON.stringify(inspect(process.argv[2])));
    } catch (error) {
        console.error(error.message);
        process.exitCode = 1;
    }
}
