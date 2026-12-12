// SPDX-License-Identifier: MIT
// Optional stress run, separate from playback. Feed decoded pictures
// directly to WebCodecs. Retain only timestamps and stream metadata.
export async function openEncoder(codec, transfer) {
    const config = {codec, width: 3840, height: 2160, bitrate: 40000000, framerate: 60,
        latencyMode: 'realtime', hardwareAcceleration: 'prefer-hardware'};
    const sdr = transfer === 'BT709';
    const color = sdr ? 'bt709' : transfer === 'PQ' ? 'pq' : 'hlg';
    const matchesColor = c => c?.primaries === (sdr ? 'bt709' : 'bt2020') &&
        c.transfer === color && c.matrix === (sdr ? 'bt709' : 'bt2020-ncl');
    const matchesProfile = encoded => {
        if (codec.startsWith('vp09.'))
            return sdr ? /^vp09\.00\.\d\d\.08(?:\.|$)/.test(encoded) : /^vp09\.02\.\d\d\.10(?:\.|$)/.test(encoded);
        if (codec.startsWith('avc1.')) return sdr && /^avc1\.64[0-9a-f]{4}$/i.test(encoded);
        return sdr ? /^(?:hev1|hvc1)\.1\./.test(encoded) : /^(?:hev1|hvc1)\.2\./.test(encoded);
    };
    if (!globalThis.VideoEncoder || !(await VideoEncoder.isConfigSupported(config)).supported)
        throw Error('Chrome does not offer this 4K60 encoder configuration');
    const pending = new Set();
    const stats = {codec, submitted: 0, encoded: 0, maxQueue: 0, configurations: 0};
    let failure;
    const encoder = new VideoEncoder({
        error(e) { failure = e.name; },
        output(chunk, metadata) {
            const d = metadata?.decoderConfig;
            if (d) {
                ++stats.configurations;
                if (!(d.codedWidth === 3840 && [2160, 2176].includes(d.codedHeight)
                    && matchesColor(d.colorSpace) && matchesProfile(d.codec)))
                    failure = 'Encoded profile, resolution or color metadata mismatch';
            }
            if (!pending.delete(chunk.timestamp) || !chunk.byteLength)
                failure = 'Invalid or duplicate encoder output';
            ++stats.encoded;
        }
    });
    try {
        encoder.configure(config);
    } catch (e) {
        if (encoder.state !== 'closed') encoder.close();
        throw e;
    }
    return {
        stats,
        push(video, metadata) {
            if (failure) throw Error(failure);
            if (pending.size >= 12 || encoder.encodeQueueSize >= 6) throw Error('Encoder backpressure');
            const timestamp = Math.round(metadata.mediaTime * 1e6);
            const frame = new VideoFrame(video, {timestamp});
            try {
                if (frame.displayWidth !== 3840 || frame.displayHeight !== 2160 || !matchesColor(frame.colorSpace))
                    throw Error('Input frame lost color metadata or UHD extent');
                pending.add(timestamp);
                encoder.encode(frame, {keyFrame: stats.submitted === 0});
                ++stats.submitted;
                stats.maxQueue = Math.max(stats.maxQueue, encoder.encodeQueueSize);
            } finally {
                frame.close();
            }
        },
        async finish() {
            let timer;
            try {
                await Promise.race([encoder.flush(), new Promise((_, reject) => {
                    timer = setTimeout(() => reject(Error('Encoder flush timeout')), 3000);
                })]);
            } finally {
                clearTimeout(timer);
            }
            if (failure || pending.size || !stats.configurations || stats.encoded !== stats.submitted)
                throw Error(failure || 'Incomplete encoder output');
        },
        close() {
            if (encoder.state !== 'closed') encoder.close();
        }
    };
}
