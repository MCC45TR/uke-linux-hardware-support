// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include <QSet>
#include <optional>

// A down seen on both sides of GlobalShortcut belongs to the next filter.
// Keep only the IDs taken by the shortcut. It must still see every release,
// including those it consumes itself.
class ShortcutContacts
{
public:
    void beforeDown(int id) { taken.insert(id); }
    void afterDown(int id) { taken.remove(id); }
    bool ownsMotion(int id) const { return taken.contains(id); }
    void beforeUp(int id)
    {
        released.reset();
        if (taken.remove(id)) {
            released = id;
        }
    }
    bool ownsUp(int id) const { return released == id; }
    void reset()
    {
        taken.clear();
        released.reset();
    }

private:
    QSet<int> taken;
    std::optional<int> released;
};
