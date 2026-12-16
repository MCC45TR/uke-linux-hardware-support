// SPDX-License-Identifier: MIT
#pragma once
#include <adwaita.h>

namespace uke::gtkui {
bool can_offer_encryption();
void review_encryption(GtkWidget *parent);
}
