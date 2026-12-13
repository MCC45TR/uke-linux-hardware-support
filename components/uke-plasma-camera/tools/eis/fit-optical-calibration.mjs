// SPDX-License-Identifier: GPL-2.0-or-later
import {inspect, verifyCadence} from './o82-tuning.mjs';
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdtempSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {basename, dirname, join, resolve} from 'node:path';

const json = path => JSON.parse(readFileSync(path, 'utf8'));
const digest = bytes => createHash('sha256').update(bytes).digest('hex');

function asset(directory, name) {
    assert(typeof name === 'string' && basename(name) === name && name !== '.' && name !== '..',
        'An exported asset must be a file inside its capture bundle');
    const path = realpathSync(join(directory, name));
    assert(dirname(path) === directory && statSync(path).isFile(), 'An exported asset left its capture bundle');
    return path;
}

function ns(value) {
    assert(typeof value === 'string' && /^[1-9][0-9]{0,18}$/.test(value), 'Invalid acquisition timestamp');
    const timestamp = BigInt(value);
    assert(timestamp <= 0x7fff_ffff_ffff_ffffn, 'Acquisition timestamp exceeds the signed clock range');
    return timestamp;
}

function loadPair(path) {
    const capture = json(path);
    assert(capture.source === 'chart-optical' && capture.frameClock === 'boottime',
        'Only optical chart captures with paired BOOTTIME acquisition can contribute');
    const {sensor, width, height, sensorFrameSize, ispCrop, rawFormat, horizontalFlip, verticalFlip,
        kernelRelease, bootId} = capture;
    assert(typeof sensor === 'string' && /^[a-z0-9]+$/.test(sensor) && sensorFrameSize?.length === 2 && ispCrop?.length === 4);
    assert(typeof rawFormat === 'string' && /^S(?:RGGB|BGGR|GBRG|GRBG)10_1X10$/.test(rawFormat)
        && typeof horizontalFlip === 'boolean' && typeof verticalFlip === 'boolean'
        && typeof kernelRelease === 'string' && /^[a-zA-Z0-9._+-]+$/.test(kernelRelease)
        && typeof bootId === 'string' && /^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(bootId),
        'Capture is missing its raw sensor orientation or exact running boot');
    const [inputWidth, inputHeight] = sensorFrameSize;
    const [left, top, cropWidth, cropHeight] = ispCrop;
    assert([width, height, inputWidth, inputHeight, left, top, cropWidth, cropHeight]
        .every(value => Number.isSafeInteger(value) && value >= 0 && value <= 0xffff && value % 2 === 0));
    assert(width > 0 && height > 0 && width === cropWidth && height === cropHeight
        && left + width <= inputWidth && top + height <= inputHeight, 'Invalid full-size NV12 crop geometry');
    assert(Array.isArray(capture.frames) && capture.frames.length === 2, 'Expected two exported chart frames');
    const directory = dirname(path);
    const gyro = asset(directory, capture.gyroLog);
    const frames = capture.frames.map(({path: name, sequence, startBoottimeNs, endBoottimeNs, completionBoottimeNs}) => {
        const start = ns(startBoottimeNs);
        const end = ns(endBoottimeNs);
        const completion = ns(completionBoottimeNs);
        assert(start < end && end <= completion && Number.isSafeInteger(sequence) && sequence >= 0,
            'Invalid frame acquisition order');
        const image = asset(directory, name);
        return {image, sequence, start, completion, boottime: String(start + (end - start) / 2n)};
    });
    assert(frames[0].image !== frames[1].image && frames[0].sequence < frames[1].sequence
        && frames[0].completion < frames[1].start, 'Chart frames must be from successive positions');
    return {requestedFrequencyHz: capture.requestedFrequencyHz, geometry: {sensor, width, height, sensorFrameSize, ispCrop, rawFormat, horizontalFlip, verticalFlip},
        boot: {kernelRelease, bootId}, gyro, frames};
}

function run(tool, file) {
    const result = spawnSync(tool, [file], {encoding: 'utf8', timeout: 60_000, maxBuffer: 65536});
    if (result.error) throw result.error;
    if (result.status !== 0) throw new Error(result.stderr.trim() || `${basename(tool)} exited ${result.status}`);
    return JSON.parse(result.stdout);
}

function fit(configPath, lensTool, axesTool) {
    const settings = json(configPath);
    const directory = dirname(configPath);
    const reference = settings.tuningFile === undefined ? null : inspect(resolve(directory, settings.tuningFile));
    const nativeRate = settings.linuxGyroHz;
    if (nativeRate !== undefined) {
        assert(!reference && nativeRate === 416, 'Linux acquisition must be separate from O82 tuning');
    }
    const pairs = new Map();
    let geometry;
    let boot;
    function pair(path) {
        const key = realpathSync(resolve(directory, path));
        if (!pairs.has(key)) {
            const capture = loadPair(key);
            if (nativeRate !== undefined) {
                assert(['ov08d10', 'ov13b10'].includes(capture.geometry.sensor) && capture.requestedFrequencyHz === nativeRate);
                verifyCadence(readFileSync(capture.gyro, 'utf8'), capture);
            }
            if (reference) {
                assert.equal(capture.geometry.sensor, reference.sensor, 'Tuning belongs to another sensor');
                assert.equal(capture.requestedFrequencyHz, reference.requestedFrequencyHz,
                    'Acquisition did not request this tuning rate');
                verifyCadence(readFileSync(capture.gyro, 'utf8'), reference);
            }
            if (geometry) assert.deepEqual(capture.geometry, geometry, 'Capture sensor or crop did not match');
            if (boot) assert.deepEqual(capture.boot, boot, 'Optical captures must share one boot');
            geometry ??= capture.geometry;
            boot ??= capture.boot;
            pairs.set(key, capture);
        }
        return pairs.get(key);
    }
    const images = new Set();
    function lensImage({capture, sequence}) {
        const frame = pair(capture).frames.find(entry => entry.sequence === sequence);
        assert(frame, 'Requested lens image is absent in the paired export');
        const hash = digest(readFileSync(frame.image));
        assert(!images.has(hash), 'Lens training and verification must use distinct images');
        images.add(hash);
        return frame.image;
    }
    const {checkerboard, maximumLensRmsPixels, maximumGyroGapNs, stationaryWindowNs, maximumEndpointRadPerSecond} = settings;
    assert(settings.training.length >= 6 && settings.verification.length >= 1 && settings.axisCaptures.length >= 2,
        'Provide six training views, independent verification views and multiple paired turns');
    const trainingImages = settings.training.map(lensImage);
    const verificationImages = settings.verification.map(lensImage);
    const gyroLogs = new Set();
    const trials = settings.axisCaptures.map(path => {
        const {frames: [first, last], gyro} = pair(path);
        const hash = digest(readFileSync(gyro));
        assert(!gyroLogs.has(hash), 'Each optical turn needs its own acquisition log');
        for (const frame of [first, last]) images.add(digest(readFileSync(frame.image)));
        gyroLogs.add(hash);
        return {reference: first.image, observed: last.image, gyroLog: gyro,
            referenceBoottimeNs: first.boottime, observedBoottimeNs: last.boottime};
    });
    const work = mkdtempSync(join(tmpdir(), 'uke-optical-fit.'));
    try {
        const lensConfig = join(work, 'lens.json');
        const axisConfig = join(work, 'axes.json');
        const {columns, rows} = checkerboard;
        writeFileSync(lensConfig, JSON.stringify({columns, rows, maximumRmsPixels: maximumLensRmsPixels,
            trainingImages, verificationImages}), {mode: 0o600});
        const lens = run(lensTool, lensConfig);
        assert(lens.width === geometry.width && lens.height === geometry.height, 'Optical image does not match crop');
        writeFileSync(axisConfig, JSON.stringify({...lens, checkerboard, frameClock: 'boottime',
            maximumGyroGapNs, stationaryWindowNs, maximumEndpointRadPerSecond, trials}), {mode: 0o600});
        const gyroscope = run(axesTool, axisConfig);
        if (nativeRate !== undefined) {
            gyroscope.requestedFrequencyHz = nativeRate;
            gyroscope.source = 'linux-iio';
        }
        if (reference) {
            gyroscope.eis16Sha256 = reference.eis16Sha256;
            gyroscope.requestedFrequencyHz = reference.requestedFrequencyHz;
        }
        const fit = {geometry, lens, gyroscope};
        if (settings.delaySearch !== undefined) {
            assert(reference || nativeRate, 'Delay fitting requires a checked acquisition rate');
            const dynamic = (name, verification) => {
                const {frames: [first, last], gyro} = pair(name);
                const hash = digest(readFileSync(gyro));
                assert(!gyroLogs.has(hash), 'Delay fitting requires independent motion captures');
                gyroLogs.add(hash);
                for (const frame of [first, last]) {
                    const id = digest(readFileSync(frame.image));
                    assert(!images.has(id), 'Motion captures must use independent chart views');
                    images.add(id);
                }
                return {reference: first.image, observed: last.image, gyroLog: gyro, verification,
                    firstCompletionNs: String(first.completion), lastCompletionNs: String(last.completion)};
            };
            const search = settings.delaySearch;
            const motion = [...search.training.map(name => dynamic(name, false)),
                ...search.verification.map(name => dynamic(name, true))];
            const config = join(work, 'delay.json');
            writeFileSync(config, JSON.stringify({...lens, checkerboard, frameClock: 'boottime',
                signedMapping: gyroscope.signedMapping, maximumGyroGapNs, delaySearch: search, trials: motion}), {mode: 0o600});
            fit.measuredDelay = run(axesTool, config);
        }
        return fit;
    } finally {
        rmSync(work, {recursive: true});
    }
}

if (process.argv.length !== 5) {
    process.stderr.write('Usage: node fit-optical-calibration.mjs CAPTURES_JSON LENS_SOLVER AXIS_SOLVER\n');
    process.exitCode = 2;
} else {
    try {
        const [, , config, lensTool, axesTool] = process.argv;
        const result = fit(realpathSync(config), realpathSync(lensTool), realpathSync(axesTool));
        process.stdout.write(JSON.stringify(result, null, 2) + '\n');
    } catch (error) {
        process.stderr.write(`Optical calibration refused: ${error.message}\n`);
        process.exitCode = 1;
    }
}
