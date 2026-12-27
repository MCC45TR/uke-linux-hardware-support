// SPDX-License-Identifier: MIT
#include "settings.hpp"
#include <KLocalizedString>
namespace uq {
const QList<Topic> &settingTopics() {
  static const QList<Topic> topics{
    {"manager-overview",i18n("Performance overview"),i18n("Monitor CPU, memory and disk activity together."),"utilities-system-monitor",9,{},{}},
    {"charging",i18n("Battery and charging"),i18n("Set charging limits and check battery health."),"battery-charging",1,{"kernel.charging","charge.night-status","battery.status","battery.cells","battery.health","battery.protocol","charge.protocols","overview.sleep","wake.status","kernel.charging-observations"},{"charge.limit","charge.mode","wake.set","wake.apply"}},
    {"display",i18n("Display settings"),i18n("Adjust brightness, colors and refresh rate."),"video-display",2,{"desktop.plasma"},{"desktop.brightness","desktop.rotation","display.vrr-set"}},
    {"flashlight",i18n("Flashlight"),i18n("Turn on the flashlight or adjust its brightness."),"camera-flash",2,{"flashlight.status"},{}},
    {"led",i18n("Notification light"),i18n("Choose the color, blink pattern and duration."),"preferences-desktop-color",2,{"led.status"},{"led.auto","led.color","led.test"}},
    {"usb",i18n("USB connection"),i18n("Manage connected devices and data transfer."),"drive-removable-media-usb",3,{"kernel.dock","usb.status","display.profiles","display.bits","display.compression"},{"usb.role","usb.power","display.lanes","display.compression-set","display.profile","cdc.persistent"}},
    {"remote-desktop",i18n("Remote desktop"),i18n("Share your Plasma desktop for a limited time."),"preferences-desktop-remote-desktop",3,{},{}},
    {"face-unlock",i18n("Face unlock"),i18n("Enroll or remove your face for the Plasma lock screen."),"edit-image-face-detect-symbolic",6,{},{}},
    {"infrared",i18n("Infrared test"),i18n("Send a single NEC test signal."),"network-wireless",3,{},{}},
    {"nfc",i18n("NFC tags"),i18n("View tag contents with a connected reader."),"network-wireless",3,{"kernel.tag"},{}},
    {"ethernet",i18n("Ethernet"),i18n("Select and configure a wired network connection."),"network-wired",3,{}, {"ethernet.status","ethernet.profile"}},
    {"sound",i18n("Audio output and microphone"),i18n("Choose a speaker, headphones or microphone."),"audio-input-microphone",4,{"microphone.status","overview.audio"},{"microphone.select"}},
    {"immersive-media",i18n("Dolby Vision and Dolby Atmos"),i18n("Check and play files on this device."),"multimedia-player",4,{},{}},
    {"hdr-conversion",i18n("HDR to SDR conversion"),i18n("Save HDR video in SDR format."),"video-x-generic",4,{},{}},
    {"storage",i18n("Storage"),i18n("Check free space and disk partitions."),"drive-harddisk",5,{"overview.storage"},{}},
    {"memory",i18n("Memory and swap"),i18n("Check RAM and swap usage."),"cpu",5,{"overview.workload","swap.status"},{"swap.set","swap.apply"}},
    {"local-ai",i18n("Local AI"),i18n("Generate responses with a GGUF model on this device."),"cpu",5,{},{}},
    {"updates",i18n("Software updates"),i18n("Check for updates or change the update channel."),"system-software-update",6,{"channel.status"},{"update.preview","update.apply","channel.set"}},
    {"fex-apps",i18n("x86 application shortcuts"),i18n("Add FEX applications to the Plasma menu."),"application-x-executable",6,{},{}},
    {"changelog",i18n("What’s new"),i18n("Read about changes in Uke Control and kernel releases."),"document-preview",6,{},{}},
    {"splash",i18n("Startup screen"),i18n("Preview the startup screen and review the last update."),"system-reboot",6,{},{}},
    {"kernel",i18n("Kernel and boot"),i18n("Check the running kernel and the next boot slot."),"system-reboot",9,{"update.status"},{"boot.set-slot"}},
    {"about",i18n("Device information"),i18n("View hardware, camera and firmware information."),"dialog-information",6,{"hardware.status"},{}},
    {"about-uke",i18n("About Uke Control"),i18n("View the application version and license."),"dialog-information",6,{},{}},
    {"support",i18n("Support reports"),i18n("Choose a topic and save a report to this device."),"document-save",7,{}, {"diagnostics.collect","report.collect","support.export"}},
    {"snapshots",i18n("Saved measurements"),i18n("Save a component’s status or compare two records."),"document-properties",7,{}, {"snapshot.save","snapshot.save-all","snapshot.compare"}},
    {"system-errors",i18n("System errors"),i18n("Check errors and warnings from the last three boots."),"dialog-warning",8,{},{}},
    {"recovery",i18n("Recovery and maintenance"),i18n("Review pending tasks and disk maintenance options."),"security-high",8,{"overview.recovery"},{"channel.sync-preview","channel.sync","resize.check","resize.prepare","singleboot.wizard","multiboot.wizard"}},
    {"cpu",i18n("Processor (CPU)"),i18n("Monitor core frequencies and CPU load."),"cpu",9,{},{}},
    {"gpu",i18n("Graphics processor (GPU)"),i18n("Check temperature, clock speed and frequency limits."),"video-display",9,{},{}},
    {"thermal",i18n("Temperature and sleep"),i18n("Check temperatures and what woke the device."),"preferences-system-power-management",9,{},{}},
    {"profiles",i18n("Application profiles"),i18n("Set CPU and memory limits for a running application."),"configure",9,{},{}},
    {"diagnostics",i18n("Kernel diagnostics"),i18n("Check kernel support and changes to settings."),"utilities-system-monitor",9,{},{}},
    {"sensors",i18n("Sensors"),i18n("Choose a sensor to plot its readings."),"utilities-system-monitor",9,{}, {"sensors.once","sensors.watch"}}
  };
  return topics;
}
QVariantMap topicMap(const Topic &t) {
  QVariantList changes;
  for(const auto &id:t.changes) {
    try {
      const auto &a=action(id.toStdString());
      changes << QVariantMap{{"id",id},{"title",friendlyTitle(a)},{"read",a.effect==Effect::read}};
    }
    catch(const std::exception &) {} // An older installed SDK does not invent a command.
  }
  return {{"id",t.id},{"title",t.title},{"description",t.subtitle},{"icon",t.icon},{"area",t.area},{"changes",changes}};
}
} // namespace uq
