%global debug_package %{nil}
%global _build_id_links none
Name: uke-mesa
Version: 26.3.1
Release: 4.fc46
Summary: Mesa runtime for Uke
License: MIT AND BSD-3-Clause AND SGI-B-2.0 AND (Apache-2.0 WITH LLVM-exception)
ExclusiveArch: aarch64
AutoReqProv: no
BuildRequires: rpm cpio coreutils bash
Requires: (ocl-icd(aarch-64) or OpenCL-ICD-Loader(aarch-64))
Requires: (uke-mesa-dri-drivers(aarch-64) = 26.3.1-1.fc46 if uke-mesa-dri-drivers(aarch-64))
Requires: glibc >= 2.44.9000-7
Requires: (gstreamer1-plugins-bad-free >= 1.28.9-1.fc46.1.uke if gstreamer1-plugins-bad-free)
Requires: ld-linux-aarch64.so.1()(64bit)
Requires: ld-linux-aarch64.so.1(GLIBC_2.17)(64bit)
Requires: libLLVM.so.23.1()(64bit)
Requires: libLLVM.so.23.1(LLVM_23.1)(64bit)
Requires: libLLVMSPIRVLib.so.23.1()(64bit)
Requires: libSPIRV-Tools-link.so()(64bit)
Requires: libSPIRV-Tools-opt.so()(64bit)
Requires: libSPIRV-Tools.so()(64bit)
Requires: libX11-xcb.so.1()(64bit)
Requires: libX11.so.6()(64bit)
Requires: libXext.so.6()(64bit)
Requires: libXxf86vm.so.1()(64bit)
Requires: libc.so.6()(64bit)
Requires: libc.so.6(GLIBC_2.17)(64bit)
Requires: libc.so.6(GLIBC_2.18)(64bit)
Requires: libc.so.6(GLIBC_2.25)(64bit)
Requires: libc.so.6(GLIBC_2.26)(64bit)
Requires: libc.so.6(GLIBC_2.27)(64bit)
Requires: libc.so.6(GLIBC_2.28)(64bit)
Requires: libc.so.6(GLIBC_2.29)(64bit)
Requires: libc.so.6(GLIBC_2.30)(64bit)
Requires: libc.so.6(GLIBC_2.32)(64bit)
Requires: libc.so.6(GLIBC_2.33)(64bit)
Requires: libc.so.6(GLIBC_2.34)(64bit)
Requires: libc.so.6(GLIBC_2.38)(64bit)
Requires: libc.so.6(GLIBC_2.39)(64bit)
Requires: libc.so.6(GLIBC_2.45)(64bit)
Requires: libc.so.6(GLIBC_ABI_DT_RELR)(64bit)
Requires: libclang-cpp.so.23.1()(64bit)
Requires: libclang-cpp.so.23.1(LLVM_23.1)(64bit)
Requires: libclc22(aarch-64)
Requires: libdisplay-info.so.3()(64bit)
Requires: libdrm.so.2()(64bit)
Requires: libdrm_amdgpu.so.1()(64bit)
Requires: libelf.so.1()(64bit)
Requires: libelf.so.1(ELFUTILS_1.0)(64bit)
Requires: libelf.so.1(ELFUTILS_1.5)(64bit)
Requires: libexpat.so.1()(64bit)
Requires: libexpat.so.1(LIBEXPAT_1.0.0)(64bit)
Requires: libgallium-26.3.1.so()(64bit)
Requires: libgallium-26.3.1.so(libgallium-26.3.1.so)(64bit)
Requires: libgbm.so.1()(64bit)
Requires: libgcc_s.so.1()(64bit)
Requires: libgcc_s.so.1(GCC_3.0)(64bit)
Requires: libgcc_s.so.1(GCC_3.3)(64bit)
Requires: libgcc_s.so.1(GCC_3.3.1)(64bit)
Requires: libgcc_s.so.1(GCC_4.2.0)(64bit)
Requires: libglvnd-egl(aarch-64) >= 1:1.3.2
Requires: libglvnd-glx(aarch-64) >= 1:1.3.2
Requires: libm.so.6()(64bit)
Requires: libm.so.6(GLIBC_2.17)(64bit)
Requires: libm.so.6(GLIBC_2.27)(64bit)
Requires: libm.so.6(GLIBC_2.29)(64bit)
Requires: libm.so.6(GLIBC_2.43)(64bit)
Requires: libsensors.so.4()(64bit)
Requires: libstdc++.so.6()(64bit)
Requires: libstdc++.so.6(CXXABI_1.3)(64bit)
Requires: libstdc++.so.6(CXXABI_1.3.7)(64bit)
Requires: libstdc++.so.6(CXXABI_1.3.8)(64bit)
Requires: libstdc++.so.6(CXXABI_1.3.9)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.11)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.14)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.15)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.18)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.19)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.20)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.21)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.26)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.28)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.29)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.30)(64bit)
Requires: libstdc++.so.6(GLIBCXX_3.4.9)(64bit)
Requires: libudev.so.1()(64bit)
Requires: libudev.so.1(LIBUDEV_183)(64bit)
Requires: libwayland-client.so.0()(64bit)
Requires: libxcb-dri3.so.0()(64bit)
Requires: libxcb-glx.so.0()(64bit)
Requires: libxcb-present.so.0()(64bit)
Requires: libxcb-randr.so.0()(64bit)
Requires: libxcb-shm.so.0()(64bit)
Requires: libxcb-sync.so.1()(64bit)
Requires: libxcb-xfixes.so.0()(64bit)
Requires: libxcb.so.1()(64bit)
Requires: libxshmfence.so.1()(64bit)
Requires: libz.so.1()(64bit)
Requires: libz.so.1(ZLIB_1.2.3.3)(64bit)
Requires: libzstd.so.1()(64bit)
Requires: opencl-filesystem
Requires: rtld(GNU_HASH)
Requires: uke-mesa-dri-drivers(aarch-64) = 26.3.1-1.fc46
Requires: uke-mesa-filesystem(aarch-64) = 26.3.1-1.fc46
Requires: uke-mesa-libgbm(aarch-64) = 26.3.1-1.fc46
Requires: vulkan(aarch-64)
Provides: libEGL_mesa.so.0()(64bit)
Provides: libGLX_mesa.so.0()(64bit)
Provides: libRusticlOpenCL.so.1()(64bit)
Provides: libVkLayer_MESA_device_select.so()(64bit)
Provides: libclc22-spirv = 22.1.8-4.fc46
Provides: libclc22-spirv(aarch-64) = 22.1.8-4.fc46
Provides: libdril_dri.so()(64bit)
Provides: libgallium-26.3.1.so()(64bit)
Provides: libgallium-26.3.1.so(libgallium-26.3.1.so)(64bit)
Provides: libgbm = 26.3.1-1.fc46
Provides: libgbm(aarch-64) = 26.3.1-1.fc46
Provides: libgbm.so.1()(64bit)
Provides: libteflon.so()(64bit)
Provides: libvulkan_asahi.so()(64bit)
Provides: libvulkan_broadcom.so()(64bit)
Provides: libvulkan_dzn.so()(64bit)
Provides: libvulkan_freedreno.so()(64bit)
Provides: libvulkan_gfxstream.so()(64bit)
Provides: libvulkan_lvp.so()(64bit)
Provides: libvulkan_nouveau.so()(64bit)
Provides: libvulkan_panfrost.so()(64bit)
Provides: libvulkan_powervr_mesa.so()(64bit)
Provides: libvulkan_radeon.so()(64bit)
Provides: libvulkan_virtio.so()(64bit)
Provides: mesa-dri-drivers = 26.3.1-1.fc46
Provides: mesa-dri-drivers(aarch-64) = 26.3.1-1.fc46
Provides: mesa-dri-filesystem = 26.3.1-1.fc46
Provides: mesa-filesystem = 26.3.1-1.fc46
Provides: mesa-filesystem(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libEGL = 26.3.1-1.fc46
Provides: mesa-libEGL(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libGL = 26.3.1-1.fc46
Provides: mesa-libGL(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libOpenCL = 26.3.1-1.fc46
Provides: mesa-libOpenCL(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libTeflon = 26.3.1-1.fc46
Provides: mesa-libTeflon(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libgbm = 26.3.1-1.fc46
Provides: mesa-libgbm(aarch-64) = 26.3.1-1.fc46
Provides: mesa-va-drivers = 26.3.1-1.fc46
Provides: mesa-va-drivers(aarch-64) = 26.3.1-1.fc46
Provides: mesa-vulkan-drivers = 26.3.1-1.fc46
Provides: mesa-vulkan-drivers(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-dri-drivers = 26.3.1-1.fc46
Provides: uke-mesa-dri-drivers(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-filesystem = 26.3.1-1.fc46
Provides: uke-mesa-filesystem(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libEGL = 26.3.1-1.fc46
Provides: uke-mesa-libEGL(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libGL = 26.3.1-1.fc46
Provides: uke-mesa-libGL(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libOpenCL = 26.3.1-1.fc46
Provides: uke-mesa-libOpenCL(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libTeflon = 26.3.1-1.fc46
Provides: uke-mesa-libTeflon(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libclc22-spirv = 0.2.0-7.fc46
Provides: uke-mesa-libclc22-spirv(aarch-64) = 0.2.0-7.fc46
Provides: uke-mesa-libgbm = 26.3.1-1.fc46
Provides: uke-mesa-libgbm(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-vulkan-drivers = 26.3.1-1.fc46
Provides: uke-mesa-vulkan-drivers(aarch-64) = 26.3.1-1.fc46
Conflicts: libclc22-spirv
Conflicts: mesa-dri-drivers
Conflicts: mesa-filesystem
Conflicts: mesa-libEGL
Conflicts: mesa-libGL
Conflicts: mesa-libOpenCL
Conflicts: mesa-libTeflon
Conflicts: mesa-libgbm
Conflicts: mesa-vulkan-drivers
Obsoletes: VK_hdr_layer < 1
Obsoletes: libclc22-spirv <= 22.1.8-4.fc46
Obsoletes: mesa-dri-drivers < 26.3.1-1.fc46
Obsoletes: mesa-filesystem < 26.3.1-1.fc46
Obsoletes: mesa-libEGL < 26.3.1-1.fc46
Obsoletes: mesa-libGL < 26.3.1-1.fc46
Obsoletes: mesa-libOSMesa < 25.1.0~rc2-1
Obsoletes: mesa-libOpenCL < 26.3.1-1.fc46
Obsoletes: mesa-libTeflon < 26.3.1-1.fc46
Obsoletes: mesa-libd3d < 26.3.1-1.fc46
Obsoletes: mesa-libd3d-devel < 26.3.1-1.fc46
Obsoletes: mesa-libgbm < 26.3.1-1.fc46
Obsoletes: mesa-libglapi < 25.0.0~rc2-1
Obsoletes: mesa-omx-drivers < 26.3.1-1.fc46
Obsoletes: mesa-va-drivers < 26.0.0-5
Obsoletes: mesa-vaapi-drivers < 22.2.0-5
Obsoletes: mesa-vdpau-drivers < 26.3.1-1.fc46
Obsoletes: mesa-vulkan-devel < 26.3.1-1.fc46
Obsoletes: mesa-vulkan-drivers < 26.3.1-1.fc46
Recommends: uke-mesa-dri-drivers(aarch-64) = 26.3.1-1.fc46
Obsoletes: uke-mesa-dri-drivers <= 26.3.1-1.fc46
Obsoletes: uke-mesa-filesystem <= 26.3.1-1.fc46
Obsoletes: uke-mesa-libEGL <= 26.3.1-1.fc46
Obsoletes: uke-mesa-libGL <= 26.3.1-1.fc46
Obsoletes: uke-mesa-libOpenCL <= 26.3.1-1.fc46
Obsoletes: uke-mesa-libTeflon <= 26.3.1-1.fc46
Obsoletes: uke-mesa-libgbm <= 26.3.1-1.fc46
Obsoletes: uke-mesa-vulkan-drivers <= 26.3.1-1.fc46
Obsoletes: uke-mesa-libclc22-spirv <= 0.2.0-7.fc46

Source0: uke-mesa-26.3.1.tar.xz
Source1: p030-freedreno-egl.patch
Source2: uke-mesa-libclc22-spirv-0.2.0-7.fc46.aarch64.rpm
Source3: copr.asc
Source4: payload.tsv
Source5: tp10-color.c
BuildRequires:  bindgen
BuildRequires:  bison
BuildRequires:  cargo-rpm-macros
BuildRequires:  cbindgen
BuildRequires:  clang-devel
BuildRequires:  flatbuffers-compiler
BuildRequires:  flatbuffers-devel
BuildRequires:  flex
BuildRequires:  gcc
BuildRequires:  gcc-c++
BuildRequires:  gettext
BuildRequires:  glslang
BuildRequires:  kernel-headers
BuildRequires:  libstdc++-static
BuildRequires:  lm_sensors-devel
BuildRequires:  pkgconfig(DirectX-Headers) >= 1.619.1
BuildRequires:  pkgconfig(LLVMSPIRVLib)
BuildRequires:  pkgconfig(SPIRV-Tools)
BuildRequires:  pkgconfig(dri2proto) >= 2.8
BuildRequires:  pkgconfig(expat)
BuildRequires:  pkgconfig(glproto) >= 1.4.14
BuildRequires:  pkgconfig(libclc)
BuildRequires:  pkgconfig(libdisplay-info)
BuildRequires:  pkgconfig(libdrm) >= 2.4.133
BuildRequires:  pkgconfig(libelf)
BuildRequires:  pkgconfig(libglvnd) >= 1.3.2
BuildRequires:  pkgconfig(libunwind)
BuildRequires:  pkgconfig(libva) >= 0.38.0
BuildRequires:  pkgconfig(libzstd)
BuildRequires:  pkgconfig(valgrind)
BuildRequires:  pkgconfig(vulkan)
BuildRequires:  pkgconfig(wayland-client) >= 1.11
BuildRequires:  pkgconfig(wayland-egl-backend) >= 3
BuildRequires:  pkgconfig(wayland-protocols) >= 1.41
BuildRequires:  pkgconfig(wayland-scanner)
BuildRequires:  pkgconfig(wayland-server) >= 1.11
BuildRequires:  pkgconfig(x11)
BuildRequires:  pkgconfig(x11-xcb)
BuildRequires:  pkgconfig(xcb)
BuildRequires:  pkgconfig(xcb-dri2) >= 1.8
BuildRequires:  pkgconfig(xcb-dri3)
BuildRequires:  pkgconfig(xcb-glx) >= 1.8.1
BuildRequires:  pkgconfig(xcb-present)
BuildRequires:  pkgconfig(xcb-randr)
BuildRequires:  pkgconfig(xcb-sync)
BuildRequires:  pkgconfig(xcb-xfixes)
BuildRequires:  pkgconfig(xdamage) >= 1.1
BuildRequires:  pkgconfig(xext)
BuildRequires:  pkgconfig(xfixes)
BuildRequires:  pkgconfig(xrandr) >= 1.3
BuildRequires:  pkgconfig(xshmfence) >= 1.1
BuildRequires:  pkgconfig(xxf86vm)
BuildRequires:  pkgconfig(zlib) >= 1.2.3
BuildRequires:  systemd-devel
BuildRequires:  venus-protocol-devel
BuildRequires:  vulkan-headers
BuildRequires:  xtensor-devel
BuildRequires: gcc-c++ = 16.2.1-5.fc46
BuildRequires: llvm-devel = 23.1.7-1.fc46
BuildRequires: meson = 1.12.1-3.fc46
BuildRequires: python3-devel = 3.15.3-1.fc46
BuildRequires: python3-mako = 1.4.1-2.fc46
BuildRequires: python3-pycparser = 3.00-4.fc45
BuildRequires: python3-pyyaml = 6.0.4-1.fc46
%description
Mesa drivers, runtime libraries and the LLVM 22 SPIR-V builtins used on Uke.

%package -n uke-mesa-libEGL-devel
Summary: Uke Mesa libEGL-devel files
AutoReqProv: no
Requires: (uke-mesa-libEGL(aarch-64) = 26.3.1-1.fc46 if uke-mesa-libEGL(aarch-64))
Requires: libglvnd-devel(aarch-64) >= 1:1.3.2
Requires: mesa-khr-devel(aarch-64)
Provides: libEGL-devel = 26.3.1-1.fc46
Provides: libEGL-devel(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libEGL-devel = 26.3.1-1.fc46
Provides: mesa-libEGL-devel(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libEGL-devel = 26.3.1-1.fc46
Provides: uke-mesa-libEGL-devel(aarch-64) = 26.3.1-1.fc46
Conflicts: mesa-libEGL-devel
Obsoletes: mesa-libEGL-devel < 26.3.1-1.fc46

%description -n uke-mesa-libEGL-devel
Development files from the same Mesa build.

%package -n uke-mesa-libGL-devel
Summary: Uke Mesa libGL-devel files
AutoReqProv: no
Requires: (uke-mesa-libGL(aarch-64) = 26.3.1-1.fc46 if uke-mesa-libGL(aarch-64))
Requires: /usr/bin/pkg-config
Requires: libglvnd-devel(aarch-64) >= 1:1.3.2
Requires: pkgconfig(libdrm) >= 2.4.133
Provides: libGL-devel = 26.3.1-1.fc46
Provides: libGL-devel(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libGL-devel = 26.3.1-1.fc46
Provides: mesa-libGL-devel(aarch-64) = 26.3.1-1.fc46
Provides: pkgconfig(dri) = 26.3.1
Provides: uke-mesa-libGL-devel = 26.3.1-1.fc46
Provides: uke-mesa-libGL-devel(aarch-64) = 26.3.1-1.fc46
Conflicts: mesa-libGL-devel
Obsoletes: mesa-libGL-devel < 26.3.1-1.fc46
Obsoletes: mesa-libOSMesa-devel < 25.1.0~rc2-1
Recommends: gl-manpages

%description -n uke-mesa-libGL-devel
Development files from the same Mesa build.

%package -n uke-mesa-libgbm-devel
Summary: Uke Mesa libgbm-devel files
AutoReqProv: no
Requires: /usr/bin/pkg-config
Requires: libgbm.so.1()(64bit)
Requires: uke-mesa-libgbm(aarch-64) = 26.3.1-1.fc46
Provides: libgbm-devel = 26.3.1-1.fc46
Provides: libgbm-devel(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libgbm-devel = 26.3.1-1.fc46
Provides: mesa-libgbm-devel(aarch-64) = 26.3.1-1.fc46
Provides: pkgconfig(gbm) = 26.3.1
Provides: uke-mesa-libgbm-devel = 26.3.1-1.fc46
Provides: uke-mesa-libgbm-devel(aarch-64) = 26.3.1-1.fc46
Conflicts: mesa-libgbm-devel
Obsoletes: mesa-libgbm-devel < 26.3.1-1.fc46

%description -n uke-mesa-libgbm-devel
Development files from the same Mesa build.

%package -n uke-mesa-libOpenCL-devel
Summary: Uke Mesa libOpenCL-devel files
AutoReqProv: no
Requires: libRusticlOpenCL.so.1()(64bit)
Requires: uke-mesa-libOpenCL(aarch-64) = 26.3.1-1.fc46
Provides: mesa-libOpenCL-devel = 26.3.1-1.fc46
Provides: mesa-libOpenCL-devel(aarch-64) = 26.3.1-1.fc46
Provides: uke-mesa-libOpenCL-devel = 26.3.1-1.fc46
Provides: uke-mesa-libOpenCL-devel(aarch-64) = 26.3.1-1.fc46
Conflicts: mesa-libOpenCL-devel
Obsoletes: mesa-libOpenCL-devel < 26.3.1-1.fc46

%description -n uke-mesa-libOpenCL-devel
Development files from the same Mesa build.

%prep
%setup -q
(
mkdir -p "%{_builddir}/uke-mesa-26.3.1/work/mesa"

cd '%{_builddir}/uke-mesa-26.3.1/work/mesa'
rm -rf 'mesa-26.3.1'
/usr/bin/rpmuncompress -x '%{_builddir}/uke-mesa-26.3.1/inputs/mesa/mesa-26.3.1.tar.xz'
STATUS=$?
if [ $STATUS -ne 0 ]; then
  exit $STATUS
fi
cd 'mesa-26.3.1'
/usr/bin/chmod -Rf a+rX,u+w,g-w,o-w .




/usr/bin/rpmuncompress %{_builddir}/uke-mesa-26.3.1/inputs/mesa/0005-util-queue-self-scheduling.patch | 
/usr/bin/patch -p1 -s --fuzz=0 --no-backup-if-mismatch -f


/usr/bin/rpmuncompress %{_builddir}/uke-mesa-26.3.1/inputs/mesa/0004-freedreno-adreno732-ubwc-hint.patch | 
/usr/bin/patch -p1 -s --fuzz=0 --no-backup-if-mismatch -f


/usr/bin/rpmuncompress %{_builddir}/uke-mesa-26.3.1/inputs/mesa/0003-turnip-reject-render-only-display-fd.patch | 
/usr/bin/patch -p1 -s --fuzz=0 --no-backup-if-mismatch -f


/usr/bin/rpmuncompress %{_builddir}/uke-mesa-26.3.1/inputs/mesa/0002-freedreno-adreno732-identity.patch | 
/usr/bin/patch -p1 -s --fuzz=0 --no-backup-if-mismatch -f


/usr/bin/patch -p1 --batch --fuzz=0 < %{SOURCE1}
mkdir -p uke-native-contract
cp %{_builddir}/uke-mesa-26.3.1/inputs/mesa/mesa-host-features.cpp uke-native-contract/mesa-host-features.cpp
cp %{_builddir}/uke-mesa-26.3.1/inputs/mesa/mesa-queue-self-sandbox.cpp uke-native-contract/mesa-queue-self-sandbox.cpp
awk '/^lp_build_fill_mattrs\(/{copy=1; print "void"} copy {print} copy && /^}/ {exit}' src/gallium/auxiliary/gallivm/lp_bld_misc.cpp > uke-native-contract/mesa-host-features.inc
echo >> meson.build
cat %{_builddir}/uke-mesa-26.3.1/inputs/mesa/mesa-host-features.meson >> meson.build
cp %{_builddir}/uke-mesa-26.3.1/inputs/mesa/Mesa-MLAA-License-Clarification-Email.txt docs/

# Extract Rust crates meson cache directory

cat > Cargo.toml <<_EOF
[package]
name = "mesa"
version = "26.3.1"
edition = "2021"

[lib]
path = "src/nouveau/nil/lib.rs"

# only direct dependencies need to be listed here
[dependencies]
paste = "$(grep ^directory subprojects/paste*.wrap | sed 's|.*-||')"
syn = { version = "$(grep ^directory subprojects/syn*.wrap | sed 's|.*-||')", features = ["clone-impls"] }
rustc-hash = "$(grep ^directory subprojects/rustc-hash*.wrap | sed 's|.*-||')"
_EOF



(
set -euo pipefail
/usr/bin/mkdir -p target/rpm
/usr/bin/ln -s rpm target/release
/usr/bin/rm -rf .cargo/
/usr/bin/mkdir -p .cargo
cat > .cargo/config.toml << EOF
[build]
rustc = "/usr/bin/rustc"
rustdoc = "/usr/bin/rustdoc"

[profile.rpm]
inherits = "release"
opt-level = 3
codegen-units = 1
debug = 2
strip = "none"

[env]
CFLAGS = "-O2  -fexceptions -g -grecord-gcc-switches -pipe -Wall -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer  "
CXXFLAGS = "-O2  -fexceptions -g -grecord-gcc-switches -pipe -Wall -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer  "
LDFLAGS = "-Wl,-z,relro -Wl,--as-needed  -Wl,-z,pack-relative-relocs -Wl,-z,now -specs=/usr/lib/rpm/redhat/redhat-hardened-ld -specs=/usr/lib/rpm/redhat/redhat-hardened-ld-errors -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -Wl,--build-id=sha1 -specs=/usr/lib/rpm/redhat/redhat-package-notes  "

[install]
root = "%{buildroot}/usr"

[term]
verbose = true

[net]
offline = true

EOF


cat >> .cargo/config.toml << EOF
[source.local-registry]
directory = "/usr/share/cargo/registry"

[source.crates-io]
registry = "https://crates.io"
replace-with = "local-registry"

EOF
/usr/bin/rm -f Cargo.lock


/usr/bin/rm -f Cargo.toml.orig
)


)

%generate_buildrequires
(
cd "%{_builddir}/uke-mesa-26.3.1/work/mesa/mesa-26.3.1"

/usr/bin/cargo2rpm --path Cargo.toml buildrequires   



)

%build
(
cd "%{_builddir}/uke-mesa-26.3.1/work/mesa/mesa-26.3.1"
# ensure standard Rust compiler flags are set
export RUSTFLAGS="-Copt-level=3 -Cdebuginfo=2 -Ccodegen-units=1 -Cstrip=none -Cforce-frame-pointers=yes -Clink-arg=-specs=/usr/lib/rpm/redhat/redhat-package-notes --cap-lints=warn"

# So... Meson can't actually find them without tweaks
export MESON_PACKAGE_CACHE_DIR="/usr/share/cargo/registry/"

# This function rewrites a mesa .wrap file:
# - Removes the lines that start with "source"
# - Replaces the "directory =" with the MESON_PACKAGE_CACHE_DIR
#
# Example: An upstream .wrap file like this (proc-macro2-1-rs.wrap):
#
# [wrap-file]
# directory = proc-macro2-1.0.86
# source_url = https://crates.io/api/v1/crates/proc-macro2/1.0.86/download
# source_filename = proc-macro2-1.0.86.tar.gz
# source_hash = 5e719e8df665df0d1c8fbfd238015744736151d4445ec0836b8e628aae103b77
# patch_directory = proc-macro2-1-rs
#
# Will be transformed to:
#
# [wrap-file]
# directory = meson-package-cache-dir
# patch_directory = proc-macro2-1-rs
rewrite_wrap_file() {
  sed -e "/source.*/d" -e "s/^directory = ${1}-.*/directory = $(basename ${MESON_PACKAGE_CACHE_DIR:-subprojects/packagecache}/${1}-*)/" -i subprojects/${1}*.wrap
}

rewrite_wrap_file proc-macro2
rewrite_wrap_file quote
rewrite_wrap_file syn
rewrite_wrap_file unicode-ident
rewrite_wrap_file paste
rewrite_wrap_file rustc-hash


    
  CFLAGS="${CFLAGS:--O2  -fexceptions -g -grecord-gcc-switches -pipe -Wall -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer  }" ; export CFLAGS ; 
  CXXFLAGS="${CXXFLAGS:--O2  -fexceptions -g -grecord-gcc-switches -pipe -Wall -Werror=format-security -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer  }" ; export CXXFLAGS ; 
  FFLAGS="${FFLAGS:--O2  -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -I/usr/lib64/gfortran/modules  }" ; export FFLAGS ; 
  FCFLAGS="${FCFLAGS:--O2  -fexceptions -g -grecord-gcc-switches -pipe -Wall -Wp,-U_FORTIFY_SOURCE,-D_FORTIFY_SOURCE=3 -Wp,-D_GLIBCXX_ASSERTIONS -specs=/usr/lib/rpm/redhat/redhat-hardened-cc1 -fstack-protector-strong -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -mbranch-protection=standard -fasynchronous-unwind-tables -fstack-clash-protection -fno-omit-frame-pointer -mno-omit-leaf-frame-pointer -I/usr/lib64/gfortran/modules  }" ; export FCFLAGS ; 
  VALAFLAGS="${VALAFLAGS:--g}" ; export VALAFLAGS ;
  RUSTFLAGS="${RUSTFLAGS:--Copt-level=3 -Cdebuginfo=2 -Ccodegen-units=1 -Cstrip=none -Cforce-frame-pointers=yes -Clink-arg=-specs=/usr/lib/rpm/redhat/redhat-package-notes --cap-lints=warn}" ; export RUSTFLAGS ; 
  LDFLAGS="${LDFLAGS:--Wl,-z,relro -Wl,--as-needed  -Wl,-z,pack-relative-relocs -Wl,-z,now -specs=/usr/lib/rpm/redhat/redhat-hardened-ld -specs=/usr/lib/rpm/redhat/redhat-hardened-ld-errors -specs=/usr/lib/rpm/redhat/redhat-annobin-cc1  -Wl,--build-id=sha1 -specs=/usr/lib/rpm/redhat/redhat-package-notes  }" ; export LDFLAGS ; 
  LT_SYS_LIBRARY_PATH="${LT_SYS_LIBRARY_PATH:-/usr/lib64:}" ; export LT_SYS_LIBRARY_PATH ; 
  CC="${CC:-gcc}" ; export CC ; 
  CXX="${CXX:-g++}" ; export CXX 
    /usr/bin/meson setup --buildtype=plain --prefix=/usr --libdir=/usr/lib64 --libexecdir=/usr/libexec --bindir=/usr/bin --sbindir=/usr/bin --includedir=/usr/include --datadir=/usr/share --mandir=/usr/share/man --infodir=/usr/share/info --localedir=/usr/share/locale --sysconfdir=/etc --localstatedir=/var --sharedstatedir=/var/lib --wrap-mode=nodownload --auto-features=enabled . redhat-linux-build \
  -Dplatforms=x11,wayland \
  -Dgallium-drivers=llvmpipe,virgl,nouveau,r300,svga,radeonsi,r600,asahi,freedreno,etnaviv,tegra,vc4,v3d,lima,panfrost,zink,d3d12,ethosu,rocket \
  -Dgallium-va=enabled \
  -Dgallium-mediafoundation=disabled \
  -Dteflon=true \
  -Dgallium-rusticl=true \
  -Dvulkan-drivers=swrast,amd,asahi,broadcom,freedreno,panfrost,imagination,nouveau,virtio,gfxstream,microsoft-experimental \
  -Dvulkan-layers=device-select \
  -Dgles1=enabled \
  -Dgles2=enabled \
  -Dopengl=true \
  -Dgbm=enabled \
  -Dglx=dri \
  -Degl=enabled \
  -Dglvnd=enabled \
  -Dintel-rt=disabled \
  -Dmicrosoft-clc=disabled \
  -Dllvm=enabled \
  -Dshared-llvm=enabled \
  -Dvalgrind=enabled \
  -Dbuild-tests=false \
  -Dandroid-libbacktrace=disabled \
  -Dspirv-tools=enabled \
  
bash %{_builddir}/uke-mesa-26.3.1/inputs/mesa/adreno732-ubwc-hint.sh "$PWD" --patched
meson compile -C redhat-linux-build -j 2 uke-mesa-host-features uke-mesa-queue-self-sandbox
redhat-linux-build/uke-mesa-host-features
redhat-linux-build/uke-mesa-queue-self-sandbox

    /usr/bin/meson compile -C redhat-linux-build -j${RPM_BUILD_NCPUS} --verbose


/usr/bin/cargo2rpm --path Cargo.toml license-summary 

/usr/bin/cargo2rpm --path Cargo.toml license-breakdown  > LICENSE.dependencies


)

%install
(
cd "%{_builddir}/uke-mesa-26.3.1/work/mesa/mesa-26.3.1"

    DESTDIR=%{buildroot} /usr/bin/meson install -C redhat-linux-build --no-rebuild

# Retain the installed combined driver's LLVM 22 SPIR-V inputs.
keydb=$(mktemp -d)
trap 'rm -rf -- "$keydb"' EXIT
rpmkeys --dbpath "$keydb" --import %{SOURCE3}
rpmkeys --dbpath "$keydb" --checksig %{SOURCE2}
(cd "%{buildroot}" && rpm2cpio %{SOURCE2} | cpio -idm --quiet --no-absolute-filenames --no-preserve-owner)

# Preserve the combined package's existing documentation paths and payload.
install -Dpm644 docs/Mesa-MLAA-License-Clarification-Email.txt "%{buildroot}/usr/share/doc/uke-mesa-filesystem/Mesa-MLAA-License-Clarification-Email.txt"
install -Dpm644 LICENSE.dependencies "%{buildroot}/usr/share/licenses/uke-mesa-vulkan-drivers/LICENSE.dependencies"
rm -f -- "%{buildroot}/usr/bin/spirv2dxil" "%{buildroot}/usr/lib64/libspirv_to_dxil.a" "%{buildroot}/usr/lib64/libspirv_to_dxil.so"

# likewise glvnd
rm -vf %{buildroot}/usr/lib64/libGLX_mesa.so
rm -vf %{buildroot}/usr/lib64/libEGL_mesa.so
# XXX can we just not build this
rm -vf %{buildroot}/usr/lib64/libGLES*


# glvnd needs a default provider for indirect rendering where it cannot
# determine the vendor
ln -s libGLX_mesa.so.0 %{buildroot}/usr/lib64/libGLX_system.so.0

# No build tool or Python payload may reach a binary subpackage.
if find %{buildroot} -type f \( -name "*.py" -o -name "*.pyc" -o -name "*.pyo" -o -name "python[0-9]*" \) -print | grep .; then exit 1; fi
while IFS= read -r -d "" file; do if head -c 256 "$file" | LC_ALL=C grep -aE "^#!.*(python|pypy)"; then exit 1; fi; done < <(find %{buildroot} -type f -print0)

)

%check
work="%{_builddir}/uke-mesa-26.3.1/work/mesa/mesa-26.3.1"
cc -std=c11 -Wall -Wextra -Werror -O2 -I"$work/src" "%{SOURCE5}" -o "$work/uke-tp10-color"
"$work/uke-tp10-color"
while IFS='|' read -r path mode flags digest link owner group; do
    case "$mode" in
        l*) test "$(readlink "%{buildroot}$path")" = "$link" ;;
        -*) test -f "%{buildroot}$path" ;;
        d*) test -d "%{buildroot}$path" ;;
        *) exit 1 ;;
    esac
done < %{SOURCE4}
(
cd "%{_builddir}/uke-mesa-26.3.1/work/mesa/mesa-26.3.1"
bash %{_builddir}/uke-mesa-26.3.1/inputs/mesa/adreno732-ubwc-hint.sh "$PWD" --patched
bash %{_builddir}/uke-mesa-26.3.1/inputs/mesa/turnip-display-fd.sh "$PWD" --patched
redhat-linux-build/uke-mesa-host-features
redhat-linux-build/uke-mesa-queue-self-sandbox


)
%files
/etc/OpenCL/vendors/rusticl.icd
/usr/lib64/clc22/spirv-mesa3d-.spv
/usr/lib64/clc22/spirv64-mesa3d-.spv
%dir /usr/lib64/clc22
/usr/lib64/dri/apple_dri.so
/usr/lib64/dri/armada-drm_dri.so
/usr/lib64/dri/asahi_dri.so
/usr/lib64/dri/d3d12_dri.so
/usr/lib64/dri/d3d12_drv_video.so
/usr/lib64/dri/etnaviv_dri.so
/usr/lib64/dri/exynos_dri.so
/usr/lib64/dri/gm12u320_dri.so
/usr/lib64/dri/hdlcd_dri.so
/usr/lib64/dri/hx8357d_dri.so
/usr/lib64/dri/ili9163_dri.so
/usr/lib64/dri/ili9225_dri.so
/usr/lib64/dri/ili9341_dri.so
/usr/lib64/dri/ili9486_dri.so
/usr/lib64/dri/imx-dcss_dri.so
/usr/lib64/dri/imx-drm_dri.so
/usr/lib64/dri/imx-lcdif_dri.so
/usr/lib64/dri/ingenic-drm_dri.so
/usr/lib64/dri/kgsl_dri.so
/usr/lib64/dri/kirin_dri.so
/usr/lib64/dri/kms_swrast_dri.so
/usr/lib64/dri/komeda_dri.so
/usr/lib64/dri/libdril_dri.so
/usr/lib64/dri/lima_dri.so
/usr/lib64/dri/mali-dp_dri.so
/usr/lib64/dri/mcde_dri.so
/usr/lib64/dri/mediatek_dri.so
/usr/lib64/dri/meson_dri.so
/usr/lib64/dri/mi0283qt_dri.so
/usr/lib64/dri/msm_dri.so
/usr/lib64/dri/mxsfb-drm_dri.so
/usr/lib64/dri/nouveau_dri.so
/usr/lib64/dri/nouveau_drv_video.so
/usr/lib64/dri/panel-mipi-dbi_dri.so
/usr/lib64/dri/panfrost_dri.so
/usr/lib64/dri/panthor_dri.so
/usr/lib64/dri/pl111_dri.so
/usr/lib64/dri/r300_dri.so
/usr/lib64/dri/r600_dri.so
/usr/lib64/dri/r600_drv_video.so
/usr/lib64/dri/radeonsi_dri.so
/usr/lib64/dri/radeonsi_drv_video.so
/usr/lib64/dri/rcar-du_dri.so
/usr/lib64/dri/repaper_dri.so
/usr/lib64/dri/rockchip_dri.so
/usr/lib64/dri/rzg2l-du_dri.so
/usr/lib64/dri/ssd130x_dri.so
/usr/lib64/dri/st7586_dri.so
/usr/lib64/dri/st7735r_dri.so
/usr/lib64/dri/sti_dri.so
/usr/lib64/dri/stm_dri.so
/usr/lib64/dri/sun4i-drm_dri.so
/usr/lib64/dri/swrast_dri.so
/usr/lib64/dri/tegra_dri.so
/usr/lib64/dri/udl_dri.so
/usr/lib64/dri/v3d_dri.so
/usr/lib64/dri/vc4_dri.so
/usr/lib64/dri/virtio_gpu_dri.so
/usr/lib64/dri/virtio_gpu_drv_video.so
/usr/lib64/dri/vkms_dri.so
/usr/lib64/dri/vmwgfx_dri.so
/usr/lib64/dri/zink_dri.so
/usr/lib64/dri/zynqmp-dpsub_dri.so
%dir /usr/lib64/dri
/usr/lib64/gbm/dri_gbm.so
/usr/lib64/libEGL_mesa.so.0.0.0
/usr/lib64/libEGL_mesa.so.0
/usr/lib64/libGLX_mesa.so.0.0.0
/usr/lib64/libGLX_mesa.so.0
/usr/lib64/libGLX_system.so.0
/usr/lib64/libRusticlOpenCL.so.1.0.0
/usr/lib64/libRusticlOpenCL.so.1
/usr/lib64/libVkLayer_MESA_device_select.so
/usr/lib64/libgallium-26.3.1.so
/usr/lib64/libgbm.so.1.0.0
/usr/lib64/libgbm.so.1
/usr/lib64/libteflon.so
/usr/lib64/libvulkan_asahi.so
/usr/lib64/libvulkan_broadcom.so
/usr/lib64/libvulkan_dzn.so
/usr/lib64/libvulkan_freedreno.so
/usr/lib64/libvulkan_gfxstream.so
/usr/lib64/libvulkan_lvp.so
/usr/lib64/libvulkan_nouveau.so
/usr/lib64/libvulkan_panfrost.so
/usr/lib64/libvulkan_powervr_mesa.so
/usr/lib64/libvulkan_radeon.so
/usr/lib64/libvulkan_virtio.so
%doc /usr/share/doc/uke-mesa-filesystem/Mesa-MLAA-License-Clarification-Email.txt
%dir /usr/share/doc/uke-mesa-filesystem
%doc /usr/share/doc/uke-mesa-libclc22-spirv/CREDITS.TXT
%doc /usr/share/doc/uke-mesa-libclc22-spirv/README.md
%dir /usr/share/doc/uke-mesa-libclc22-spirv
/usr/share/drirc.d/00-asahi-defaults.conf
/usr/share/drirc.d/00-d3d12-defaults.conf
/usr/share/drirc.d/00-dzn-defaults.conf
/usr/share/drirc.d/00-hk-defaults.conf
/usr/share/drirc.d/00-lavapipe-defaults.conf
/usr/share/drirc.d/00-mesa-defaults.conf
/usr/share/drirc.d/00-msm-defaults.conf
/usr/share/drirc.d/00-nvk-defaults.conf
/usr/share/drirc.d/00-panfrost-defaults.conf
/usr/share/drirc.d/00-panvk-defaults.conf
/usr/share/drirc.d/00-pvr-defaults.conf
/usr/share/drirc.d/00-r300-defaults.conf
/usr/share/drirc.d/00-r600-defaults.conf
/usr/share/drirc.d/00-radeonsi-defaults.conf
/usr/share/drirc.d/00-radv-defaults.conf
/usr/share/drirc.d/00-turnip-defaults.conf
/usr/share/drirc.d/00-v3d-defaults.conf
/usr/share/drirc.d/00-v3dv-defaults.conf
/usr/share/drirc.d/00-venus-defaults.conf
/usr/share/drirc.d/00-virtio_gpu-defaults.conf
/usr/share/drirc.d/00-vmwgfx-defaults.conf
/usr/share/drirc.d/00-zink-defaults.conf
/usr/share/drirc.d/01-radv-performance.conf
%dir /usr/share/drirc.d
/usr/share/glvnd/egl_vendor.d/50_mesa.json
%license /usr/share/licenses/uke-mesa-libclc22-spirv/LICENSE.TXT
%dir /usr/share/licenses/uke-mesa-libclc22-spirv
%license /usr/share/licenses/uke-mesa-vulkan-drivers/LICENSE.dependencies
%dir /usr/share/licenses/uke-mesa-vulkan-drivers
/usr/share/vulkan/icd.d/asahi_icd.aarch64.json
/usr/share/vulkan/icd.d/broadcom_icd.aarch64.json
/usr/share/vulkan/icd.d/dzn_icd.aarch64.json
/usr/share/vulkan/icd.d/freedreno_icd.aarch64.json
/usr/share/vulkan/icd.d/gfxstream_vk_icd.aarch64.json
/usr/share/vulkan/icd.d/lvp_icd.aarch64.json
/usr/share/vulkan/icd.d/nouveau_icd.aarch64.json
/usr/share/vulkan/icd.d/panfrost_icd.aarch64.json
/usr/share/vulkan/icd.d/powervr_mesa_icd.aarch64.json
/usr/share/vulkan/icd.d/radeon_icd.aarch64.json
/usr/share/vulkan/icd.d/virtio_icd.aarch64.json
/usr/share/vulkan/implicit_layer.d/VkLayer_MESA_device_select.json

%files -n uke-mesa-libEGL-devel
/usr/include/EGL/eglext_angle.h
/usr/include/EGL/eglmesaext.h
%dir /usr/include/EGL

%files -n uke-mesa-libGL-devel
/usr/include/GL/internal/dri_interface.h
%dir /usr/include/GL/internal
%dir /usr/include/GL
/usr/lib64/pkgconfig/dri.pc

%files -n uke-mesa-libgbm-devel
/usr/include/gbm.h
/usr/include/gbm_backend_abi.h
/usr/lib64/libgbm.so
/usr/lib64/pkgconfig/gbm.pc

%files -n uke-mesa-libOpenCL-devel
/usr/lib64/libRusticlOpenCL.so

%changelog
* Fri Dec 11 2026 Senemos Maintainers <75160848+MCC45TR@users.noreply.github.com> - 26.3.1-4.fc46
- Use centered chroma sampling for Qualcomm P030 TP10 textures.
- Require P030 Wayland support when GStreamer Bad Plug-ins is installed.

* Fri Dec 11 2026 Senemos Maintainers <75160848+MCC45TR@users.noreply.github.com> - 26.3.1-3.fc46
- Import Qualcomm-compressed P030 DMA-BUFs as native TP10 textures on Adreno 732.
