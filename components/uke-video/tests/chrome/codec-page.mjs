// SPDX-License-Identifier: MIT
// Generate a local page that works without any server or network requests.
import {roundtrip} from './uhd-roundtrip.mjs';
process.stdout.write(`<!doctype html>
<html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'">
<title>Uke | Chrome 4K60</title>
<style>
body{font:1rem/1.5 system-ui;background:#12171e;color:#e7f1fa;max-width:56rem;margin:4vw auto;padding:1rem}
button,select{font:inherit;padding:.7rem;margin:0 .4rem .4rem 0;border:0;border-radius:.35rem}
button{background:#91d8dd;color:#142331}button:disabled{opacity:.5}
pre{white-space:pre-wrap;padding:1rem;background:#1e2934;border-radius:.35rem}
</style>
<h1>Chrome 4K60 codec test</h1>
<p>Encode a moving 3840 × 2160 ramp, then decode it. Keep this page visible.
Hardware preference alone cannot establish which engine ran. Check the video devices separately.</p>
<label>Frame rate <select id="rate"><option value="60">60 fps</option><option value="30">30 fps control</option></select></label>
<label>Frames <select id="count"><option>60</option><option>120</option><option selected>480</option><option>960</option></select></label>
<label>Rate control <select id="mode"><option value="constant">CBR</option><option value="variable">VBR</option></select></label>
<label>AVC input <select id="input"><option>I420</option><option>NV12</option></select></label>
<p>Each test requests 40 Mbit/s. HEVC uses I420P10. A rejected configuration ends the test.</p>
<button id="avc">AVC · BT.709</button><button id="pq">HEVC Main 10 · PQ</button>
<button id="cpu">AVC software control</button>
<pre id="result" aria-live="polite">Ready</pre>
<script>
const run = ${roundtrip.toString()};
for (const button of document.querySelectorAll('button')) button.addEventListener('click', async () => {
    const controls = document.querySelectorAll('button,select');
    const out = document.querySelector('#result');
    controls.forEach(c => c.disabled = true);
    out.textContent = 'Testing ' + button.textContent;
    try {
        const report = await run(button.id === 'pq' ? 'hvc1.2.4.L153.B0' : 'avc1.640034',
            Number(document.querySelector('#count').value),
            button.id === 'cpu' ? 'prefer-software' : 'prefer-hardware',
            Number(document.querySelector('#rate').value),
            document.querySelector('#mode').value,
            button.id === 'pq' ? 'I420P10' : document.querySelector('#input').value);
        out.textContent = JSON.stringify(report, null, 2);
    } finally { controls.forEach(c => c.disabled = false); }
});
</script></html>\n`);
