// SPDX-License-Identifier: GPL-2.0-or-later
import assert from 'node:assert/strict';
import {verifyCadence} from './o82-tuning.mjs';

function log(period) {
    return Array.from({length: 128}, (_, i) => {
        const scan = Buffer.alloc(32);
        scan.writeBigInt64LE(1_000_000_000n + BigInt(i) * BigInt(period), 24);
        return 'scan=' + scan.toString('hex');
    }).join('\n');
}
const front = {requestedFrequencyHz: 416};
assert(Math.abs(verifyCadence(log(2363000), front) - 423.2) < 0.1);
for (const bad of ['scan=ab', log(0), log(-1), log(9450000), log(4800000)]) {
    assert.throws(() => verifyCadence(bad, front));
}
