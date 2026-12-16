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

// Borrowed data for the Rust UI. Execution stays with the existing client.
struct UkeGtkToolRow {
  int section;
  const char *group;
  const char *title;
  const char *detail;
  bool review;
};
extern "C" void uke_gtk_about(GtkWidget *);
extern "C" void uke_gtk_news(GtkWidget *);
extern "C" void uke_gtk_limits(GtkWidget *, GtkWidget *, GtkWidget *);
extern "C" void uke_gtk_tools(GtkWidget *,GtkWidget *,int,const UkeGtkToolRow *,size_t,bool,bool,
                               void (*)(GtkWidget *,size_t,bool,bool));
