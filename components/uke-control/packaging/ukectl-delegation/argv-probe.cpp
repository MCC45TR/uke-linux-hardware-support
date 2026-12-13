// SPDX-License-Identifier: MIT
#include <cstdlib>
#include <string_view>
#include <unistd.h>

int main(int argc, char** argv)
{
    if (argc != 5 || std::string_view(argv[0]) != "uke-control" ||
        std::string_view(argv[1]) != "--json" ||
        std::string_view(argv[2]) != "diagnostic" ||
        std::string_view(argv[3]) != "--" ||
        std::string_view(argv[4]) != "/tmp/with spaces")
        return 1;

    const char* context = std::getenv("UKE_DELEGATION_TEST_CONTEXT");
    if (!context || std::string_view(context) != "original")
        return 2;

    constexpr std::string_view response = "{\"rust_dispatch_probe\":true}\n";
    if (write(STDOUT_FILENO, response.data(), response.size()) !=
        static_cast<ssize_t>(response.size()))
        return 3;
    return 42;
}
