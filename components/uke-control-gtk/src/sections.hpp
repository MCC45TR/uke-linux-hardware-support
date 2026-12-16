// SPDX-License-Identifier: MIT
#pragma once
#include <string>
#include <vector>
namespace uke::gtkui {
struct Section {
  const char *title;
  const char *icon;
  const char *summary;
  std::vector<std::string> ids;
};
inline const std::vector<Section> sections{
    {"Status", "computer-symbolic", "Device overview, hardware and firmware.",
     {"status","capabilities","overview.all","hardware.status","firmware.status","overview.hardware","overview.camera"}},
    {"Battery & charging", "battery-symbolic", "Battery health, charging limits, overnight charging and power sources.",
     {"overview.battery","battery.status","battery.health","battery.cells","battery.protocol","overview.charge",
      "charge.status","charge.settings","charge.thresholds","charge.night-status","charge.night-schedule","charge.night",
      "charge.capabilities","charge.admission","charge.modes","charge.plan","charge.mode","charge.limit","charge.notifications",
      "charge.protection","charge.protection-status","charge.protocols","charge.protocol-inspect","charge.temporary-preview",
      "charge.review","charge.restore-current","charge.enable-cap80","charge.apply-cap80","charge.moisture-enable"}},
    {"Display & rotation", "video-display-symbolic", "Brightness, tablet orientation, colour depth, refresh rate and external displays.",
     {"overview.display","desktop.status","desktop.rotation-tablet","desktop.rotation","desktop.brightness",
      "display.vrr-status","display.vrr-configured","display.vrr-set","display.bits","display.profiles",
      "display.plan-rgb8","display.plan-rgb10","display.compression","display.lanes","display.profile","display.compression-set","display.sensor"}},
    {"Flashlight & LED", "weather-clear-symbolic", "Torch intensity, automatic notifications, light colour and tests.",
     {"flashlight.status","flashlight.state","flashlight.level","led.status","led.auto","led.color","led.test"}},
    {"USB & networking", "network-wired-symbolic", "USB roles, power policy, external docks, serial and Ethernet.",
     {"overview.usb","usb.status","usb.role","usb.power","usb.transition-status","usb.transition-recover","usb.watch",
      "cdc.session","cdc.persistent","ethernet.status","ethernet.profile"}},
    {"NFC & sensors", "network-wireless-symbolic", "Tag information, sensor inventory, individual samples and timed observations.",
     {"overview.nfc","nfc.status","nfc.state","overview.sensors","sensors.inventory","sensors.sample","sensors.list","sensors.once","sensors.watch"}},
    {"Sound & video", "audio-speakers-symbolic", "Output routing, microphone streams, automatic gain, playback and HDR conversion.",
     {"overview.audio","microphone.status","microphone.streams","microphone.select","microphone.processing.status",
      "microphone.processing.verify","microphone.processing.select","microphone.processing.agc"}},
    {"Storage & memory", "drive-harddisk-symbolic", "Linux root encryption, partition inventory, swap and storage tasks.",
     {"overview.storage","inventory","inventory.refresh","roots.list","roots.inspect","swap.status","swap.set","swap.apply","resize.check","resize.prepare"}},
    {"Kernel Manager", "utilities-system-monitor-symbolic", "CPU, GPU, memory, thermals, power and boot slots.",
     {"overview.workload","overview.sleep","wake.status","wake.set","wake.apply","update.status","boot.slot-preview","boot.set-slot"}},
    {"Applications", "application-x-executable-symbolic", "Application launch profiles, local inference and Android integration.",{}},
    {"System & updates", "software-update-available-symbolic", "Signed packages, update channels and release history.",
     {"channel.status","overview.updates","update.preview","update.apply","channel.preview","channel.set","channel.sync-preview","channel.sync","channel.private-status"}},
    {"Support & recovery", "document-save-symbolic", "Read boot errors, compare snapshots and inspect recovery options.",
     {"overview.recovery","snapshot.save","snapshot.save-all","snapshot.compare","diagnostics.collect","diagnostics.collect-root",
      "report.collect","support.export","report.publish","singleboot.status","singleboot.preview","singleboot.wizard",
      "multiboot.status","multiboot.preview","multiboot.wizard"}},
    {"Advanced", "applications-engineering-symbolic", "Search all Uke Control actions, including specialist and attended tests.",{}}};
}
