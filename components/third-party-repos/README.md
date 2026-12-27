# Third-party DNF repositories for Uke

On Fedora Rawhide AArch64, install `thirparty-repos` from Uke to
register the Google Chrome and SolidCraft repositories.

```sh
sudo dnf install thirparty-repos
sudo dnf install google-chrome-stable solidcraft
```

Google publishes Chrome Stable, Beta, Dev and Canary in its signed ARM64
repository. The SolidCraft entry uses Uke Stable and includes only
`solidcraft`. DNF checks package signatures using the Stable public key
supplied with `thirparty-repos`.

## 2.0.1

SolidCraft updates now come from the main Stable repository. If you have
edited `uke-solidcraft.repo`, DNF preserves your settings. Review the
repository address and local key path in the `.rpmnew` file before
updating your configuration.

## Optional repositories

Other repository definitions are available individually as
`thirparty-repos-<name>`.

- `1password`, `anydesk`, `brave`, `brave-nightly`, `cursor`, `mullvad`,
  `onlyoffice`, `vivaldi`, `vscode` and `warp`
- `fedora` for the Fedora Workstation RPM Fusion NVIDIA Driver repository
  and `chatgpt` for the OpenAI desktop preview, both disabled by default
