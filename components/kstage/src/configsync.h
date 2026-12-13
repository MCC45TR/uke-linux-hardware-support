// SPDX-License-Identifier: MIT
#pragma once
#include <KConfig>

// KWin and System Settings can still have pre-6.33 KConfig loaded after
// a system update. Use its synchronous virtual method while KF6 ships it.
inline void syncStageConfig(KConfig &config)
{
#if KCONFIGCORE_BUILD_DEPRECATED_SINCE(6, 33)
    QT_WARNING_PUSH
    QT_WARNING_DISABLE_DEPRECATED
    config.sync();
    QT_WARNING_POP
#else
    config.syncNow();
#endif
}
