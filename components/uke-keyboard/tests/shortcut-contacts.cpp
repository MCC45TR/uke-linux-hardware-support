// SPDX-License-Identifier: GPL-2.0-or-later
#include "static_laptop/kwin/shortcut-contacts.h"

#include <algorithm>
#include <array>
#include <cstdlib>

static void check(bool condition)
{
    if (!condition) {
        std::abort();
    }
}

int main()
{
    ShortcutContacts contacts;
    std::array<int, 5> order{0, 1, 2, 3, 4};
    do {
        for (int id = 0; id < 5; ++id) {
            contacts.beforeDown(id);
            if (id < 2) {
                contacts.afterDown(id);
            }
        }
        // KWin takes the third down, cancels the two clients and also
        // takes all further downs. It can stop consuming at the third up.
        int firstThree = 3;
        for (int id : order) {
            if (!firstThree) {
                check(contacts.ownsMotion(id));
            }
            contacts.beforeUp(id);
            if (!firstThree) {
                check(contacts.ownsUp(id));
            }
            if (id < 3) {
                --firstThree;
            }
            check(!contacts.ownsMotion(id));
        }
        // Reuse every slot in an ordinary sequence, with no shortcut.
        for (int id : order) {
            contacts.beforeDown(id);
            contacts.afterDown(id);
            check(!contacts.ownsMotion(id));
            contacts.beforeUp(id);
            check(!contacts.ownsUp(id));
        }
    } while (std::next_permutation(order.begin(), order.end()));
    contacts.beforeDown(87);
    contacts.beforeDown(100);
    contacts.beforeUp(100);
    contacts.reset();
    check(!contacts.ownsMotion(87) && !contacts.ownsUp(100));
    check(!contacts.ownsMotion(12));
    // IDs may be sparse, repeated or more numerous than the inline storage.
    for (int i = 0; i < 20; ++i) {
        contacts.beforeDown(i * 101);
        contacts.beforeDown(i * 101);
    }
    for (int i = 19; i >= 0; --i) {
        const int id = i * 101;
        check(contacts.ownsMotion(id));
        if (i % 2)
            contacts.afterDown(id);
        contacts.beforeUp(id);
        check(contacts.ownsUp(id) == (i % 2 == 0));
        check(!contacts.ownsMotion(id));
    }
}
