# Uke Mesa packaging

The [Mesa workflow](../../../.github/workflows/mesa-rawhide.yml) follows Fedora
Rawhide AArch64. It verifies the Fedora source RPM and uses the Uke source
adapter pinned in [support-commit](support-commit) to prepare Mesa. Only the
combined source RPM is submitted to `mcc45tr/uke-linux-dev`. The build
produces `uke-mesa` and its matching development packages.

## Combined runtime

The packaging scripts use the signed source from [COPR build 11473169](https://copr.fedorainfracloud.org/coprs/build/11473169/)
for the combined package layout, Freedreno P030 patch and TP10 color tests.
The five recipe files were extracted after signature verification. Each build
checks their SHA-256 digests against the local manifest. The Fedora adapter
supplies the current Mesa sources, compiler dependencies and build flags.
The combined recipe covers Mesa 26.3.x on Fedora 46. A new series requires
review of the runtime dependencies, file list and graphics patches.

## LLVM 22 built-ins

The runtime replaces Fedora's `libclc22-spirv` with Uke's signed SPIR-V
built-ins from [references](references/). Fedora's `libclc22` requires
the exact epoch, version and release of the matching subpackage. Both
packages must come from the same source build and the SPIR-V file list
must match [the reviewed inventory](scripts/libclc22-spirv.files).
Only 22.1.8-4.fc46 and 22.1.8-6.fc46 are approved. Review changes to the
compiler and built-ins before extending the list in [libclc22.sh](scripts/libclc22.sh).

The workflow records the Fedora source, `runtime_id` and `libclc22_evr`
in [state.json](state.json). A change to either input triggers a new release.
An active build defers the next submission. Use the manual retry option
after resolving a failed or canceled build.

Run `bash tests/libclc22.sh` from this directory to check dependency
metadata and rejection of unsupported package combinations offline.
