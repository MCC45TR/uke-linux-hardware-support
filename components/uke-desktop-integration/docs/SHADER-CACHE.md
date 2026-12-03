# Mesa shader cache profiles

Install `uke-shader-cache` to opt individual applications into a persistent,
independent Mesa cache. Use the same native profile name across launches.

```sh
uke-shader-cache native blender -- blender
uke-shader-cache --size-mib 256 flatpak org.blender.Blender --
uke-shader-cache --stats native blender -- blender
uke-shader-cache --bypass native blender -- blender
```

The default cache budget passed to Mesa is 128 MiB. `--size-mib` accepts 1 to
1024 MiB. Mesa manages its own cache entries and eviction, including shader
compatibility across driver updates. Different driver architectures can use
separate caches. Mesa metadata adds some overhead, and applications can manage
their own additional cache files. `--stats` prints Mesa's shader cache hit and
miss counts when the selected driver supports them.

Native profiles use `$XDG_CACHE_HOME/uke-shader-cache/<profile>` and otherwise
`$HOME/.cache/uke-shader-cache/<profile>`. Flatpak apps use
`$HOME/.var/app/<app-id>/cache/uke-shader-cache` through their existing cache
permissions. The launcher applies Mesa settings to the selected process tree
and uses Mesa's budget-aware database backend. If the profile directory cannot
be prepared, the application launches with Mesa's cache disabled.

Use `--bypass` to diagnose cache behavior without writing to the profile. Launch
the application directly to resume its usual Mesa settings.

## Flatpak branches

When an application has multiple installed branches, select one explicitly to
keep a warm shader cache for each. The launcher resolves the installed Flatpak
ref and uses `$HOME/.var/app/<app-id>/cache/uke-shader-cache.<arch>/<branch>`.
Each explicit branch uses its own directory. A launch without `--branch` uses
the application's usual Uke cache profile.

```sh
uke-shader-cache --branch stable flatpak org.blender.Blender --
uke-shader-cache --branch beta shortcut flatpak org.blender.Blender --
```

The branch must already be installed. Shortcuts include the branch in their
menu label and select that branch whenever launched.

## Cache generations

Use `--generation LABEL` to keep a separate cache for a graphics stack version
or a test run. A generation is created under `generations/<label>` in the chosen
native, Flatpak or Flatpak branch profile. Each generation receives the
specified Mesa cache budget.

```sh
uke-shader-cache --generation auto native blender -- blender
uke-shader-cache --generation auto shortcut native blender -- /usr/bin/blender
uke-shader-cache --branch beta --generation mesa-26.3.1 flatpak org.blender.Blender --
```

For native apps, `auto` selects a generation using installed Mesa package
identities. It includes Fedora's `mesa-dri-drivers`, `mesa-vulkan-drivers` and
`mesa-libgallium` packages and the Uke tablet's `uke-mesa` package. The key uses
architecture, epoch, version and release. A native shortcut with
`auto` checks the current RPMs at each launch. Returning to the same set of RPMs
selects the earlier cache. Use an explicit label for Flatpak and for native
drivers supplied outside those RPMs.

Existing profiles and older generations remain available. Their storage adds
up across generations. Launch without `--generation` to use the original
profile, or choose an earlier label to reuse its cache.

## Applications menu

Create a separate menu entry to reuse the selected cache profile on desktop
launches. Use the absolute executable path for a native application or the ID
of an installed Flatpak.

```sh
uke-shader-cache --size-mib 256 shortcut native blender -- /usr/bin/blender
uke-shader-cache --size-mib 256 shortcut flatpak org.blender.Blender --
```

Choose the entry with `Mesa cache` and the selected branch or generation in its
name. The command prints the path to the new per-user `.desktop` file. If a shortcut
already occupies that path, creation fails. To remove the shortcut or change
its launch options, remove the generated `.desktop` file using your desktop's
menu editor. The cache is created when you first launch the application.

For applications that reuse an existing process, close that process before
starting the menu entry so the new process receives the Mesa settings.

[Mesa cache options](https://docs.mesa3d.org/envvars.html#mesa-shader-cache-dir) ·
[Flatpak app data directories](https://docs.flatpak.org/en/latest/flatpak-command-reference.html#flatpak-run) ·
[Desktop Entry Specification](https://specifications.freedesktop.org/desktop-entry/latest-single/)
