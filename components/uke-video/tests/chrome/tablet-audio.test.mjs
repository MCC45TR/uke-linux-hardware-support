// SPDX-License-Identifier: MIT
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('./tablet-audio.sh', import.meta.url));
const shell = String.raw`
set -Eeuo pipefail
source "$1"
exec 3<<<"$DEFAULT_SINK" 4<<<"$SINKS" 5<<<"$INPUTS" 6<<<"$GRAPH"
cat_head() { local row; read -r -u "$1" row; printf "%s\n" "$row"; }
pactl() {
    case "$*" in
        get-default-sink) cat_head 3 ;;
        "-f json list sinks") cat_head 4 ;;
        "-f json list sink-inputs") cat_head 5 ;;
        *) exit 4 ;;
    esac
}
pw-dump() {
    [[ $* == --no-colors ]]
    cat_head 6
}
if [[ -z $PCM ]]; then
    chrome_audio_snapshot 82
else
    # Simulate two points a second apart. Never open a real ALSA file.
    exec 7<<<"$TIMES" 8<<<"$PCM"
    read() {
        if [[ $* == "-r up _" ]]; then builtin read -r -u 7 up
        else builtin read "$@"
        fi
    }
    sleep() { [[ $1 == 1 ]]; }
    uke_playback_status() {
        [[ $1 == "$DEVICE" ]]
        local block
        IFS= builtin read -r -u 8 block
        printf '%b\n' "$block"
    }
    chrome_playback_progress 82
fi
`;

function fixture() {
  const volume = { left: { value: 28000 }, right: { value: 28000 } };
  const properties = {
    'object.id': '54', 'object.serial': '106',
    'application.name': 'Google Chrome', 'application.process.binary': 'chrome',
    'application.process.id': '82', 'media.class': 'Stream/Output/Audio'
  };
  const input = { index: 174, sink: 33, corked: false, mute: false, volume, properties };
  const sink = {
    index: 33, name: 'private.name', state: 'RUNNING', mute: false,
    active_port: '[Out] HDMI1', ports: [{ name: '[Out] HDMI1', availability: 'yes' }],
    volume, properties: { 'object.id': '67', 'object.serial': '207', 'media.class': 'Audio/Sink' }
  };
  function node(source) {
    const props = structuredClone(source.properties);
    props['object.serial'] = Number(props['object.serial']);
    return { id: Number(props['object.id']), type: 'PipeWire:Interface:Node', info: { state: 'running', props } };
  }
  const link = (out, dest) => ({
    type: 'PipeWire:Interface:Link', info: {
      'output-node-id': 54, 'input-node-id': 67, state: 'active',
      'output-port-id': out, 'input-port-id': dest
    }
  });
  return {
    name: sink.name, sinks: [structuredClone(sink)], inputs: [structuredClone(input)],
    graph: [node(input), node(sink), link(104, 89), link(101, 86)]
  };
}

function verify(f, accepted = false) {
  const responses = (first, second, after) => {
    const pair = [first, second ?? first];
    return f.pcm ? pair.concat(after ? [after, after] : pair) : pair;
  };
  const result = spawnSync('bash', ['-c', shell, 'test', script], { encoding: 'utf8',
    timeout: 6000, env: {
      PATH: process.env.PATH, LC_ALL: 'C', DEFAULT_SINK: responses(f.name, f.nextDefault).join("\n"),
      GRAPH: [f.graph, f.afterGraph ?? f.graph].map(x => JSON.stringify(x)).join("\n"),
      SINKS: responses(f.sinks, f.nextSinks).map(x => JSON.stringify(x)).join("\n"),
      INPUTS: responses(f.inputs, f.nextInputs, f.afterInputs).map(x => JSON.stringify(x)).join("\n"),
      DEVICE: f.device ?? '', TIMES: f.times ?? '800.10\n801.10',
      PCM: (f.pcm ?? []).map(block => block.replaceAll('\n', '\\n')).join('\n')
    }
  });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  assert.doesNotMatch(result.stdout + result.stderr, /private[.]name|owner_pid|879[.]637903763|5001856/);
  if (!accepted) {
    assert.notEqual(result.status, 0);
    assert.equal(result.stdout, '');
    return;
  }
  assert.equal(result.status, 0, result.stderr);
  const { start, end, pcm, ...fields } = JSON.parse(result.stdout);
  assert.ok(start > 0 && end >= start && end - start <= (f.pcm ? 5 : 2));
  assert.deepEqual(fields, { stream: 106, sink: 207, links: 2, output: accepted, systemDefault: true });
  if (f.pcm) {
    assert.deepEqual(pcm, {
      seconds: 1, rate: 48000, channels: 2, hardwareFrames: 48000, applicationFrames: 48000
    });
  } else assert.equal(pcm, undefined);
}

for (const [port, output] of [['[Out] HDMI1', 'HDMI1'], ['[Out] Speaker', 'Speaker'], ['headset', 'Other']]) {
  test('accept the system-selected ' + output + ' without a saved target', () => {
    const f = fixture();
    f.sinks[0].active_port = f.sinks[0].ports[0].name = port;
    f.graph[0].info.props['target.object'] = -1;
    f.inputs[0].properties['target.object'] = '-1';
    verify(f, output);
  });
}

for (const [why, change] of Object.entries({
  'different default': f => { f.name = 'another'; },
  'duplicate default': f => { f.sinks.push(f.sinks[0]); },
  'sink index mismatch': f => { f.inputs[0].sink = 34; },
  'inactive sink': f => { f.sinks[0].state = 'IDLE'; },
  'unavailable route': f => { f.sinks[0].ports[0].availability = 'not available'; },
  'muted sink': f => { f.sinks[0].mute = true; },
  'muted stream': f => { f.inputs[0].mute = true; },
  'silent channel': f => { f.inputs[0].volume.left.value = 0; },
  'bad volume type': f => { f.sinks[0].volume.right.value = '0'; },
  'corked': f => { f.inputs[0].corked = true; },
  'ambiguous streams': f => { f.inputs.push(f.inputs[0]); },
  'unrelated process': f => { f.inputs[0].properties['application.process.id'] = '81'; },
  'pinned stream': f => { f.inputs[0].properties['target.object'] = '207'; },
  'pinned node': f => { f.graph[0].info.props['target.object'] = 'private.name'; },
  'reused sink id': f => { f.graph[1].info.props['object.serial'] = 208; },
  'reused stream id': f => { f.graph[0].info.props['object.serial'] = 107; },
  'other graph process': f => { f.graph[0].info.props['application.process.id'] = '88'; },
  'paused stream node': f => { f.graph[0].info.state = 'idle'; },
  'not a sink': f => { f.graph[1].info.props['media.class'] = 'Audio/Source'; },
  'one link': f => { f.graph.pop(); },
  'different output': f => { f.graph[2].info['input-node-id'] = 68; },
  'inactive link': f => { f.graph[2].info.state = 'paused'; },
  'same source port': f => { f.graph[2].info['output-port-id'] = 101; },
  'same destination port': f => { f.graph[2].info['input-port-id'] = 86; },
  'missing port': f => { delete f.graph[2].info['input-port-id']; }
})) test('reject ' + why, () => { const f = fixture(); change(f); verify(f); });

test('reject a default switch during capture', () => {
  const f = fixture();
  f.nextDefault = 'another';
  verify(f);
});

test('reject replacement of the sink during capture', () => {
  const f = fixture();
  f.nextSinks = structuredClone(f.sinks);
  f.nextSinks[0].properties['object.serial'] = '255';
  verify(f);
});

test('reject a move of the stream during capture', () => {
  const f = fixture();
  f.nextInputs = structuredClone(f.inputs);
  f.nextInputs[0].sink++;
  verify(f);
});

function pcmFixture(output = 'HDMI1') {
  const f = fixture();
  f.device = output === 'HDMI1' ? '0' : '1';
  f.sinks[0].active_port = f.sinks[0].ports[0].name = '[Out] ' + output;
  Object.assign(f.graph[1].info.props, {
    'node.name': 'alsa_output.platform-sound-uke.HiFi__' + output + '__sink',
    'alsa.card': '0', 'alsa.device': f.device
  });
  f.pcm = [0, 48000].map(n => [
    'channels: 2', 'rate: 48000 (48000/1)', 'period_size: 1024', 'buffer_size: 4096',
    'state: RUNNING', 'owner_pid   : 9825', 'trigger_time: 879.637903763',
    '-----', 'hw_ptr      : ' + (5000000 + n), 'appl_ptr    : ' + (5001856 + n),
    'xrun_counter: 2'
  ].join('\n'));
  return f;
}

test('check HDMI1 playback progress with no XRUN counter in this kernel', () => {
  const f = pcmFixture();
  f.pcm = f.pcm.map(x => x.replace('xrun_counter: 2', ''));
  verify(f, 'HDMI1');
});

test('check speaker progress with the optional XRUN counter', () => {
  verify(pcmFixture('Speaker'), 'Speaker');
});

test('reject a new Chrome stream even if the same playback clock keeps running', () => {
  const f = pcmFixture();
  f.afterInputs = structuredClone(f.inputs);
  f.afterGraph = structuredClone(f.graph);
  f.afterInputs[0].properties['object.serial'] = '108';
  f.afterGraph[0].info.props['object.serial'] = 108;
  verify(f);
});

for (const [field, value] of [
  ['node.name', 'different'], ['alsa.card', '1'], ['alsa.device', '1']
]) test('reject unverified playback mapping for ' + field, () => {
  const f = pcmFixture();
  f.graph[1].info.props[field] = value;
  verify(f);
});

for (const [why, from, to] of [
  ['XRUN', 'RUNNING', 'XRUN'], ['suspend', 'RUNNING', 'SUSPENDED'],
  ['owner change', '9825', '9826'], ['restart', '879.', '880.'],
  ['different rate', '48000 (', '24000 ('], ['missing period', 'period_size:', 'other:'],
  ['short buffer', '4096', '512'], ['missing pointer', 'hw_ptr', 'other'],
  ['duplicate pointer', '-----', 'hw_ptr: 10'], ['invalid pointer', '5049856', '-1'],
  ['stopped clock', '5048000', '5000000'], ['stall', '5048000', '5031200'],
  ['stopped application', '5049856', '5001856'], ['impossible queue', '5049856', '5700100'],
  ['new XRUN', 'xrun_counter: 2', 'xrun_counter: 3']
]) test('reject PCM ' + why, () => {
  const f = pcmFixture();
  f.pcm[1] = f.pcm[1].replace(from, to);
  verify(f);
});

for (const elapsed of [0.6, 0.9, 2.2]) test('reject clock mismatch at ' + elapsed + ' s', () => {
  const f = pcmFixture();
  f.times = '800.10\n' + (800.10 + elapsed);
  verify(f);
});
