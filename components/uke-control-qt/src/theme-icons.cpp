// SPDX-License-Identifier: MIT
#include "theme-icons.hpp"
#include <KIconLoader>

namespace uq {
ThemeIcons::ThemeIcons(QObject *parent) : qt::RustThemeIcons(parent) {
  connect(KIconLoader::global(), &KIconLoader::iconChanged, this,
          &ThemeIcons::refresh);
  refresh();
}
} // namespace uq
