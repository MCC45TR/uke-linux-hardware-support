// SPDX-License-Identifier: MIT
#pragma once
#include <adwaita.h>
#include <string>
#include <vector>
namespace uke::gtkui {
struct Tool {
  int section;
  std::string title;
  std::vector<std::string> command;
  bool review = false;
  std::string description{};
};
const std::vector<Tool>& tools();
void add_tools(GtkWidget *parent, GtkWidget *box, int section, bool fixture, bool restricted);
void file_button(GtkWidget *row, GtkWidget *entry, bool save);
void color_button(GtkWidget *row, GtkWidget *entry);
}
