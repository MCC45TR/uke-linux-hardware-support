// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';
import {roundtrip} from './uhd-roundtrip.mjs';

const avc = 'avc1.640034', pq = 'hvc1.2.4.L153.B0';
function mock(scenario) {
    let mapped = 0, active = 0, time = 0;
    const input = [], requests = [];
    const color = {primaries:'bt709', transfer:'bt709', matrix:'bt709', fullRange:false};
    class Frame {
        constructor(data, options) {
            if (ArrayBuffer.isView(data)) {
                const uv = 3840 * 2160;
                input.push([options.format, data[uv], data[uv + 1], data[data.length - 1]]);
            }
            this.timestamp = options.timestamp;
            this.colorSpace = options.colorSpace ?? data.colorSpace;
            this.displayWidth = 3840;
            this.displayHeight = 2160;
            if (scenario === 'eight') this.format = 'NV12';
            if (scenario === 'ten') this.format = 'I420P10';
            ++mapped;
        }
        close() { --mapped; }
    }
    class Encoder {
        static async isConfigSupported(c) {
            if (this === Encoder) {
                requests.push(c);
                if (scenario === 'cbr-only')
                    return {supported: c.bitrateMode === 'constant' && c.framerate === 30};
            }
            return {supported: scenario !== 'unsupported'};
        }
        constructor({output}) { this.output = output; this.encodeQueueSize = 0; ++active; }
        configure(c) {
            if (this.constructor === Encoder) assert.deepEqual(c, requests.at(-1));
            this.config = c;
        }
        encode(frame) {
            if (scenario === 'drop') return;
            const chunk = {type: 'key', byteLength: 1024, timestamp: frame.timestamp};
            const d = {codec: this.config.codec, codedWidth:3840, codedHeight:2160,
                colorSpace: scenario === 'color' ? color : frame.colorSpace};
            this.output(chunk, {decoderConfig:d});
            if (scenario === 'duplicate') this.output(chunk, {});
        }
        close() { --active; this.state = 'closed'; }
        async flush() {}
    }
    class Decoder extends Encoder {
        constructor(callbacks) {
            assert.equal(active, 0, 'encoder must be closed first');
            super(callbacks);
            this.decodeQueueSize = 0;
        }
        decode(chunk) {
            if (scenario !== 'missing')
                this.output(new Frame({}, {timestamp:chunk.timestamp, colorSpace:this.config.colorSpace}));
        }
    }
    const context = vm.createContext({VideoFrame:Frame,VideoEncoder:Encoder,VideoDecoder:Decoder,
        document:{visibilityState:scenario === 'hidden' ? 'hidden' : 'visible'},
        isSecureContext:true,performance:{now:()=>++time},setTimeout,clearTimeout});
    const run = vm.runInContext('(' + roundtrip.toString() + ')', context);
    return async (codec, rate = 60, mode, format) => {
        const result = await run(codec, 2, 'prefer-hardware', rate, mode, format);
        assert.equal(active, 0);
        assert.equal(mapped, 0);
        assert.equal(result.hardwareVerified, false);
        return {...result, input, requests};
    };
}
test('bounds before allocation', async () => {
    for (const n of [-1, 0, 1.5, 961]) await assert.rejects(roundtrip(avc, n));
    await assert.rejects(roundtrip('avc1.000000', 60));
    await assert.rejects(roundtrip(avc, 60, 'auto'));
    await assert.rejects(roundtrip(avc, 60, 'prefer-hardware', 59));
    await assert.rejects(roundtrip(avc, 60, 'prefer-hardware', 60, 'unknown'));
    await assert.rejects(roundtrip(avc, 60, 'prefer-hardware', 60, 'constant', 'I420P10'));
    await assert.rejects(roundtrip(pq, 60, 'prefer-hardware', 60, 'constant', 'NV12'));
});
test('separate CBR and VBR support at each frame rate without silent fallback', async () => {
    for (const [rate, mode, supported] of [[60, 'constant', false], [30, 'variable', false],
            [30, 'constant', true]]) {
        const r = await mock('cbr-only')(avc, rate, mode);
        assert.equal(r.bitrateMode, mode);
        assert.equal(r.encoderOffered, supported);
        assert.equal(r.requests.length, 1);
        assert.equal(r.requests[0].framerate, rate);
        assert.equal(r.requests[0].bitrateMode, mode);
        assert.equal(r.requests[0].bitrate, 40000000);
        assert.equal(r.requests[0].hardwareAcceleration, 'prefer-hardware');
        assert.equal(r.encoded, supported ? 2 : 0);
        assert.equal(r.input.length, supported ? 4 : 0);
    }
    const r = await mock('cbr-only')(avc, 30);
    assert.equal(r.complete, true);
    assert.equal(r.inputFormat, 'I420');
    assert.deepEqual(r.input[0], ['I420', 112, 112, 144]);
});
test('NV12 has interleaved chroma and PQ uses planar 10-bit samples', async () => {
    const r = await mock('ok')(avc, 30, 'constant', 'NV12');
    assert.equal(r.inputFormat, 'NV12');
    assert.equal(r.complete, true);
    for (const [i, row] of r.input.entries())
        assert.deepEqual(row, ['NV12', 112 + 8 * i, 144 - 8 * i, 144 - 8 * i]);
    const h = await mock('ok')(pq);
    assert.deepEqual(h.input[0], ['I420P10', 448, 448, 576]);
    assert.equal(h.inputFormat, 'I420P10');
});
test('30 fps control remains distinct from the target rate', async () => {
    const report = await mock('ok')(avc, 30);
    assert.equal(report.rate, 30);
    assert.equal(report.complete, true);
    assert.equal(report.decodedFormats[0], 'opaque');
});
test('reject 8-bit PQ output and report visible 10-bit formats', async () => {
    assert.match((await mock('eight')(pq)).error, /10-bit/);
    assert.equal((await mock('ten')(pq)).decodedFormats[0], 'I420P10');
});
test('closed sessions and original timestamps for both profiles', async () => {
    for (const codec of [avc, pq]) {
        const r = await mock('ok')(codec);
        assert.equal(r.complete, true);
        assert.equal(r.encoded, 2);
        assert.equal(r.decoded, 2);
        assert.ok(r.decoderTiming.fps > 0 && r.encoderTiming.fps > 0);
    }
});
for (const [scenario, text] of Object.entries({hidden:/hidden/,unsupported:/unavailable/,
    duplicate:/duplicate/,drop:/Encoder lost/,missing:/Decoder lost/,color:/Color signaling/})) {
    test('reject ' + scenario, async () => {
        const r = await mock(scenario)(pq);
        assert.match(r.error, text);
        assert.ok(!r.complete);
    });
}
