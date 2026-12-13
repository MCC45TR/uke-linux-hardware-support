# Chromium Linux ARM64 GPU sandbox candidate

The patch targets Chromium source
`0cefb18236a23db1ebb6b2bc040fbbaf8cbe759e`. It reuses the existing
DRM broker rule for matched MSM render nodes when the Freedreno ICD is
installed. It preserves the GPU sandbox, the GPU-API blocklist, existing
card-node permissions and the ChromeOS path. It is a source candidate.
Before packaging, run the upstream Linux GPU broker unit tests and compare
the protected process, hardware WebGPU adapter, output and Chrome's
original defaults on an actual ARM64 target.
