// SPDX-License-Identifier: GPL-2.0-or-later
// Bounded, PC-only inventory. No table content is exported.
import {readFileSync} from 'node:fs';
import {inspect} from '../eis/o82-tuning.mjs';
import assert from 'node:assert/strict';
import {pathToFileURL} from 'node:url';

export function inventory(file) {
    const {sensor} = inspect(file);
    const data = readFileSync(file);
    const word = i => data.readUInt32LE(i);
    const sections = new Map();
    let next = 216;
    for (let p = 168; p < 216; p += 12) {
        const id = word(p), offset = word(p + 4), size = word(p + 8);
        assert(id < 4 && !sections.has(id) && offset === next && size > 0 && offset + size <= data.length);
        sections.set(id, data.subarray(offset, offset + size));
        next += size;
    }
    assert.equal(next + 4, data.length); // Both pinned files have a four-byte trailer.
    const table = sections.get(0), records = [], groups = new Map();
    assert.equal(table.length % 60, 0);
    for (let p = 0; p < table.length; p += 60) {
        const id = table.readUInt32LE(p), ref = table.readUInt32LE(p + 56);
        const name = table.toString('latin1', p + 4, p + 36).split('\0')[0];
        const offset = table.readUInt32LE(p + 48), size = table.readUInt32LE(p + 52);
        assert(id === records.length + 1 && ref > 0 && ref <= id && /^[a-zA-Z0-9_]+$/.test(name));
        assert(size > 0 && offset + size <= sections.get(1).length);
        const record = {name, offset, size};
        if (ref !== id) assert.deepEqual(records[ref - 1], record);
        records.push(record);
        const count = groups.get(name) ?? {records: 0, aliases: 0};
        count.records++;
        if (ref !== id) count.aliases++;
        groups.set(name, count);
    }
    const aliases = [...groups.values()].reduce((n, x) => n + x.aliases, 0);
    assert.equal(records.length, sensor === 'ov08d10' ? 627 : 1016);
    assert.equal(aliases, sensor === 'ov08d10' ? 0 : 28);
    for (const key of ['aecxstartup', 'temporalAWBV1', 'cc13_ife_v2', 'bls12_ife_v2', 'lsc50_ife_v2',
        'gamma15_ife_v2', 'anr14_ipe_v2', 'asf35_ipe_v2', 'ContrastAF', 'PDAF', 'tf23_ipe_v2', 'mf13_sw_v2'])
        assert(groups.has(key), 'Missing ' + key);
    return {sensor, records: records.length, aliases, groups: Object.fromEntries(groups)};
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
    assert(process.argv.length === 4, 'Usage: node o82-isp.mjs FRONT_BIN REAR_BIN');
    const pair = process.argv.slice(2).map(inventory);
    assert.deepEqual(pair.map(x => x.sensor), ['ov08d10', 'ov13b10']);
    process.stdout.write(JSON.stringify(pair, null, 2) + '\n');
}
