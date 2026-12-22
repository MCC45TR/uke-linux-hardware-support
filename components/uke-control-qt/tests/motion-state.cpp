// SPDX-License-Identifier: MIT
#include "../src/motion-state.hpp"

int main() {
    using M = uq::MotionState;
    if (!M::internalPanel("connected", "disabled", true) ||
        !M::internalPanel("connected", "enabled", false) ||
        M::internalPanel("connected", "disabled", false) ||
        M::internalPanel("disconnected", "disabled", true) ||
        M::internalPanel("connected", "", true))
        return 1;
    M state;
    if (state.update("vertical", 0) != M::Ignore ||
        state.update("face-down", 1000) != M::Release ||
        state.update("tilted-up", 3000) != M::Ignore ||
        state.update("face-up", 3100) != M::Release ||
        state.update("vertical", 3200) != M::Ignore ||
        state.update("face-up", 3300) != M::Release ||
        state.update("face-up", 4500) != M::Release ||
        state.update("tilted-up", 4600) != M::Confirm ||
        state.update("vertical", 5200) != M::Ignore ||
        state.update("face-up", 6000) != M::Release ||
        state.update("vertical", 7200) != M::Ignore ||
        state.update("tilted-down", 12000) != M::Release ||
        state.update("face-up", 15000) != M::Release ||
        state.update("vertical", 16600) != M::Confirm ||
        state.update("undefined", 17100) != M::Release ||
        state.update("vertical", 30000) != M::Ignore ||
        M::reading("tilted-down") || M::reading("face-down") || M::holdMs != 120000)
        return 1;
    return 0;
}
