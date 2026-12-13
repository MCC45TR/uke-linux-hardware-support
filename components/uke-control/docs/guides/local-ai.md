# Local AI through a Unix socket

Use Fedora's `llama-cpp` package and an existing local GGUF model. Start a
native Turnip Vulkan session with a context of 1,024 tokens.

```sh
uke-local-ai --vulkan "$HOME/.local/share/uke/models/qwen2.5-0.5b-instruct-q4_k_m.gguf"
```

The launcher prints the socket path on its first output line. Copy the
printed path into `socket` in a second terminal. Request `/health` until
the model is ready, then use an OpenAI-compatible chat request.

```sh
curl --noproxy '*' --unix-socket "$socket" http://localhost/health
curl --noproxy '*' --unix-socket "$socket" http://localhost/v1/chat/completions \
    -H 'Content-Type: application/json' \
    -d '{"messages":[{"role":"user","content":"Explain why the sky looks blue."}],"max_tokens":100}'
```

Choose `--cpu` to run the same API on the CPU. The socket directory is
private to your Fedora login. Press Ctrl+C in the first terminal to stop
the session.
