// SPDX-License-Identifier: MIT
import test from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';
import {roundtrip} from './uhd-roundtrip.mjs';

const avc = 'avc1.640034', pq = 'hvc1.2.4.L153.B0';
function mock(scenario) {
    let mapped = 0, active = 0, time = 0;
    const color = {primaries:'bt709', transfer:'bt709', matrix:'bt709', fullRange:false};
    class Frame {
        constructor(data, options) {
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
        static async isConfigSupported() { return {supported: scenario !== 'unsupported'}; }
        constructor({output}) { this.output = output; this.encodeQueueSize = 0; ++active; }
        configure(c) { this.config = c; }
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
    return async (codec, rate = 60) => {
        const result = await run(codec, 2, 'prefer-hardware', rate);
        assert.equal(active, 0);
        assert.equal(mapped, 0);
        assert.equal(result.hardwareVerified, false);
        return result;
    };
}
test('bounds before allocation', async () => {
    for (const n of [-1, 0, 1.5, 961]) await assert.rejects(roundtrip(avc, n));
    await assert.rejects(roundtrip('avc1.000000', 60));
    await assert.rejects(roundtrip(avc, 60, 'auto'));
    await assert.rejects(roundtrip(avc, 60, 'prefer-hardware', 59));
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
