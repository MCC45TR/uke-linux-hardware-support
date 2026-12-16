// SPDX-License-Identifier: MIT
#include "sections.hpp"
#include "validation.hpp"
#include <fstream>
#include <iostream>
#include <set>

using namespace uke::client;
using uke::gtkui::checked_plan;
static void check(bool condition,const std::string &message) {
  if (!condition) throw std::runtime_error(message);
}

static void reject(const char *id,const Values &values) {
  try { checked_plan(id,values); }
  catch(const std::invalid_argument &) { return; }
  throw std::runtime_error(std::string("Invalid parameters accepted for ")+id);
}

int main(int argc,char **argv) try {
  if (argc!=2) return 1;
  std::ifstream inventory(argv[1]);
  std::set<std::string> expected,compiled;
  for (std::string name;std::getline(inventory,name);) expected.insert(name);
  check(!expected.empty(),"Missing Qt action baseline");
  for (const auto &a:actions()) {
    compiled.insert(a.id);
    if(!a.inspect.empty()) action(a.inspect);
    if(!a.preview.empty()) action(a.preview);
    check(!a.arguments.empty(),a.id);
    if (a.presentation == Presentation::capture)
      check(a.effect == Effect::read && a.access!=Access::root && a.timeout_seconds,a.id);
    for (auto &arg:a.arguments) {
      auto start=arg.find('{');
      if(start!=arg.npos){
        auto end=arg.find('}',start+1);
        check(end!=arg.npos && defaults(a).contains(arg.substr(start+1,end-start-1)),a.id);
      }
    }
  }
  for(auto &id:expected) check(compiled.contains(id),"Missing action "+id);
  for(auto &section:uke::gtkui::sections)
    for(auto &id:section.ids) action(id);
  check(checked_plan("sensors.inventory",{}).argv==std::vector<std::string>{
      "/usr/bin/uke-control","--json","sensors","inventory","--include-desktop"},"sensor inventory");
  check(checked_plan("sensors.sample",{{"source","hwmon3/temp1_input"}}).argv.back()=="hwmon3/temp1_input","sample");
  check(checked_plan("charge.thresholds",{{"start","70"},{"end","80"}}).argv.back()=="80","thresholds");
  check(checked_plan("charge.night-schedule",{{"mode","on"},{"wake","07:30"}}).argv.back()=="07:30","wake");
  check(checked_plan("channel.set",{{"channel","dev"}}).argv.back()=="dev","Dev");
  reject("charge.thresholds",{{"start","81"},{"end","80"}});
  reject("charge.night-schedule",{{"mode","on"},{"wake","25:00"}});
  reject("sensors.sample",{{"source","--help"}});
  reject("channel.set",{{"channel","unstable"}});
  reject("channel.set",{{"channel","test"}});
  std::cout << compiled.size() << " actions, Qt baseline and guarded plans passed\n";
  return 0;
} catch(const std::exception &e) {
  std::cerr<<e.what()<<"\n";
  return 1;
}
