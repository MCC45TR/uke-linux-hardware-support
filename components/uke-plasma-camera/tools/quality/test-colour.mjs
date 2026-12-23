// SPDX-License-Identifier: MIT
import assert from 'node:assert/strict';
import {mkdtempSync, readFileSync, writeFileSync, rmSync, existsSync, statSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {spawnSync} from 'node:child_process';

const exe = resolve(process.argv[2]);
const tmp = mkdtempSync(join(tmpdir(), 'uke-ccm-'));
const front = 'ov08d10', rear = 'ov13b10';
function chart(sensor, ct, index, change = '') {
    const name = join(tmp, sensor + ct + index + change);
    const rows = ['uke-linear-v1 ' + sensor + ' ' + ct,
        'split patch camera_r camera_g camera_b target_r target_g target_b'];
    for (let i = 0; i < 18; ++i) {
        const fit = i % 2 === 0;
        const r = (16 + i + index) / 64, g = (12 + i * 13 % 29) / 64, b = (21 + i * 7 % 23) / 64;
        const rgb = change === 'singular' ? [r,r,r] : [r,g,b];
        if (!fit && change === 'line') rgb[1] = (r + b) / 2;
        const target = !fit && change === 'bad' ? [r * 1.10 - .1 * g, g, b] : [(r+rgb[1])/2, (rgb[1]+b)/2, b];
        if (change === 'leak' && i === 1) {
            // Reuse the first fitting target under a different measurement and name.
            const first = rows[2].split(' ').slice(2).map(Number);
            rgb.splice(0, 3, first[0]+1/1024, first[1], first[2]);
            target.splice(0, 3, ...first.slice(3));
        }
        if (change === 'clip') rgb[1] = 1;
        rows.push([fit ? 'fit' : 'holdout', i, ...rgb, ...target].join(' '));
    }
    writeFileSync(name, rows.join('\n') + '\n');
    return name;
}
function run(sensor, out, files, error) {
    const dir = join(tmp, out);
    const result = spawnSync(exe, [sensor, dir, ...files], {encoding:'utf8'});
    if (error) {
        assert.equal(result.status, 1);
        assert.match(result.stderr, error);
        if (out !== sensor) assert(!existsSync(dir));
        return;
    }
    assert.equal(result.status, 0, result.stderr);
    const file = join(dir, sensor + '.yaml');
    assert.equal(statSync(file).mode & 0o777, 0o600);
    const text = readFileSync(file, 'utf8');
    assert.equal(text.includes('blackLevel: 4096'), sensor === rear);
    assert.deepEqual([...text.matchAll(/ct: (\d+)/g)].map(m => +m[1]), [2800, 4400, 6200]);
    const rows = [...text.matchAll(/ccm: (\[.+\])/g)];
    assert.equal(rows.length, 3);
    for (const m of rows) {
        const coeff = JSON.parse(m[1]);
        assert.equal(coeff.length, 9);
        [0.5,0.5,0,0,0.5,0.5,0,0,1].forEach((x,i) => assert(Math.abs(coeff[i]-x)<1e-7));
    }
}
try {
    for (const sensor of [front, rear]) {
        const files = [6200, 2800, 4400].map((ct,i) => chart(sensor, ct, i));
        run(sensor, sensor, files);
        run(sensor, sensor, files, /already exists/);
        run(sensor, 'few', files.slice(1), /Usage/);
        run(sensor, 'ct', [...files, files[0]], /duplicate colour temperature/);
        run(sensor, 'copy', [...files, chart(sensor, 3900, 0)], /Repeated chart/);
        run(sensor === rear ? front : rear, 'mix', files, /Mismatched sensor/);
        for (const [mode, error] of [['singular', /independent color/], ['bad', /held-out/], ['clip', /clipped or duplicate/],
            ['line', /Holdout patches/], ['leak', /holdout.*fitting colour/]])
            run(sensor, mode, [...files, chart(sensor,3900,4,mode)], error);
    }
    console.log('Both sensor profiles and 20 failure cases passed');
} finally {
    rmSync(tmp, {recursive:true, force:true});
}
