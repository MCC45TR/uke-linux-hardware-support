# Local AI through a Unix socket

Use Fedora's `llama-cpp` package and an existing local GGUF model. Start a
native Turnip Vulkan session with a context of 1,024 tokens.

```sh
uke-local-ai --vulkan "$HOME/.local/share/uke/models/qwen2.5-0.5b-instruct-q4_k_m.gguf"
```

Choose `--cpu` to run the same API on the CPU. The launcher prints the socket
path on its first output line. Press Ctrl+C to stop the server.

In a second terminal, set `socket` to the path printed by the launcher. Once
the model is ready, submit a local prompt from standard input.

```sh
printf '%s\n' 'Explain why the sky looks blue.' | uke-local-ai chat "$socket"
uke-local-ai chat "$socket" --max-tokens 64 < prompt.txt
```

To type a prompt at the terminal, run `uke-local-ai chat "$socket"` and finish
the input with Ctrl+D. Each request is independent. It reads up to 8 KiB
of prompt text, requests 100 output tokens by default and prints the reply to
standard output. Set `--max-tokens` to any whole number from 1 to 256. Keep
prompts short enough for the 1,024-token server context.

The client connects only to the current login's private launcher socket. The
command uses standard input and output for conversation text, and creates no
transcript file.

For direct API clients, the existing socket also serves the health and chat
endpoints.

```sh
curl -q --noproxy '*' --unix-socket "$socket" http://localhost/health
curl -q --noproxy '*' --unix-socket "$socket" http://localhost/v1/chat/completions \
    -H 'Content-Type: application/json' \
    -d '{"messages":[{"role":"user","content":"Explain why the sky looks blue."}],"max_tokens":100}'
```
