// SPDX-License-Identifier: MIT
#include "iris-direct.hpp"
#include <cassert>
using namespace irisva;
struct Picture {
    int fd = 5;
    unsigned data_offset = 0, width = 3840, height = 2160, stride = 7680,
             storage_height = 2176, size = 25067520;
};
int main() {
    using L = DirectLayout;
    assert(L::capture(3840, 2176, 7680, 25067520));
    assert(!L::capture(3840, 2160, 7680, 25067520));
    assert(!L::capture(3840, 2176, 7680, 25067519));
    auto a = std::make_shared<Picture>(), b = std::make_shared<Picture>();
    DirectSlots<Picture> slots;
    assert(!slots.start(65, 4) && !slots.start(3, 4) && slots.start(4, 4));
    for (auto field : {&Picture::stride, &Picture::storage_height, &Picture::width,
                       &Picture::height, &Picture::data_offset, &Picture::size}) {
        ++(a.get()->*field);
        assert(!slots.arm(a, 1));
        --(a.get()->*field);
    }
    assert(!slots.arm(a, 0) && slots.arm(a, 1) && slots.index() == 0);
    assert(!slots.arm(b, 2));
    assert(!slots.matches(a, 2, 0, 5, L::bytes, 0));
    assert(!slots.matches(b, 1, 0, 5, L::bytes, 0));
    assert(!slots.matches(a, 1, 1, 5, L::bytes, 0));
    assert(!slots.matches(a, 1, 0, 6, L::bytes, 0));
    assert(!slots.matches(a, 1, 0, 5, L::bytes - 1, 0));
    assert(!slots.matches(a, 1, 0, 5, L::bytes, 1));
    assert(slots.matches(a, 1, 0, 5, L::bytes, 0));
    slots.retire();
    assert(!slots.matches(a, 1, 0, 5, L::bytes, 0));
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
