// SPDX-License-Identifier: MIT
#pragma once

namespace uq {
// These callers report success or start a reload only after the settings
// are on disk. Keep the synchronous API on older versions of KConfig too.
template<typename Config>
bool syncConfig(Config &config) {
    if constexpr (requires { config.syncNow(); })
        return config.syncNow();
    else
        return config.sync();
}
}
