#!/usr/bin/env bash
set -euo pipefail

destination=${1:?Provide a model output directory}
cached=${2:-}
checkpoint=https://huggingface.co/oxide-lab/whisper-base-GGUF/resolve/f4721d8552658ff921f4a572eb19f7fa5739e4cc
turkish=https://huggingface.co/pnr-svc/whisper-base-turkish-speech-v1/resolve/44f9d7ed96dd3c35187d6c086cdd4e0dd1c13faa
candle=https://raw.githubusercontent.com/huggingface/candle/8839457c70316c7e2dd31aca66b264d7b9d21e91
install -d -- "$destination"

acquire() {
    local name=$1 origin=$2
    if [[ -n $cached ]]; then
        install -m644 -- "$cached/$name" "$destination/$name"
    else
        curl -qfsSL --proto '=https' --proto-redir '=https' --connect-timeout 10 \
            --max-time 100 --max-filesize 80000000 --output "$destination/$name" "$origin"
    fi
}

for name in LICENSE config.json tokenizer.json; do
    acquire "$name" "$checkpoint/$name"
done
acquire model.gguf "$checkpoint/whisper-base-q8_0.gguf"
acquire melfilters.bytes "$candle/candle-examples/examples/whisper/melfilters.bytes"
acquire LICENSE-Apache-2.0 https://www.apache.org/licenses/LICENSE-2.0.txt

if [[ -n $cached ]]; then
    install -m644 -- "$cached/model-tr.gguf" "$destination/model-tr.gguf"
else
    work=$(mktemp -d)
    trap 'find "$work" -depth -delete' EXIT
    curl -qfsSL --proto '=https' --proto-redir '=https' --connect-timeout 10 \
        --max-time 130 --max-filesize 292000000 "$turkish/model.safetensors" -o "$work/model.safetensors"
    printf '%s  %s\n' aa8f47e103a6ba4efa617c1babe1f739486f3d465809311be74e848a36dd468b \
        "$work/model.safetensors" | sha256sum --strict --check
    cargo run --release --locked --features dictation --example quantize_whisper -- \
        "$work/model.safetensors" "$destination/model-tr.gguf"
fi

(
    cd -- "$destination"
    sha256sum --strict --check <<'SUMS'
b5d65a59060e68c4ff940e1eddfa6f94b2d68fdf58ed7f4dd57721c997e35e9d  LICENSE
a153c53883a6799b6f056b4a8d1a515c9926d03994682ba88a7616618d7da0c1  config.json
27fc476bfe7f17299480be2273fc0608e4d5a99aba2ab5dec5374b4482d1a566  tokenizer.json
7073e51db7ab02b38cc4fceeac39adc2d7a19beb98badf66aa708f4f0ac71aa9  model.gguf
7c493116ac69e16edcf5c5d7e5b25e54c3d485495cc38a8b3fe9dd837294a4c0  model-tr.gguf
cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30  LICENSE-Apache-2.0
85818f156f7e189453901a515e4726d270d307f976e161cf9403e8caab405498  melfilters.bytes
SUMS
    cat >NOTICE <<'NOTICE'
The model is the multilingual OpenAI Whisper Base checkpoint in Q8_0
GGUF form. The model, configuration and tokenizer are from the
MIT-licensed oxide-lab/whisper-base-GGUF revision
f4721d8552658ff921f4a572eb19f7fa5739e4cc.

The model for Turkish layouts is pnr-svc/whisper-base-turkish-speech-v1
revision 44f9d7ed96dd3c35187d6c086cdd4e0dd1c13faa, based on Whisper Base
and released under Apache-2.0. Uke converts its matrices to Q8_0 using
Candle. The two checkpoints use the same input features and vocabulary.

The mel filter coefficients are from the MIT/Apache-2.0 Candle example
at huggingface/candle revision 8839457c70316c7e2dd31aca66b264d7b9d21e91.
NOTICE
    chmod 0644 NOTICE
)
