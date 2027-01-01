// SPDX-License-Identifier: MIT
#include <iris-direct.hpp>
#include <cassert>
#include <utility>
using namespace irisva;
struct Picture {
    int fd = 5;
    unsigned data_offset = 0, width = 3840, height = 2160, stride = 0,
             storage_height = 2176, size = 0;
};
int main() {
    // Smaller pictures keep their own pitch, padded rows and size. Anything
    // that the allocator or Iris would pad differently stays on the copy path.
    struct { unsigned width, height, rows, bytes; } sizes[] = {
        {1280, 720, 736, 1413120},
        {1920, 1080, 1088, 3133440},
        {2560, 1440, 1440, 5529600},
        {3840, 2160, 2176, 12533760}};
    for (auto &size : sizes) {
        auto layout = DirectLayout::nv12(size.width, size.height);
        assert(layout.capture(size.width, size.rows, size.width, size.bytes));
        assert(!layout.capture(size.width, size.rows + 32, size.width, size.bytes));
        assert(!layout.capture(size.width, size.rows, size.width + 128, size.bytes));
        Picture p;
        p.width = p.stride = size.width;
        p.height = size.height;
        p.storage_height = size.rows;
        p.size = size.bytes;
        assert(layout.target(p));
        for (auto field : {&Picture::stride, &Picture::storage_height, &Picture::width,
                           &Picture::height, &Picture::data_offset, &Picture::size}) {
            ++(p.*field);
            assert(!layout.target(p));
            --(p.*field);
        }
    }
    for (auto [w, h] : {std::pair{0u, 1080u}, {1920u, 0u}, {1900u, 1080u}, {854u, 480u},
                        {4096u, 2160u}, {3840u, 2176u}})
        assert(!DirectLayout::nv12(w, h).valid());
}
