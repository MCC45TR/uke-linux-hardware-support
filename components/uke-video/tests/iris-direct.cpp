// SPDX-License-Identifier: MIT
#include "iris-direct.hpp"
#include <cassert>
#include <utility>
using namespace irisva;
struct Picture {
    int fd = 5;
    unsigned data_offset = 0, width = 3840, height = 2160, stride = 0,
             storage_height = 2176, size = 0;
};

static void exercise(DirectLayout layout, unsigned pitch, unsigned bytes, unsigned other_bytes) {
    assert(layout.capture(3840, 2176, pitch, bytes));
    assert(!layout.capture(3840, 2160, pitch, bytes));
    assert(!layout.capture(3840, 2176, pitch, bytes - 1));
    assert(!layout.capture(3840, 2176, pitch, other_bytes));
    assert(!layout.capture(3840, 2176, (pitch == 3840 ? 7680 : 3840), other_bytes));
    assert(!layout.capture(3839, 2176, pitch, bytes));
    auto a = std::make_shared<Picture>(), b = std::make_shared<Picture>();
    a->stride = b->stride = pitch;
    a->size = b->size = bytes;
    DirectSlots<Picture> slots;
    assert(!slots.start(4, 4, {}) && !slots.arm(a, 1));
    assert(!slots.start(65, 4, layout) && !slots.start(3, 4, layout));
    assert(slots.start(4, 4, layout) && !slots.start(4, 4, layout));
    for (auto field : {&Picture::stride, &Picture::storage_height, &Picture::width,
                       &Picture::height, &Picture::data_offset, &Picture::size}) {
        ++(a.get()->*field);
        assert(!slots.arm(a, 1));
        --(a.get()->*field);
    }
    a->fd = -1;
    assert(!slots.arm(a, 1));
    a->fd = 5;
    assert(!slots.arm(a, 0) && slots.arm(a, 1) && slots.index() == 0);
    assert(!slots.arm(b, 2));
    assert(!slots.matches(a, 2, 0, 5, bytes, 0));
    assert(!slots.matches(b, 1, 0, 5, bytes, 0));
    assert(!slots.matches(a, 1, 1, 5, bytes, 0));
    assert(!slots.matches(a, 1, 0, 6, bytes, 0));
    assert(!slots.matches(a, 1, 0, 5, bytes - 1, 0));
    assert(!slots.matches(a, 1, 0, 5, other_bytes, 0));
    assert(!slots.matches(a, 1, 0, 5, bytes, 1));
    assert(slots.matches(a, 1, 0, 5, bytes, 0));
    slots.retire();
    assert(!slots.matches(a, 1, 0, 5, bytes, 0));
    assert(slots.arm(b, 2) && slots.index() == 1);
    slots.retire();
    assert(slots.arm(a, 3) && slots.index() == 0);
    std::weak_ptr<Picture> lifetime = a;
    a.reset();
    assert(!lifetime.expired());
    slots.retire();
    assert(lifetime.expired());
    assert(slots.arm(b, 4) && slots.index() == 1);
}

int main() {
    assert(!DirectLayout{}.capture(3840, 2176, 0, 0));
    exercise(DirectLayout::nv12(), 3840, 12533760, 25067520);
    exercise(DirectLayout::p010(), 7680, 25067520, 12533760);
    // A 2176-line coded HEVC surface is a distinct contract even though
    // both it and a 2160-line display surface have the same UV offset.
    for (bool ten : {false, true}) {
        auto shown = ten ? DirectLayout::p010() : DirectLayout::nv12();
        auto coded = DirectLayout::h26x(2176, ten);
        Picture p;
        p.stride = ten ? 7680 : 3840;
        p.size = p.stride * 2176 * 3 / 2;
        assert(shown.target(p) && !coded.target(p));
        assert(DirectLayout::h26x(2160, ten).target(p));
        assert(coded.capture(3840, 2176, p.stride, p.size));
        p.height = 2176;
        assert(coded.target(p) && !shown.target(p));
        ++p.size;
        assert(!coded.target(p));
        for (unsigned h : {0u, 1080u, 2159u, 2161u, 2175u, 2177u, 4096u})
            assert(!DirectLayout::h26x(h, ten).valid());
    }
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
