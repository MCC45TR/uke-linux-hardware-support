// SPDX-License-Identifier: MIT
// PC only. Use a dedicated tablet Chrome window forwarded over SSH.
// Never changes playback settings, seeks, reloads or discards startup drops.
import {once} from 'node:events';
import {writeFile} from 'node:fs/promises';
import assert from 'node:assert/strict';
import {track, checkSample, checkDuration, verify, hasMediaError} from './hdr-contract.mjs';

import {observe} from './observe.mjs';
import {openEncoder} from './encoder.mjs';
const args = process.argv.slice(2);
const range = args[0] === '--sdr' ? 'sdr' : 'hdr';
if (range === 'sdr') args.shift();
assert.ok(args.length >= 2 && args.length <= 4);
const [id, output, interval = '120', codec = ''] = args;
const encoders = range === 'sdr' ? ['vp09.00.51.08', 'avc1.640034', 'hvc1.1.6.L153.B0']
    : ['vp09.02.51.10', 'hvc1.2.4.L153.B0'];
assert.ok(!codec || encoders.includes(codec));
const seconds = Number(interval);
assert.match(id, /^[\w-]{11}$/);
assert.ok(output);
checkDuration(seconds, codec);
const origin = process.env.PLAYBACK_ENDPOINT;
assert.match(origin, /^http:\/\/127\.0\.0\.1:\d{1,5}$/);
async function read(path) {
    const r = await fetch(origin + path, {redirect: 'error', signal: AbortSignal.timeout(5000)});
    assert.ok(r.ok);
    return r.json();
}
const {Browser: browser} = await read('/json/version');
assert.match(browser, /^Chrome\/\d+\./);
const pages = (await read('/json/list')).filter(t => t.type === 'page');
assert.equal(pages.length, 1, 'Use a dedicated Chrome window with a single YouTube tab');
const url = new URL(pages[0].url);
assert.equal(url.origin, 'https://www.youtube.com');
assert.equal(url.pathname, '/watch');
assert.equal(url.searchParams.get('v'), id);
const wsUrl = new URL(pages[0].webSocketDebuggerUrl);
assert.equal(wsUrl.origin, origin.replace('http:', 'ws:'));
const ws = new WebSocket(wsUrl);
const report = {browser, id, seconds, range, codec, faults: [], samples: []};
const pending = new Map(), players = new Map();
let sequence = 0, target;
function send(method, params = {}) {
    return new Promise((resolve, reject) => {
        const key = ++sequence;
        pending.set(key, {resolve, reject});
        ws.send(JSON.stringify({id: key, method, params}));
    });
}
function fault(cause) {
    if (report.faults.length < 10) report.faults.push(cause);
}
ws.addEventListener('close', () => {
    for (const {reject} of pending.values()) reject(Error('Chrome disconnected'));
    pending.clear();
});
ws.addEventListener('message', ({data}) => {
    const m = JSON.parse(data);
    if (m.id) {
        const op = pending.get(m.id);
        pending.delete(m.id);
        if (m.error) op.reject(Error('Chrome protocol error ' + m.error.code));
        else op.resolve(m.result);
        return;
    }
    const p = m.params;
    if (m.method === 'Media.playerErrorsRaised' && hasMediaError(p)) fault('decoder error');
    if (m.method !== 'Media.playerPropertiesChanged') return;
    const props = players.get(p.playerId) ?? {};
    for (const {name, value} of p.properties) {
        if (!['kVideoDecoderName', 'kResolution', 'kVideoTracks', 'kIsPlatformVideoDecoder'].includes(name)) continue;
        if (target === p.playerId && props[name] !== value) fault('decoder or format changed');
        props[name] = value;
    }
    players.set(p.playerId, props);
    if (target && p.playerId !== target && props.kResolution === '3840x2160')
        fault('ambiguous 4K player');
});


const timeout = setTimeout(() => ws.close(), (seconds + 15) * 1000);
try {
    await once(ws, 'open', {signal: AbortSignal.timeout(5000)});
    await send('Media.enable');
    await new Promise(r => setTimeout(r, 1000));
    const uhd = [...players].filter(([,p]) => p.kResolution === '3840x2160');
    assert.equal(uhd.length, 1, 'Require one active 4K decoder');
    target = uhd[0][0];
    report.properties = {...uhd[0][1]};
    const transfer = track(report.properties, range);
    const expression = '(' + observe + ')(' + [JSON.stringify(id), seconds,
        JSON.stringify(transfer), checkSample.toString(), JSON.stringify(codec), openEncoder.toString()].join(',') + ')';
    const {result, exceptionDetails} = await send('Runtime.evaluate',
        {expression, awaitPromise: true, returnByValue: true, timeout: (seconds + 5) * 1000});
    if (exceptionDetails || !result.value) throw Error('Page observation failed');
    report.samples = result.value.samples;
    report.frames = result.value.frames;
    report.events = result.value.events;
    report.encoding = result.value.encoding;
    for (const error of result.value.faults) fault(error);
    await send('Media.disable');
    console.log(JSON.stringify(verify(report)));
} catch (error) {
    fault(error.message);
    console.error('Measurement rejected:', report.faults);
    process.exitCode = 1;
} finally {
    clearTimeout(timeout);
    ws.close();
    await writeFile(output, JSON.stringify(report) + '\n', {mode: 0o600, flag: 'wx'});
}
