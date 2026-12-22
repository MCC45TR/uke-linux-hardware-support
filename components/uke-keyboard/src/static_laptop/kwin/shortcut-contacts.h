// SPDX-License-Identifier: GPL-2.0-or-later
#pragma once

#include <QVarLengthArray>
#include <optional>

// A down seen on both sides of GlobalShortcut belongs to the next filter.
// Keep only the IDs taken by the shortcut. It must still see every release,
// including those it consumes itself.
class ShortcutContacts
{
public:
    void beforeDown(int id)
    {
        if (!ownsMotion(id))
            taken.append(id);
    }
    void afterDown(int id) { taken.removeOne(id); }
    bool ownsMotion(int id) const { return !taken.isEmpty() && taken.contains(id); }
    void beforeUp(int id)
    {
        released.reset();
        if (taken.removeOne(id)) {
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
    // The ordinary down crosses both filters and leaves this list empty.
    // Keep finger IDs inline, with room to grow for other input devices.
    QVarLengthArray<int, 10> taken;
    std::optional<int> released;
};
