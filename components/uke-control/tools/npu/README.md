# Hexagon HTP on Uke

## Prepare the official runtime

From a regular Fedora ARM64 desktop session, install into a new user-owned
directory with `./prepare-llama.sh`. For offline use, pass the published
`llama-b13548-bin-linux-arm64-snapdragon.tar.gz` as its only argument.
Preparation verifies the pinned SHA-256 before extraction, checks ELF
targets with coreutils and refuses to replace an existing directory. The
default is `~/npu-runtime/llama-b13548`. No model or firmware is bundled.
Use a local, compatible GGUF file and the Fedora FastRPC and OpenCL loader
libraries. GPU use also requires a working OpenCL implementation.

```sh
export UKE_MODEL="$HOME/Models/Qwen3-1.7B-Q4_0.gguf"
./run-local.sh cpu cli
./run-local.sh opencl cli
./run-local.sh htp cli -c 2048
./run-local.sh htp server --host 127.0.0.1 --port 8080
UKE_HTP_MANAGED=1 ./htp-smoke-test.sh --compare-cpu
```

The CPU and OpenCL routes do not request CDSP startup. OpenCL requires
an enumerated device. The HTP route uses the packaged `uke-htp` launcher
and its verified demand-start service. A list containing HTP0 can result
from a failed capability query. The managed smoke test rejects that case
and requires session creation, layer offload and the expected answer.

For another FastRPC client, use `./run-local.sh -- /absolute/path/to/client`
with its own arguments and any application-specific DSP library paths in
`ADSP_LIBRARY_PATH`. This route needs no llama.cpp runtime or model. It
preserves the application's libraries and relies on the same active-seat
access to `/dev/fastrpc-cdsp` and `/dev/dma_heap/system`. Applications
need their own compatible Hexagon backend. No automatic partitioning of
a model across CPU, GPU and CDSP is implied. Close file and buffer
descriptors when finished so the shared DSP can idle between requests.

The standalone scripts below run an existing Snapdragon build of llama.cpp on the
POCO Pad X1 or Xiaomi Pad 7. They do not install firmware or change permissions,
modules or remote processor state. Run them from this directory as the user
who will run inference.

For the packaged Uke Control launcher, run `uke-htp --check` from the active
local desktop session. It can start the CDSP and prepare a verified shell
under `/run/uke-htp`. With Fedora FastRPC 1.0.10 the shell lookup uses the
working directory. The managed scripts run the child in `/run/uke-htp/cdsp`.
Use absolute paths for additional inputs and outputs. With just the packaged
launcher and the prepared model, start a local session with

```sh
uke-htp --check && (cd /run/uke-htp/cdsp && uke-htp cli -c 2048)
```

The standalone scripts use the system shell
under `/usr/lib/dsp/cdsp` and require an already running CDSP.

## Standalone script prerequisites

- A running Uke CDSP with the non-secure FastRPC node and system DMA heap
  accessible to your account. If preflight fails, check the installed kernel,
  matching firmware and session permissions. Do not grant global access to
  FastRPC devices.
- The matching FastRPC shell at `/usr/lib/dsp/cdsp/fastrpc_shell_unsigned_3`.
  Use a shell from the same stock firmware build as the CDSP. File presence
  alone cannot establish this match. If the origin is unknown, stop here.
- [llama.cpp b13548](https://github.com/ggml-org/llama.cpp/releases/tag/b13548)
  with the v73 Hexagon backend, its executables under `bin/`, libraries under
  `lib/`, and a local Qwen3 1.7B Q4_0 model.

```sh
export UKE_LLAMA_DIR="$HOME/npu-runtime/llama-b13548"
export UKE_MODEL="$HOME/Models/Qwen3-1.7B-Q4_0.gguf"
./check-htp.sh
./htp-smoke-test.sh
./qwen-htp.sh cli
./qwen-htp.sh server --host 127.0.0.1 --port 8080
```

The launcher uses a semicolon between the CDSP and runtime search paths.
It selects HTP0 with 99 offload layers, eight CPU threads, batch 256,
microbatch 64, flash attention on HVX (`FA_SELECT=1`) and automatic matrix
kernel selection (`MM_SELECT=3`). Additional llama.cpp arguments may change
these defaults.

The smoke test checks the b13548 session log, full layer offload and a sample
answer. It cannot establish numerical accuracy, throughput or absence of
CPU work. Use `./htp-smoke-test.sh --compare-cpu` to run the same prompt and
model a second time with device offload disabled. Both answers must contain
the expected word on a line of its own. Check accuracy separately for a new
runtime, model or firmware combination. Run `./test-htp.sh` on a development
host for hardware-independent launcher tests.

Adapted from [saksham-991’s launcher](https://github.com/MCC45TR/uke-linux/pull/26)
and [saksham-991's Xiaomi Pad 7 report](https://github.com/MCC45TR/uke-linux/issues/24).

## Compare CPU and HTP execution

Run `./prepare-model.sh` to download the optional
[Qwen3 1.7B Q4_0 reference model](https://huggingface.co/unsloth/Qwen3-1.7B-GGUF/blob/d7f544eead698dbd1f15126ef60b45a1e1933222/Qwen3-1.7B-Q4_0.gguf).
It uses 1,056,782,912 bytes and the download requires 4 GiB of additional
free space. The script checks the file size and SHA-256 and leaves existing
files in place. Use `./prepare-model.sh --verify` for offline verification.

With the pinned runtime prepared, run `./compare-htp.sh` from the active
desktop session. This requires Bash, jq, awk and coreutils. Use
`./compare-htp.sh --cpu-only` to run the reference without starting CDSP.
Both modes use the existing local model. Neither downloads data.

Each backend must return two exact greedy completions. The HTP run requires
a CDSP session, all 29 layers assigned to the device and timed HVX or HMX
matrix operations. The benchmark runs separately with profiling off. It
reports median tokens per second over three samples for a 128-token prompt
and 16 generated tokens. Ratios divide HTP throughput by CPU throughput.
A ratio below one means the CPU was faster in that phase. Operation counts
do not establish sustained utilization, energy savings, numerical parity
for other inputs or support for other models.

Use `./compare-htp.sh --cost` for a 256-token prompt and 64 generated
tokens. Use `--cpu-only --cost` for a local baseline. The reported
`cpu_s` is combined user and system CPU time across the timed benchmark
and its child processes. The elapsed time includes startup, warmup,
three samples per phase and teardown. The two correctness checks run
outside that interval. The wall ratio divides CPU elapsed time by HTP
elapsed time. A negative `cpu_time_saved_pct` means HTP used more host
CPU time. These figures exclude work done by separate services and
cannot determine DSP occupancy or battery consumption.

Use `UKE_HTP_MATH=auto` (default) for automatic matrix selection or
`UKE_HTP_MATH=hvx` to request HVX. Keep the same setting across runs.
`./compare-htp.sh --accuracy` generates temporary CPU logits on the device,
then evaluates HTP against them for two short English and Turkish text chunks.
Allow 256 MiB of temporary space. The regression limits for this fixture are
at least 95% top-token agreement and mean KL divergence at most 0.025.
These limits apply only to this pinned test.

## Read a short label locally

Prepare the optional [Granite Docling 258M Q8_0 model and projector](https://huggingface.co/ggml-org/Granite-Docling-258M-GGUF/tree/684c1800c5fbd614e29b4d1a82177e6c122af1f3)
once. The two files total 281,687,936 bytes in `~/Models`. Set an absolute
`UKE_OCR_DIR` to use a different directory.

```sh
./prepare-model.sh --ocr
./ocr-local.sh cpu label.png
./ocr-local.sh htp label.png
```

Use a local image with one short printed line. Both routes use the CPU for
vision. The HTP route assigns the language model to HTP0 with HVX. It
returns the first complete heading or text element and ignores repetitions.
This is experimental. Check the result against the original label. It can
misread text and will omit additional lines. Images remain local.
