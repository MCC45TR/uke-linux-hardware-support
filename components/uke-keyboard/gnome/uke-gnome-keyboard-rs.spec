%global debug_package %{nil}
%global uuid uke-keyboard@senemos.org
%global extdir %{_datadir}/gnome-shell/extensions/%{uuid}
Name:           uke-gnome-keyboard-rs
Version:        1.1.0
Release:        1%{?dist}
Summary:        Uke on-screen keyboard for GNOME Wayland
License:        MIT AND Apache-2.0 AND (Apache-2.0 OR MIT) AND Unicode-3.0 AND Zlib
Source0:        %{name}-%{version}.tar.gz
Source1:        %{name}-%{version}-vendor.tar.gz
Source2:        %{name}-dictation-model.tar.gz
BuildRequires:  cargo rust gcc gcc-c++ binutils lld
BuildRequires:  pkgconfig(dbus-1) pkgconfig(libudev) pkgconfig(libpulse-simple)
BuildRequires:  gjs gtk4 libadwaita gnome-shell >= 51
BuildRequires:  dbus-daemon glib2 desktop-file-utils hunspell hunspell-en-US sox diffutils
BuildRequires:  google-noto-sans-fonts
Requires:       gtk4 libadwaita >= 1.6
Requires:       gjs glib2 gnome-shell >= 51
Requires:       gnome-shell < 52
Requires:       adwaita-icon-theme
Recommends:     hunspell-tr
Recommends:     hunspell-en-US
Recommends:     hunspell-ru

%description
An on-screen keyboard with a GTK 4 and libadwaita panel, local prediction,
touchpad and offline dictation. Enable Uke Keyboard in GNOME Extensions.

%prep
%setup -q
tar -xzf %{SOURCE1}
tar -xzf %{SOURCE2}
mkdir -p .cargo
cat >.cargo/config.toml <<'CARGO'
[source.crates-io]
replace-with = "vendor"
[source.vendor]
directory = "vendor"
CARGO
grep -Fx 'version = "%{version}"' gnome/Cargo.toml
grep -F '"version-name": "%{version}"' gnome/extension/metadata.json
if grep -Ei '^name = "(qt|cxx-qt|uke-kwin)' gnome/Cargo.lock; then exit 1; fi

%build
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Clink-arg=-fuse-ld=lld"
export UKE_DICTATION_MODEL_DIR=%{_datadir}/%{name}/dictation
cd gnome
cargo build -j2 --release --frozen --features dictation --bins
glib-compile-schemas --strict extension/schemas

%install
cp -p dictation/LICENSE dictation/MODEL-LICENSE
install -Dpm0755 gnome/target/release/%{name} %{buildroot}%{_bindir}/%{name}
install -Dpm0755 gnome/target/release/uke-gnome-dictation %{buildroot}%{_libexecdir}/uke-gnome-dictation
for file in config.json tokenizer.json model.gguf model-tr.gguf melfilters.bytes; do
    install -Dpm0644 "dictation/$file" "%{buildroot}%{_datadir}/%{name}/dictation/$file"
done
install -d %{buildroot}%{extdir}/schemas
install -pm0644 gnome/extension/{*.js,metadata.json} %{buildroot}%{extdir}/
install -pm0644 gnome/extension/schemas/{*.xml,gschemas.compiled} %{buildroot}%{extdir}/schemas/
desktop-file-install --dir=%{buildroot}%{_datadir}/applications gnome/org.senemos.Uke.Keyboard.desktop

%check
export RUSTFLAGS="${RUSTFLAGS:+$RUSTFLAGS }-Clink-arg=-fuse-ld=lld"
export GSETTINGS_BACKEND=memory GTK_A11Y=none GSK_RENDERER=cairo
test "$(%{buildroot}%{_bindir}/%{name} --version)" = "%{name} %{version}"
if readelf -d %{buildroot}%{_bindir}/%{name} %{buildroot}%{_libexecdir}/uke-gnome-dictation | grep -Ei 'lib(Qt|KF|kwin)'; then exit 1; fi
cd gnome
cargo test --release --frozen --bin %{name}
dbus-run-session -- cargo test --release --frozen --bin %{name} -- --ignored --test-threads=1
gjs -m tests/schema.js | cmp - extension/schemas/org.senemos.Uke.Keyboard.gschema.xml
gjs -m tests/layout.js
bash tests/renderer.sh %{buildroot}%{extdir}/app.js
cd ..
bash packaging/verify-dictation.sh %{buildroot}%{_libexecdir}/uke-gnome-dictation dictation

%files
%doc gnome/README.md
%license LICENSE dictation/LICENSE-Apache-2.0 dictation/NOTICE
%license dictation/MODEL-LICENSE
%{_bindir}/%{name}
%{_libexecdir}/uke-gnome-dictation
%{_datadir}/%{name}/
%{extdir}/
%{_datadir}/applications/org.senemos.Uke.Keyboard.desktop

%changelog
* Sat Dec 26 2026 Uke Linux <mcc45tr@users.noreply.github.com> - 1.1.0-1
- Add desktop key assignments, touchpad options and clipboard images.
- Restore dock geometry after the desktop layout.

* Sat Dec 26 2026 Uke Linux <mcc45tr@users.noreply.github.com> - 1.0.0-1
- Add the GTK 4 panel and GNOME Shell Wayland integration.
