// SPDX-License-Identifier: MIT
export async function observe(id, seconds, transfer, check, codec, openEncoder) {
    const host = document.querySelector('#movie_player');
    const v = host?.querySelector('video.html5-main-video');
    if (!v || !v.requestVideoFrameCallback) return {faults: ['video missing']};
    const samples = [], faults = [], interruptions = [];
    const processing = new Map();
    let processed = 0;
    const frames = {count: 0, holes: 0, discontinuities: 0, maxGapMs: 0,
        unobservedSubmissions: 0, missingIntervals: 0, extraSubmissions: 0,
        unknownIntervals: 0, firstMismatch: null};
    const events = ['pause', 'waiting', 'stalled', 'seeking', 'resize', 'error', 'ended',
        'ratechange', 'emptied', 'loadstart', 'visibilitychange', 'fullscreenchange'];
    const hdr = matchMedia('(dynamic-range: high)');
    const bufferedSeconds = () => {
        const ranges = v.buffered;
        for (let i = 0; i < ranges.length; ++i)
            if (ranges.start(i) <= v.currentTime && ranges.end(i) >= v.currentTime)
                return ranges.end(i) - v.currentTime;
        return 0;
    };
    const changed = event => {
        if (!faults.length) faults.push(event.type);
        if (interruptions.length >= 8) return;
        const q = v.getVideoPlaybackQuality();
        interruptions.push({type: event.type, wall: performance.now(), mediaTime: v.currentTime,
            total: q.totalVideoFrames, dropped: q.droppedVideoFrames, buffered: bufferedSeconds(),
            ready: v.readyState, paused: v.paused, visible: !document.hidden,
            fullscreen: document.fullscreenElement?.contains(v) === true});
    };
    const source = name => ['visibilitychange', 'fullscreenchange'].includes(name) ? document : v;
    const sample = () => {
        const q = v.getVideoPlaybackQuality(), stats = host.getStatsForNerds?.() ?? {};
        const s = {id: host.getVideoData?.()?.video_id, wall: performance.now(),
            time: v.currentTime, total: q.totalVideoFrames, dropped: q.droppedVideoFrames,
            width: v.videoWidth, height: v.videoHeight, rate: v.playbackRate,
            visible: v.isConnected && !document.hidden && v.getClientRects().length > 0,
            fullscreen: document.fullscreenElement?.contains(v) === true, hdrDisplay: hdr.matches,
            ad: host.classList.contains('ad-showing'), paused: v.paused, seeking: v.seeking,
            ready: v.readyState, error: !!v.error, ended: v.ended, buffered: bufferedSeconds(),
            resolution: stats.resolution, codecs: stats.codecs, color: stats.color, quality: host.getPlaybackQuality?.()};
        samples.push(s);
        check(s, transfer, id);
    };
    let prev, handle, encoder;
    // Require both nominal rates to agree on the number of media steps.
    // An unobserved submission can still have reached the compositor.
    function compareClocks(pts, submissions, mediaTime) {
        const intervals = Math.round(pts * 60);
        if (pts < 0 || pts > 2 || intervals !== Math.round(pts * 60000 / 1001) ||
            Math.min(Math.abs(pts - intervals / 60),
                Math.abs(pts - intervals * 1001 / 60000)) > 0.002) {
            ++frames.unknownIntervals;
            return;
        }
        if (intervals === submissions) return;
        if (intervals > submissions) frames.missingIntervals += intervals - submissions;
        else frames.extraSubmissions += submissions - intervals;
        frames.firstMismatch ??= {mediaTime, intervals, submissions};
    }
    function onFrame(_, f) {
        if (faults.length) return;
        ++frames.count;
        if (f.width !== 3840 || f.height !== 2160) { faults.push('frame size changed'); return; }
        if (!Number.isSafeInteger(f.presentedFrames) || f.presentedFrames <= 0 ||
            (prev && f.presentedFrames <= prev.presentedFrames) ||
            !Number.isFinite(f.mediaTime) || !Number.isFinite(f.expectedDisplayTime)) {
            faults.push('invalid submission metadata');
            return;
        }
        if (encoder) {
            try { encoder.push(v, f); }
            catch (e) { faults.push(e.message); return; }
        }
        if (Number.isFinite(f.processingDuration)) {
            const ms = f.processingDuration * 1000;
            processing.set(ms, (processing.get(ms) ?? 0) + 1);
            ++processed;
        }
        if (prev) {
            const gap = f.expectedDisplayTime - prev.expectedDisplayTime;
            const pts = f.mediaTime - prev.mediaTime;
            const submissions = f.presentedFrames - prev.presentedFrames;
            const regular = pts >= 0.014 && pts <= 0.020;
            if (submissions > 1) {
                ++frames.holes;
                frames.unobservedSubmissions += submissions - 1;
            }
            if (submissions > 1 || !regular) compareClocks(pts, submissions, f.mediaTime);
            if (!(regular && gap > 0 && gap < 1000 * 1.75 / 59.94))
                ++frames.discontinuities;
            frames.maxGapMs = Math.max(frames.maxGapMs, gap);
        }
        prev = f;
        handle = v.requestVideoFrameCallback(onFrame);
    }
    for (const name of events) source(name)
        .addEventListener(name, changed);
    hdr.addEventListener('change', changed);
    try {
        if (codec) encoder = await openEncoder(codec, transfer);
        sample();
        handle = v.requestVideoFrameCallback(onFrame);
        for (let i = 1; i <= seconds && !faults.length; ++i) {
            const due = samples[0].wall + i * 1000;
            await new Promise(r => setTimeout(r, Math.max(0, Math.ceil(due - performance.now()))));
            sample();
        }
        if (handle !== undefined) {
            v.cancelVideoFrameCallback(handle);
            handle = undefined;
        }
        if (encoder && !faults.length) await encoder.finish();
    } catch (e) {
        faults.push(e.message);
    } finally {
        encoder?.close();
        if (handle !== undefined) v.cancelVideoFrameCallback(handle);
        hdr.removeEventListener('change', changed);
        for (const name of events) source(name)
            .removeEventListener(name, changed);
    }
    // Preserve the original percentile rank without sorting one entry per frame.
    let rank = Math.floor(processed * 0.95);
    frames.p95ProcessingMs = null;
    for (const ms of [...processing.keys()].sort((a, b) => a - b)) {
        rank -= processing.get(ms);
        if (rank < 0) {
            frames.p95ProcessingMs = ms;
            break;
        }
    }
    return {samples, faults, frames, events: interruptions, encoding: encoder?.stats};
}
