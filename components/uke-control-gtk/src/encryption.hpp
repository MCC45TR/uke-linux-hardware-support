// SPDX-License-Identifier: MIT
#pragma once
#include <adwaita.h>

namespace uke::gtkui {
bool can_offer_encryption();
bool encrypted_root();
void review_encryption(GtkWidget *parent);
}
