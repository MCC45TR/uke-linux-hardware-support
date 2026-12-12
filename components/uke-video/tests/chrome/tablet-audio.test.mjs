// SPDX-License-Identifier: MIT
import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

const script = fileURLToPath(new URL('./tablet-audio.sh', import.meta.url));
const shell = String.raw`
set -Eeuo pipefail
source "$1"
exec 3<<<"$DEFAULT_SINK" 4<<<"$SINKS" 5<<<"$INPUTS"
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
    echo "$GRAPH"
}
chrome_audio_snapshot 82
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
  const result = spawnSync('bash', ['-c', shell, 'test', script], { encoding: 'utf8',
    timeout: 6000, env: {
      PATH: process.env.PATH, LC_ALL: 'C', DEFAULT_SINK: [f.name, f.nextDefault ?? f.name].join("\n"),
      GRAPH: JSON.stringify(f.graph), SINKS: [f.sinks, f.nextSinks ?? f.sinks].map(x => JSON.stringify(x)).join("\n"),
      INPUTS: [f.inputs, f.nextInputs ?? f.inputs].map(x => JSON.stringify(x)).join("\n")
    }
  });
  assert.ifError(result.error);
  assert.equal(result.signal, null);
  assert.doesNotMatch(result.stdout + result.stderr, /private[.]name/);
  if (!accepted) {
    assert.notEqual(result.status, 0);
    assert.equal(result.stdout, '');
    return;
  }
  assert.equal(result.status, 0, result.stderr);
  const { start, end, ...fields } = JSON.parse(result.stdout);
  assert.ok(start > 0 && end >= start && end - start <= 2);
  assert.deepEqual(fields, { stream: 106, sink: 207, links: 2, output: accepted, systemDefault: true });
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
