# Vulkan in Fedora FEX

On an Adreno tablet with Fedora FEX and a Fedora x86-64 guest root containing
Turnip, select the guest Vulkan driver for a Wayland application.

```sh
uke-fex-vulkan -- /usr/bin/application
```

The launcher uses the selected FEX root and the application's existing Wayland
connection. The application path is inside that guest root. The profile
selects the guest Turnip ICD and disables the Vulkan, Wayland and DRM thunks
for this launch. Running the application through FEX directly uses its normal
profile. This command supports x86-64 Wayland Vulkan applications with a
compatible guest driver.

## Windows Direct3D 11 applications

Use Fedora Wine 11 in the x86-64 guest root selected by FEX and a dedicated,
initialized Wine prefix under your home directory. The prefix parent and the
application must be visible at the same paths inside the guest.

To prepare a new prefix, extract an [official DXVK release](https://github.com/doitsujin/dxvk/releases)
and pass its `x64` directory. Run both commands from a Wayland session.

```sh
uke-fex-vulkan --wine-prepare "$HOME/.wine-myapp" "$HOME/Downloads/dxvk/x64"
DXVK_HUD=devinfo,fps uke-fex-vulkan --wine-d3d11 "$HOME/.wine-myapp" -- \
    "$HOME/myapp/application.exe"
```

Preparation initializes the prefix with guest Wine and copies the x86-64
`d3d11.dll` and `dxgi.dll` into its `drive_c/windows/system32`. It publishes the
completed prefix at a new path under a writable, user-owned parent. If that path
already exists or Wine initialization fails, the command preserves existing data.

For a prefix you already initialized, copy `x64/d3d11.dll` and `x64/dxgi.dll`
from the same official DXVK release
into the Windows application's directory or the dedicated prefix's
`drive_c/windows/system32`. The profile selects native Windows DLLs.

This launch uses Wine's Wayland driver and selects the native D3D11 and
DXGI libraries. The optional HUD shows the Vulkan device and frame rate.
Wine writes its normal application data to the specified prefix.
