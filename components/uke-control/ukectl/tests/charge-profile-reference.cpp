// SPDX-License-Identifier: MIT
#include "control.hpp"
#include <exception>
#include <iostream>
#include <unistd.h>

int main(int argc, char **argv) {
    if (argc != 3) return 2;
    uke::battery::control::Context context;
    context.provider_verified = true;
    context.boot_id = "fixture-boot";
    context.kernel_release = "fixture-1";
    context.boottime_ns = 100;
    context.state.compiled = context.state.protection_compiled = context.state.current_compiled = true;
    context.state.invalidation_ns = 90;
    context.state.instance = 3;
    context.state.generation = 4;
    context.state.firmware = 5;
    context.state.source = 6;
    try {
        std::cout << uke::battery::control::review_identity(context, argv[1], argv[2], geteuid());
    } catch (const std::exception &error) {
        std::cout << error.what() << '\n';
    }
}
