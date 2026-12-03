// SPDX-License-Identifier: MIT
#pragma once
#include <uke-control-qt-model/src/theme_icons.cxxqt.h>

namespace uq {
// Names, rather than file paths or bundled artwork, keep native recoloring,
// scaling and the user's icon theme effective in every QML control.
class ThemeIcons final : public qt::RustThemeIcons {
public:
  explicit ThemeIcons(QObject *parent = nullptr);
  QVariantMap names() const { return getNames(); }
};
} // namespace uq
