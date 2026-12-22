// SPDX-License-Identifier: GPL-2.0-or-later
// Combine a measured chart fit with independently qualified timing.
// Use the actual provider for the final geometry, timing and residual checks.
import assert from 'node:assert/strict';
import {readFileSync, writeFileSync, mkdtempSync, unlinkSync, rmdirSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {spawnSync} from 'node:child_process';

const json = path => JSON.parse(readFileSync(path, 'utf8'));
function prepare(fitPath, timingPath, provider, output) {
    const opticalFit = json(fitPath);
    const {geometry, timing, reprojectionLimitPixels, gyroRotationLimitRadians} = json(timingPath);
    assert.deepEqual(geometry, opticalFit.geometry, 'Timing and lens modes differ');
    assert.equal(geometry.sensor, 'ov08d10', 'Only the front meeting route is available');
    if (opticalFit.measuredDelay !== undefined)
        assert.equal(timing.exposureToCompletionNs, opticalFit.measuredDelay.exposureToCompletionNs,
            'Exposure delay disagrees with the measured motion');
    const gyroFrequencyHz = opticalFit.gyroscope.requestedFrequencyHz;
    assert.equal(gyroFrequencyHz, 416, 'Expected a rated front optical fit');
    const bytes = JSON.stringify({version: 1, mediaDevice: '/dev/media0', opticalFit,
        gyroFrequencyHz, timing, reprojectionLimitPixels, gyroRotationLimitRadians}, null, 2) + '\n';
    const dir = mkdtempSync(join(tmpdir(), 'uke-profile-'));
    const candidate = join(dir, 'check.json');
    try {
        writeFileSync(candidate, bytes, {mode: 0o600, flag: 'wx'});
        const check = spawnSync(provider, ['--check-eis-profile', candidate],
            {encoding: 'utf8', timeout: 10000, maxBuffer: 4096});
        assert(check.status === 0 && check.stdout.trim() === 'sensor=ov08d10 requestedGyroHz=416',
            'Provider rejected calibration or does not support this rate');
        writeFileSync(output, bytes, {mode: 0o600, flag: 'wx'});
    } finally {
        try { unlinkSync(candidate); } finally { rmdirSync(dir); }
    }
}
try {
    assert.equal(process.argv.length, 6, 'Usage: node make-profile.mjs FIT TIMING PROVIDER NEW_OUTPUT');
    prepare(...process.argv.slice(2));
} catch (error) {
    console.error(error.message);
    process.exitCode = 1;
}
