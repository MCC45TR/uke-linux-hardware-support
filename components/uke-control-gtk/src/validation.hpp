// SPDX-License-Identifier: MIT
#pragma once
#include "client-access.hpp"
#include <gio/gio.h>
#include <algorithm>
#include <stdexcept>

namespace uke::gtkui {
inline client::Plan checked_plan(const std::string &id,const client::Values &values) {
  auto request = client::plan(id, values);
  if (id == "charge.thresholds" &&
      std::stoul(request.values.at("start")) >= std::stoul(request.values.at("end")))
    throw std::invalid_argument("Start charging below the stop threshold.");
  if (id == "charge.night-schedule") {
    const auto &time = request.values.at("wake");
    auto digit = [](char c){return c >= '0' && c <= '9';};
    if (!time.empty() && (time.size()!=5 || time[2]!=':' || !digit(time[0]) || !digit(time[1]) ||
        !digit(time[3]) || !digit(time[4]) || time.substr(0,2)>"23" || time.substr(3)>"59"))
      throw std::invalid_argument("Use a local wake time in HH:MM or leave it empty.");
  }
  if (id == "sensors.sample") {
    const auto &source = request.values.at("source");
    if (source.empty() || source.size()>256 || source[0]=='-' ||
        source.find_first_not_of("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789/_.:-")!=std::string::npos)
      throw std::invalid_argument("Select a source from the sensor inventory.");
  }
  return request;
}
}

namespace uke::gtkui {
// The 3.82.3 frontend-request parameter table predates the channel rename.
// Its accepted legacy value is translated to Dev by the backend. Keep the
// reviewed plan, saved settings and all user-facing choices canonical.
inline frontend::LaunchResult launch_reviewed(const client::Plan &request) {
  const auto plan = checked_plan(request.action_id, request.values);
  if ((plan.action_id != "channel.set" && plan.action_id != "channel.preview") ||
      plan.values.at("channel") != "dev")
    return frontend::launch_terminal(plan.action_id, plan.values, true);
  if (!geteuid() || plan.presentation != client::Presentation::terminal)
    return {false,"Use a normal desktop session."};
  const char *helper="/usr/libexec/uke-control/frontend-request";
  const char *id=plan.action_id.c_str();
  GSubprocess *child=nullptr;
  if(!access("/usr/bin/gnome-terminal",X_OK))
    child=g_subprocess_new(G_SUBPROCESS_FLAGS_NONE,nullptr,"/usr/bin/gnome-terminal","--wait","--",
                           helper,id,"channel=unstable",nullptr);
  else if(!access("/usr/bin/konsole",X_OK))
    child=g_subprocess_new(G_SUBPROCESS_FLAGS_NONE,nullptr,"/usr/bin/konsole","--separate","-e",
                           helper,id,"channel=unstable",nullptr);
  if(!child) return {false,"No supported terminal was available."};
  g_object_unref(child);
  return {true,{}};
}
}
