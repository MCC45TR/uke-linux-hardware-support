#!/usr/bin/bash
# SPDX-License-Identifier: GPL-2.0-or-later
set -euo pipefail
src=$(realpath "$(dirname "$0")")
read -ra cflags <<<"${PLY_CFLAGS:-$(pkg-config --cflags ply-splash-graphics libdrm)}"
read -ra libs <<<"${PLY_LIBS:-$(pkg-config --libs ply-splash-graphics libdrm)}"
libs+=(-lm)
read -ra extra <<<"${CFLAGS:-}"
read -ra ld <<<"${LDFLAGS:-}"
cc=(-std=c11 -fno-math-errno -fPIC -fvisibility=hidden -Wall -Wextra -Werror "${cflags[@]}")
rust=(--edition=2021 -Dwarnings -Copt-level=s -Cdebuginfo=1 -Coverflow-checks=yes)
link=()
for flag in "${libs[@]}" "${ld[@]}" -Wl,-z,defs; do link+=(-Clink-arg="$flag"); done
case "${1:-build}" in
build)
  gcc "${cc[@]}" "${extra[@]}" -c "$src/bridge.c" -o bridge.o
  rustc "${rust[@]}" -Clto=fat -Ccodegen-units=1 --crate-type=cdylib "$src/plugin.rs" -Clink-arg=bridge.o "${link[@]}" -o uke-physical.so
  rustc "${rust[@]}" -Clto=fat -Ccodegen-units=1 "$src/splashctl.rs" -o uke-splashctl
  ;;
test)
  rustc "${rust[@]}" --test "$src/splashctl.rs" -o settings-test
  ./settings-test
  rustc "${rust[@]}" --test "$src/plugin.rs" -Clink-arg=bridge.o "${link[@]}" -o splash-test
  ./splash-test
  # Also instrument the actual C bridge and its callbacks, in addition to the
  # dynamically loaded production artifact exercised by the plain runs.
  rustc "${rust[@]}" --crate-type=staticlib "$src/plugin.rs" -o libuke-test.a
  for compiler in gcc clang; do
    for mode in plain sanitized; do
      flags=()
      if [[ $mode == sanitized ]]; then flags=(-fsanitize=address,undefined -fno-omit-frame-pointer); fi
      input=(-L. -l:uke-physical.so -Wl,-rpath,'$ORIGIN')
      if [[ $mode == sanitized ]]; then input=("$src/bridge.c" libuke-test.a -lm -ldl -lpthread); fi
      "$compiler" "${cc[@]}" -fvisibility=default -rdynamic -O1 -g -UNDEBUG "${flags[@]}" "$src/abi-test.c" "${input[@]}" "${libs[@]}" -o abi-test
      ASAN_OPTIONS=detect_leaks=0 UBSAN_OPTIONS=halt_on_error=1 timeout --kill-after=2s 30s ./abi-test "$src" "$PWD/theme-test.conf"
    done
  done
  ;;
*) exit 64 ;;
esac
