#!/usr/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail

native=$1
reference=$2
version=$3

test "$("$native" --version)" = "$version"
test "$("$native" status | jq -cS .)" = "$("$reference" status | jq -cS .)"

compare_refusal() {
    local expected=$1 native_code=0 reference_code=0 native_output reference_output
    shift
    native_output=$("$native" "$@") || native_code=$?
    reference_output=$("$reference" "$@") || reference_code=$?
    test "$native_code" -eq 1
    test "$reference_code" -eq "$native_code"
    test "$native_output" = "$reference_output"
    test "$(jq -er .error <<< "$native_output")" = "$expected"
}

compare_refusal invalid-request
compare_refusal invalid-request start vanilla
compare_refusal invalid-request worker --now
compare_refusal invalid-request status extra
if test "$(id -u)" -ne 0; then
    compare_refusal administrator-required start GAPPS
    compare_refusal administrator-required worker VANILLA
    compare_refusal administrator-required google-id
fi
