# Third-party DNF repositories for Uke

On Fedora Rawhide AArch64, install `thirparty-repos` from Uke Unstable to
register the Google Chrome and SolidCraft repositories.

```sh
sudo dnf install thirparty-repos
sudo dnf install google-chrome-stable solidcraft
```

Google publishes Chrome Stable, Beta, Dev and Canary in its signed ARM64
repository. Uke COPR publishes the upstream stable SolidCraft ARM64 release
in a signed repository. DNF can update both applications normally.

Other repository definitions are available individually as
`thirparty-repos-<name>`.

- `1password`, `anydesk`, `brave`, `brave-nightly`, `cursor`, `mullvad`,
  `onlyoffice`, `vivaldi`, `vscode` and `warp`
- `fedora` for the Fedora Workstation RPM Fusion NVIDIA Driver repository
  and `chatgpt` for the OpenAI desktop preview, both disabled by default
