#!/usr/bin/env bash
# Host-only tests. Substitute the hardware preflight and llama executables.
set -euo pipefail
cd -- "$(dirname -- "$0")"
work=$(mktemp -d)
trap 'find "$work" -depth -delete' EXIT
export HOME=$work UKE_LLAMA_DIR="$work/runtime dir" UKE_MODEL="$work/model file.gguf"
mkdir -p "$UKE_LLAMA_DIR"/{bin,lib}
printf GGUF > "$UKE_MODEL"
cp qwen-htp.sh htp-smoke-test.sh "$work/"
cat > "$work/check-htp.sh" <<'STUB'
#!/usr/bin/env bash
exit "${CHECK_RC:-0}"
STUB
cat > "$UKE_LLAMA_DIR/bin/llama-cli" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ ${3:-} == --device && ${4:-} == none ]]; then
    [[ $1 == -m && $2 == "$UKE_MODEL" && $5 == -ngl && $6 == 0 && $7 == --no-op-offload ]]
    [[ -z ${ADSP_LIBRARY_PATH:-} && $LD_LIBRARY_PATH == "$UKE_LLAMA_DIR/lib" ]]
    if [[ $CASE == cpu_leak ]]; then echo "offloaded 1/29 layers to GPU" >&2; fi
    if [[ $CASE == cpu_wrong ]]; then echo Lyon; else echo Paris; fi
    exit 0
fi
[[ $GGML_HEXAGON_FA_SELECT == 1 && $GGML_HEXAGON_MM_SELECT == "${EXPECT_MM:-3}" ]]
[[ $ADSP_LIBRARY_PATH == "/usr/lib/dsp/cdsp;$UKE_LLAMA_DIR/lib" ]]
[[ $1 == -m && $2 == "$UKE_MODEL" ]]
shift 2
[[ $* == "--device HTP0 -ngl 99 -t 8 -b 256 -ub 64 -fa on"* ]]
case $CASE in
    fallback) echo "ggml-hex: failed to query HTP version (err 114) defaulting to v73" >&2; echo "ggml-hex: HTP0 new session : session-id 1 domain-id 3" >&2 ;;
    mixed) echo "load_tensors: offloaded 1/29 layers to GPU" >&2; echo "ggml-hex: HTP0 new session : session-id 1 domain-id 3" >&2 ;;
    negated) echo "Not Paris"; exit 0 ;;
    cpu) echo Paris; exit 0 ;;
    missing) ;;
    *) echo "ggml-hex: HTP0 new session : session-id 1 domain-id 3" >&2 ;;
esac
echo "load_tensors: offloaded ${LAYERS:-29/29} layers to GPU" >&2
if [[ $CASE == wrong ]]; then echo Rome; else echo Paris; fi
exit "${RUN_RC:-0}"
STUB
chmod +x "$work/check-htp.sh" "$UKE_LLAMA_DIR/bin/llama-cli"
ln -s llama-cli "$UKE_LLAMA_DIR/bin/llama-server"
export CASE=good GGML_HEXAGON_MM_SELECT=2
run="$work/htp-smoke-test.sh"
reject() {
    if "$@" >/dev/null 2>&1; then echo "Unexpected success: $*" >&2; exit 1; fi
}
"$run"
"$run" --compare-cpu
reject env CASE=cpu_wrong "$run" --compare-cpu
reject env CASE=cpu_leak "$run" --compare-cpu
reject env CASE=mixed "$run"
reject env CASE=negated "$run"
reject "$run" --unknown
"$work/qwen-htp.sh" server --port 8181 >/dev/null
reject env CASE=cpu "$run"
reject env CASE=missing "$run"
reject env CASE=wrong "$run"
reject env LAYERS=1/29 "$run"
reject env LAYERS=0/0 "$run"
reject env RUN_RC=1 "$run"
reject env CHECK_RC=1 "$run"
reject "$work/qwen-htp.sh" invalid
reject env CASE=fallback "$run"
cp run-local.sh exec-htp.sh "$work/"
cat > "$work/uke-htp" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ $1 == -- ]]; then
    shift
    if [[ $1 == /usr/bin/env ]]; then
        [[ $2 == -C && $3 == /run/uke-htp/cdsp && $4 == "LD_LIBRARY_PATH=$UKE_LLAMA_DIR/lib" ]]
        [[ $5 == GGML_HEXAGON_FA_SELECT=1 && $6 == "GGML_HEXAGON_MM_SELECT=${EXPECT_MM:-3}" ]]
        [[ $8 == --device && $9 == HTP0 && ${10} == -ngl && ${11} == 99 ]]
        [[ ${12} == -m && ${13} == "$UKE_MODEL" && $ADSP_LIBRARY_PATH == "$UKE_LLAMA_DIR/lib" ]]
        [[ -z ${DSP_LIBRARY_PATH:-} ]]
        export ADSP_LIBRARY_PATH="/usr/lib/dsp/cdsp;$UKE_LLAMA_DIR/lib"
        exec /usr/bin/env "$4" "$5" "$6" "$7" "${12}" "${13}" "$8" "$9" "${10}" "${11}" "${@:14}"
    fi
    exec "$@"
fi
exec "$HOME/qwen-htp.sh" "$@"
STUB
chmod +x "$work/uke-htp"
export PATH="$work:$PATH" UKE_HTP_MANAGED=1
touch "$UKE_LLAMA_DIR/lib/libggml-htp-v73.so"
"$run" --compare-cpu
reject env CASE=fallback "$run"
"$work/run-local.sh" -- /usr/bin/test "two words" = "two words"
reject "$work/run-local.sh" -- relative
UKE_HTP_MATH=hvx EXPECT_MM=1 DSP_LIBRARY_PATH=conflict "$work/run-local.sh" htp cli >/dev/null
reject env UKE_HTP_MATH=invalid "$work/run-local.sh" htp cli
"$work/run-local.sh" cpu cli | grep -Fxq Paris
reject "$work/run-local.sh" opencl cli
reject env UKE_LLAMA_DIR="$work/bad" ./prepare-llama.sh "$UKE_MODEL"
[[ ! -e $work/bad ]]
cat > "$UKE_LLAMA_DIR/bin/llama-cli" <<'STUB'
#!/usr/bin/env bash
set -eu
if [[ $1 == --list-devices ]]; then
    printf 'Available devices:\n  HTP0: Hexagon\n  GPUOpenCL: Adreno\n'
    exit
fi
[[ $1 == -m && $2 == "$UKE_MODEL" && $3 == --device && $4 == GPUOpenCL ]]
[[ $5 == -ngl && $6 == 99 && $7 == --port && $8 == 8181 ]]
STUB
"$work/run-local.sh" opencl server --port 8181
echo "HTP, CPU, OpenCL and alternative launcher checks passed"

# The model is opt-in. Refuse a missing or mismatched file without fetching.
reject ./prepare-model.sh --verify
reject ./prepare-model.sh
reject env UKE_MODEL="$work/missing" ./prepare-model.sh --verify
reject ./compare-htp.sh --unknown
[[ ! -e $work/missing && $(<"$UKE_MODEL") == GGUF ]]

# Check execution evidence independently of the device enumeration and answer.
cpu='load_tensors: offloaded 0/29 layers to GPU'
session='ggml-hex: HTP0 new session : session-id 0 domain-id 3 uri test handle 0x1'
full='load_tensors: offloaded 29/29 layers to GPU'
op='ggml-hex: HTP0 profile-op MUL_MAT|test|hmx-tiled nhvx 4 vtcm 1|usec 2 cycles 4 start 1 mhz 2.0'
check_run() {
    local backend=$1 profile=$2
    shift 2
    printf '%s\n' "$@" | awk -v backend="$backend" -v profile="$profile" -f check-run.awk
}
check_run cpu 0 "$cpu"
check_run htp 1 "$session" "$full" "$op"
check_run htp 1 "${session/id 3/id 100000}" "$full" "$op"
check_run htp 1 "$session" "$full" "${op/hmx/hvx}"
check_run htp 0 "$session" "$full"
reject check_run cpu 0 "$cpu" "$session"
reject check_run cpu 0 "$cpu" "$op"
reject check_run htp 1 "$session" "$full"
reject check_run htp 1 "$session" "$full" "${op/cycles 4/cycles 0}"
reject check_run htp 1 "$session" "$full" "${op/usec 2/usec 0}"
reject check_run htp 1 "$session" "$full" "${op/HTP0/HTP1}"
reject check_run htp 1 "${session/id 3/id 1}" "$full" "$op"
reject check_run htp 1 "$session" "${full/29/28}" "$op"
reject check_run htp 1 "$session" "$full" "$op" "$full"
reject check_run htp 1 "$session" "$full" "$op" 'ggml-hex: failed to query HTP version'
reject check_run htp 0 "$session" "$full" "$op"

jq -n '[{n_prompt:128,n_gen:0},{n_prompt:0,n_gen:16}] | map(. + {
    model_type:"qwen3 1.7B Q4_0",build_number:13548,n_batch:256,n_ubatch:64,n_threads:8,
    flash_attn:1,devices:"HTP0",n_gpu_layers:99,no_op_offload:0,samples_ts:[4,2,3]})' >"$work/bench"
bench() {
    jq "$1" "$work/bench" | jq -e --arg backend "${2:-htp}" -f check-bench.jq | jq -e '.pp128 == 3 and .tg16 == 3' >/dev/null
}
bench .
bench 'map(.devices="none" | .n_gpu_layers=0 | .no_op_offload=1)' cpu
reject bench . cpu
reject bench '.[1].n_threads=1'
reject bench '.[1].samples_ts=[3,3]'
reject bench '.[1].samples_ts[0]=0'
reject bench '.[1].samples_ts[0]="4"'
reject bench '.[1]=.[0]'
reject bench '.[0].devices="auto"'
reject bench '.[1].no_op_offload=1'
cost_bench() {
    jq '.[0].n_prompt=256 | .[1].n_gen=64' "$work/bench" |
        jq -e --arg backend htp --argjson cost true --argjson elapsed "$1" \
            --argjson user "$2" --argjson system "$3" -f check-bench.jq |
        jq -e '.pp256 == 3 and .tg64 == 3 and .elapsed_s == 2 and .cpu_s == 5' >/dev/null
}
cost_bench 2 4 1
reject cost_bench 2 6 -1
reject cost_bench 0 4 1
reject cost_bench 2 0 0
reject jq -e --arg backend htp --argjson cost true --argjson elapsed 2 \
    --argjson user 4 --argjson system 1 -f check-bench.jq "$work/bench"
reject ./compare-htp.sh --accuracy --cost
echo "Reference model, matrix profile and benchmark checks passed"

# Verify the OCR command offline with a stub model verifier and DocTags.
reject ./prepare-model.sh --ocr --verify
reject ./ocr-local.sh htp "$work/missing.png"
cp ocr-local.sh "$work/"
cp "$work/check-htp.sh" "$work/prepare-model.sh"
cat > "$UKE_LLAMA_DIR/bin/llama-mtmd-cli" <<'STUB'
#!/usr/bin/env bash
set -eu
[[ $* == "--device none -ngl 0 --no-op-offload --no-mmproj-offload "* ]]
printf '%s\n' "$LABEL"
STUB
chmod +x "$UKE_LLAMA_DIR/bin/llama-mtmd-cli"
export LABEL='<doctag><text><loc_1><loc_2><loc_3><loc_4>Test 47</text>'
label() { "$work/ocr-local.sh" cpu "$UKE_MODEL"; }
[[ $(label) == 'Test 47' ]]
[[ $(LABEL="$LABEL"$'\n'"$LABEL" label) == 'Test 47' ]]
[[ $(LABEL=${LABEL//text/section_header_level_1} label) == 'Test 47' ]]
reject env LABEL='<doctag></doctag>' "$work/ocr-local.sh" cpu "$UKE_MODEL"
reject env LABEL="${LABEL%</text>}" "$work/ocr-local.sh" cpu "$UKE_MODEL"
reject env LABEL="${LABEL/<loc_2>/}" "$work/ocr-local.sh" cpu "$UKE_MODEL"
reject env CHECK_RC=1 "$work/ocr-local.sh" cpu "$UKE_MODEL"
echo "Offline label extraction checks passed"
