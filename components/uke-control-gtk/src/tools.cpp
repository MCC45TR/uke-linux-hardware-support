// SPDX-License-Identifier: MIT
#include "tools.hpp"
#include "client-access.hpp"
#include <json/json.h>
#include <algorithm>
#include <charconv>
#include <filesystem>
#include <fstream>
#include <functional>
#include <memory>
#include <sstream>
#include <stdexcept>
#include <sys/stat.h>
#include <unistd.h>

namespace uke::gtkui {
namespace {
using Args = std::vector<std::string>;
namespace fs = std::filesystem;
const std::string dir = "/usr/libexec/uke-control-gtk/";
const std::string ctl = "/usr/bin/uke-control";
const std::string pk = "/usr/bin/pkexec";
const std::string settings = "/usr/bin/gnome-control-center";
const std::string audio = "/usr/bin/pactl";
const std::string profile = "/usr/bin/powerprofilesctl";
const std::string bin = "/usr/bin/";
const std::string report = dir + "uke-kernel-status";
const std::string info = dir + "kernel-information";
const std::string waydroid = dir + "waydroid-installer";
const std::string session = dir+"session-settings";
const std::string shader = bin+"uke-shader-cache";
const std::string ukectl = bin+"ukectl";

void clicked(GtkWidget *button, std::function<void()> call) {
  using Handler = std::function<void()>;
  g_signal_connect_data(button,"clicked",G_CALLBACK(+[](GtkButton*,gpointer data){
    (*static_cast<Handler*>(data))();
  }),new Handler(std::move(call)),+[](gpointer p,GClosure*){delete static_cast<Handler*>(p);},G_CONNECT_DEFAULT);
}

GtkWidget *paragraph(GtkWidget *body,const std::string &text) {
  auto *label = gtk_label_new(text.c_str());
  gtk_label_set_xalign(GTK_LABEL(label),0);
  gtk_label_set_wrap(GTK_LABEL(label),true);
  gtk_label_set_wrap_mode(GTK_LABEL(label),PANGO_WRAP_WORD_CHAR);
  gtk_label_set_selectable(GTK_LABEL(label),true);
  gtk_box_append(GTK_BOX(body),label);
  return label;
}

std::string one_line(const char *path) {
  std::ifstream stream(path);
  std::string text;
  std::getline(stream,text);
  return text;
}

std::string transmitter() {
  std::string selected;
  for (const auto &entry : fs::directory_iterator("/sys/class/lirc")) {
    auto name=entry.path().filename().string();
    if (!name.starts_with("lirc") || name.size()<5 || name.find_first_not_of("0123456789",4)!=name.npos) continue;
    std::error_code ec;
    if (fs::canonical(entry.path()/"device/device/driver",ec)!="/sys/bus/spi/drivers/ir-spi") continue;
    auto path="/dev/"+name;
    struct stat st{};
    if (lstat(path.c_str(),&st) || !S_ISCHR(st.st_mode) || st.st_uid || (st.st_mode&0002)) continue;
    if (!selected.empty()) throw std::runtime_error("Multiple IR transmitters found.");
    selected=path;
  }
  if (selected.empty()) throw std::runtime_error("No compatible infrared transmitter.");
  return selected;
}

std::string generation() {
  std::ifstream stream("/run/uke-boot-selector/status");
  std::string line;
  Args lines;
  while (lines.size()<10 && std::getline(stream,line)) lines.push_back(line);
  if (lines.size()!=9 || lines[0]!="uke-boot-selector-v1" ||
      lines[2]!=one_line("/proc/sys/kernel/random/boot_id") || lines[2].empty() ||
      lines[8].empty() || lines[8].find_first_not_of("0123456789")!=line.npos)
    throw std::runtime_error("No boot selection record for the current boot.");
  return lines[8];
}
}

const std::vector<Tool>& tools() {
  static const std::vector<Tool> entries{
    {0,"Device information",{settings,"about"}},
    {0,"Keyboard & typing",{settings,"keyboard"}},
    {0,"On-screen keyboard & accessibility",{settings,"universal-access"}},
    {0,"Login & authentication",{settings,"users"}},
    {1,"Battery history",{"@history"}},
    {1,"Charging controller",{pk,info,"charging"}},
    {1,"Charging observations",{pk,info,"charging-observations"}},
    {1,"Power profiles",{profile,"list"}},
    {1,"Change power profile",{profile,"set","?Profile|balanced|power-saver|performance"},true},
    {1,"GNOME power preferences",{settings,"power"}},
    {2,"Monitors, resolution & scaling",{settings,"display"}},
    {2,"Colour calibration",{settings,"color"}},
    {2,"Panel white balance",{bin+"cat","/sys/module/panel_xiaomi_o82/parameters/white_balance"},false,
      "Red, blue, ambient adjustment (0 or 1) and strength. Values are percentages."},
    {2,"Adjust white balance",{pk,dir+"display-white-balance","?Red (0–100)#percent","?Blue (0–100)#percent","?Ambient adjustment|0|1","?Strength (0–100)#percent"},true,
      "The device checks support for ambient adjustment and saves verified settings for the next boot."},
    {2,"Display resource usage",{pk,info,"display-resources"}},
    {2,"Wet touch filter",{pk,dir+"wet-touch-filter","?Enabled|1|0"},true,
      "Use the supported touchscreen driver. 1 enables the filter and 0 disables it."},
    {2,"Cast to a wireless display",{bin+"gnome-network-displays"},true,
      "Choose a receiver and approve the screen selection through GNOME."},
    {2,"Night Light",{settings,"night-light"}},
    {2,"Match refresh rate to video",{bin+"systemd-run","--user","--wait","--collect","--quiet",
      "--service-type=exec","--expand-environment=no","--description=Uke video refresh matching",
      "--unit=uke-content-refresh-playback.service","--property=KillMode=mixed","--property=TimeoutStopSec=20s",
      "--property=StandardOutput=null","--property=StandardError=null","--setenv=WAYLAND_DISPLAY",
      "--setenv=DBUS_SESSION_BUS_ADDRESS",ukectl,"display","content-refresh","--input-grace","3","play","?Video#file"},true},
    {3,"GNOME notifications",{settings,"notifications"}},
    {3,"Notification light rule",{ukectl,"led","notifications","status"}},
    {3,"Preview notification light",{ukectl,"led","notifications","preview"},true},
    {3,"Edit notification light",{ukectl,"led","notifications","set","?Enabled|on|off","?Pattern|steady|blink|breathe",
      "?Colour|accent|#3584e4|#26a269|#ffbe6f|#c061cb|#ed333b|#ffffff","?Brightness|4|1|2|3|5|6|7|8","?Seconds|3|1|2|4|5|6|7|8|9|10"},true},
    {4,"Connected dock",{pk,info,"dock"}},
    {4,"Network interfaces",{settings,"network"}},
    {4,"Wi-Fi",{settings,"wifi"}},
    {4,"Bluetooth",{settings,"bluetooth"}},
    {4,"Remote desktop",{settings,"system","remote-desktop"},true,
      "Use the sharing and permission controls provided by GNOME."},
    {4,"USB data protection",{dir+"usb-protection","status"}},
    {4,"Change USB data protection",{pk,dir+"usb-protection","set","@usb","?Policy|00|10|01|11"},true,
      "First digit controls lock-screen restrictions. Second digit controls charge-only mode. USB devices may disconnect."},
    {5,"Built-in NFC tag",{pk,info,"tag"}},
    {5,"Start NFC reader service",{bin+"systemctl","start","neard.service"},true},
    {5,"Scan external NFC reader",{dir+"read-ndef"},true,
      "Attach a supported USB reader and hold a tag nearby for up to 30 seconds. Links stay closed."},
    {5,"Infrared transmitter",{bin+"ir-ctl","--device","@ir","--scancode","?NEC code#hex"},true,
      "Send one NEC signal using the fitted transmitter. Enter four hexadecimal digits."},
    {6,"Audio output devices",{audio,"list","short","sinks"}},
    {6,"Audio input devices",{audio,"list","short","sources"}},
    {6,"Playback and recording priorities",{session,"audio"}},
    {6,"Active playback streams",{audio,"list","short","sink-inputs"}},
    {6,"Move playback stream",{audio,"move-sink-input","?Stream index#range","?Sink name#id"},true},
    {6,"Select audio input",{audio,"set-default-source","?Source name#id"},true},
    {6,"Select audio output",{audio,"set-default-sink","?Sink name#id"},true},
    {6,"Stream routing & volume",{settings,"sound"}},
    {6,"Audio monitoring",{ctl,"audio","monitor","?Source serial#number","?Sink serial#number"},true},
    {6,"PipeWire devices",{bin+"wpctl","status","-n"}},
    {6,"Inspect video",{ctl,"--json","media","inspect","?Video#file"}},
    {6,"Dolby Vision & Atmos playback",{ctl,"media","play","?Video#file","?Video mode|auto|sdr|off","?Sound|stereo|headphones|off"},true},
    {6,"Convert HDR video to SDR",{ctl,"video","hdr-to-sdr","?Input#file","?New MKV or WebM#save"},true},
    {6,"Convert HDR with Iris H.264",{ctl,"video","hdr-to-sdr","?Input#file","?New MKV#save","--iris-h264","?Bitrate in kbit/s#number"},true},
    {7,"Partition tools",{bin+"gnome-disks"},true},
    {7,"Archive a directory",{ctl,"io-budget","archive","--limits","?Read MB/s#number","?Write MB/s#number","2048","1024","--","?Source#folder","?New archive#save"},true},
    {7,"Copy with I/O limits",{ctl,"io-budget","copy","--limits","?Read MB/s#number","?Write MB/s#number","2048","1024","--","?Source#file","?New file#save"},true},
    {7,"Storage queue & usage",{report,"storage"}},
    {7,"Sample UFS events",{ukectl,"hardware","ufs-health","sample","1000","--json"}},
    {7,"Memory & swap usage",{report,"memory"}},
    {7,"Memory and storage settings",{dir+"resource-status"}},
    {7,"Transparent huge page support",{ctl,"--json","thp","status"}},
    {8,"Kernel overview",{report}},
    {8,"Processor",{report,"cpu"}},
    {8,"Graphics",{report,"gpu"}},
    {8,"CPU & GPU frequencies",{dir+"frequency-status"}},
    {8,"Temperature & cooling",{report,"thermal"}},
    {8,"Application profiles",{report,"profiles"}},
    {8,"Running application limits",{dir+"application-status"},false,
      "Choose a running application to manage its CPU share and memory limit."},
    {8,"Kernel diagnostics",{report,"diagnostics"}},
    {8,"CPU hardware policy",{pk,"/usr/libexec/uke-control/hardware-policy","cpu","?Policy|on|off"},true},
    {8,"Display stream compression policy",{pk,"/usr/libexec/uke-control/hardware-policy","dsc","?Policy|on|off"},true},
    {8,"Power and latency policy",{ctl,"--json","pm-qos","status"}},
    {8,"Runtime settings",{dir+"resource-status"}},
    {8,"Boot menu status",{bin+"cat","/run/uke-boot-selector/status"}},
    {8,"Boot menu settings",{pk,dir+"boot-selector-settings","@generation","?Mode|menu|cover","?Preferred|fedora|android",
      "?Timeout (0–60 s)#timeout","?Remember selection|0|1","?Cover closed|fedora|android"},true,
      "Available on a compatible multiboot installation. Review all boot choices before applying."},
    {9,"Waydroid installation status",{waydroid,"status"}},
    {9,"Install Waydroid",{pk,waydroid,"start","?Android image|VANILLA|GAPPS"},true,
      "Install Android and its integration packages. The installation continues in the background. Use status to inspect progress."},
    {9,"Open Android",{bin+"waydroid","show-full-ui"},true},
    {9,"Read Android GSF ID",{pk,waydroid,"google-id"},true,
      "For Google registration only. Close this dialog to discard the identifier."},
    {9,"Open Google device registration",{bin+"xdg-open","https://www.google.com/android/uncertified"},true,
      "Open Google's registration page in your browser. No device information is sent by Uke Control."},
    {9,"FEX application",{bin+"FEX","?Application#file"},true},
    {9,"FEX with Vulkan",{bin+"uke-fex-vulkan","--","?Application#file"},true},
    {9,"FEX menu shortcut",{session,"shortcut","?Operation|create|remove","?Launcher|FEX|Vulkan","?Application#file"},true},
    {9,"CPU boost shortcut",{session,"shortcut","?Operation|create|remove","cpu","?Boost percent|5|10|20|30|40","?Duration in ms|100|500|1000|2000|5000","?Application#program"},true},
    {9,"Large page shortcut",{session,"shortcut","?Operation|create|remove","thp","?Policy|advised|off","?Application#program"},true},
    {9,"CPU boost",{ctl,"cpu-boost","run","?Boost percent|5|10|20|30|40","?Duration in ms|100|500|1000|2000|5000","--","?Application#program"},true},
    {9,"Large page policy",{ctl,"thp","run","?Policy|advised|off","--","?Application#program"},true},
    {9,"Run with an I/O budget",{ctl,"io-budget","run","--","?Application#program"},true},
    {9,"Pressure-aware background task",{bin+"uke-psi-background","--","?Application#program"},true},
    {9,"Flatpak apps & branches",{bin+"flatpak","list","--app","--columns=application:full,branch:full"}},
    {9,"Run Flatpak with a fresh shader cache",{shader,"--cold","--branch","?Branch#id","--size-mib","?Cache MiB#number","flatpak","?App ID#id","--"},true},
    {9,"Native shader cache shortcut",{shader,"--size-mib","?Cache MiB#number","shortcut","native","?Profile#id","--","?Application#program"},true},
    {9,"Flatpak shader cache shortcut",{shader,"--branch","?Branch#id","--size-mib","?Cache MiB#number","shortcut","flatpak","?App ID#id","--"},true},
    {9,"Preview native cache retention",{shader,"prune-generations","native","?Profile#id","?Keep#range"}},
    {9,"Apply native cache retention",{shader,"prune-generations","native","?Profile#id","?Keep#range","--apply"},true,"Review the preview first. Removes old inactive automatic caches."},
    {9,"Preview Flatpak cache retention",{shader,"--branch","?Branch#id","prune-generations","flatpak","?App ID#id","?Keep#range"}},
    {9,"Apply Flatpak cache retention",{shader,"--branch","?Branch#id","prune-generations","flatpak","?App ID#id","?Keep#range","--apply"},true,"Review the preview first. Removes old inactive automatic caches."},
    {9,"Ask a local model",{dir+"local-inference","?Compute|--cpu|--vulkan","?GGUF model#file","?Context|1024|512|2048|4096|8192",
      "?KV cache|f16|q8_0","?GPU layers|auto|all|0|4|8|12|16|20|24|32|48|64","?Prompt#prompt"},true,
      "Requires llama-server and a local GGUF model. Use auto for CPU. Only the selected model receives your prompt."},
    {10,"What's new",{"@news"}},
    {10,"Current boot health",{ctl,"--json","update","health","current"}},
    {10,"Previous boot health",{ctl,"--json","update","health","previous"}},
    {10,"Installed software",{bin+"gnome-software"}},
    {11,"Boot events",{ctl,"--json","diagnostics","boot-events"}},
    {11,"System errors",{bin+"journalctl","--no-pager","--boot","--priority=err","--lines=100"}},
    {11,"Previous boot errors",{bin+"journalctl","--no-pager","--boot=-1","--priority=err","--lines=100"}},
    {11,"Inspect a local report",{ctl,"--json","report","show","?Report#folder"}},
    {11,"Compare two reports",{ctl,"--json","report","compare","?Earlier#folder","?Later#folder"}},
  };
  return entries;
}

namespace {
void choose_file(GtkWidget *entry,const std::string &type) {
  auto *dialog=gtk_file_dialog_new();
  auto *parent=GTK_WINDOW(gtk_widget_get_root(entry));
  auto *target=GTK_WIDGET(g_object_ref(entry));
  g_object_set_data_full(G_OBJECT(dialog),"kind",g_strdup(type.c_str()),g_free);
  auto done=+[](GObject *source,GAsyncResult *result,gpointer data){
    auto *dialog=GTK_FILE_DIALOG(source);
    std::string kind=static_cast<const char *>(g_object_get_data(source,"kind"));
    GFile *file = kind=="save" ? gtk_file_dialog_save_finish(dialog,result,nullptr) :
        kind=="folder" ? gtk_file_dialog_select_folder_finish(dialog,result,nullptr) :
                         gtk_file_dialog_open_finish(dialog,result,nullptr);
    if (file) {
      if (char *path=g_file_get_path(file)) {
        gtk_editable_set_text(GTK_EDITABLE(data),path);
        g_free(path);
      }
      g_object_unref(file);
    }
    g_object_unref(data);
  };
  if(type=="save") gtk_file_dialog_save(dialog,parent,nullptr,done,target);
  else if(type=="folder") gtk_file_dialog_select_folder(dialog,parent,nullptr,done,target);
  else gtk_file_dialog_open(dialog,parent,nullptr,done,target);
  g_object_unref(dialog);
}

GtkWidget *picker(GtkWidget *entry,const std::string &type) {
  auto *button=gtk_button_new_from_icon_name("document-open-symbolic");
  gtk_widget_set_tooltip_text(button,"Browse");
  gtk_widget_set_valign(button,GTK_ALIGN_CENTER);
  clicked(button,[entry,type]{choose_file(entry,type);});
  return button;
}
struct Input {
  GtkWidget *widget;
  std::string type;
  Args choices;
  std::string value() const {
    if (!choices.empty()) return choices.at(gtk_drop_down_get_selected(GTK_DROP_DOWN(widget)));
    std::string v=gtk_editable_get_text(GTK_EDITABLE(widget));
    if (v.empty() || v.size()>4096 || v.find_first_of("\r\n")!=v.npos)
      throw std::invalid_argument("Enter a value in every field.");
    if (type=="prompt") {
      if (v.find_first_not_of(" \t")==v.npos) throw std::invalid_argument("Enter a prompt.");
      return v;
    }
    if (type=="number" || type=="range" || type=="timeout" || type=="percent") {
      unsigned n{};
      auto end=v.data()+v.size();
      auto parsed=std::from_chars(v.data(),end,n);
      if(parsed.ec!=std::errc() || parsed.ptr!=end || (type=="percent" && n>100) || (type=="timeout" ? n>60 : (type=="number" && !n)))
        throw std::invalid_argument("Check the numeric value and its range.");
    } else if (type=="hex") {
      if(v.size()!=4 || v.find_first_not_of("0123456789abcdefABCDEF")!=v.npos)
        throw std::invalid_argument("Enter exactly four hexadecimal digits.");
      return "nec:0x"+v;
    } else if(type=="devices") {
      if(v.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.:,-")!=v.npos)
        throw std::invalid_argument("Use comma-separated device names.");
    } else if(type=="id") {
      if(v.front()=='-' || v.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.:-")!=v.npos)
        throw std::invalid_argument("Enter one identifier.");
    } else {
      if(v.front()!='/') throw std::invalid_argument("Choose an absolute local path.");
      if(type=="save") {
        if(fs::exists(fs::symlink_status(v))) throw std::invalid_argument("Choose a new output name.");
      } else if(type=="folder" ? !fs::is_directory(v) : !fs::is_regular_file(v) ||
                (type=="program" && access(v.c_str(),X_OK)))
        throw std::invalid_argument("Check the selected file or folder.");
    }
    return v;
  }
};

Input field(GtkWidget *body, const std::string &spec) {
  auto end=spec.find_first_of("|#");
  auto *row=gtk_box_new(GTK_ORIENTATION_HORIZONTAL,8);
  gtk_box_append(GTK_BOX(body),row);
  auto *name=paragraph(row,spec.substr(1,end-1));
  gtk_widget_set_hexpand(name,true);
  Input input{};
  if(spec.at(end)=='|'){
    std::istringstream parts(spec.substr(end+1));
    auto *items=gtk_string_list_new(nullptr);
    std::string option;
    while(std::getline(parts,option,'|')){
      input.choices.push_back(option);
      gtk_string_list_append(items,option.c_str());
    }
    input.widget=gtk_drop_down_new(G_LIST_MODEL(items),nullptr);
    gtk_box_append(GTK_BOX(row),input.widget);
  } else {
    input.type=spec.substr(end+1);
    input.widget=gtk_entry_new();
    gtk_entry_set_max_length(GTK_ENTRY(input.widget),4096);
    gtk_box_append(GTK_BOX(row),input.widget);
    if(input.type=="number" || input.type=="timeout" || input.type=="percent" || input.type=="range")
      gtk_entry_set_input_purpose(GTK_ENTRY(input.widget),GTK_INPUT_PURPOSE_DIGITS);
    if(input.type=="file" || input.type=="folder" || input.type=="program" || input.type=="save")
      gtk_box_append(GTK_BOX(row),picker(input.widget,input.type));
  }
  gtk_accessible_update_property(GTK_ACCESSIBLE(input.widget),GTK_ACCESSIBLE_PROPERTY_LABEL,spec.substr(1,end-1).c_str(),-1);
  return input;
}

Args resolve(const Tool &tool,const std::vector<Input> &fields) {
  Args args=tool.command;
  if (args.size()>2 && args[1]=="/usr/libexec/uke-control/hardware-policy") {
    std::ifstream compatible("/sys/firmware/devicetree/base/compatible");
    std::string name;
    bool uke=false, sm=false;
    while (std::getline(compatible,name,'\0')) {
      uke |= name=="xiaomi,uke";
      sm |= name=="qcom,sm7675";
    }
    auto active=one_line("/sys/module/msm/parameters/uke_dsi_dsc_sharing");
    bool supported = args[2]=="dsc" ? (active=="Y" || active=="N") :
        one_line("/sys/devices/system/cpu/cpu0/online")=="1" &&
        fs::exists("/sys/devices/system/cpu/cpu3/cpu_capacity") &&
        fs::exists("/sys/devices/system/cpu/cpu3/online");
    if (!uke || !sm || !supported) throw std::runtime_error("This kernel does not advertise the requested Uke hardware policy.");
  }
  size_t index=0;
  for (auto &value:args) {
    if(value.starts_with("?")) value=fields.at(index++).value();
    else if(value=="@ir") value=transmitter();
    else if(value=="@generation") value=generation();
    else if(value=="@usb"){
      if(!access("/usr/libexec/uke-control-qt/usb-protection",X_OK))
        throw std::invalid_argument("Use the existing Plasma USB policy owner on this system.");
      const char *path="/var/lib/uke-usb-policy/options";
      value=fs::exists(path) ? one_line(path) : "00";
      if(value.size()!=2 || value.find_first_not_of("01")!=value.npos)
        throw std::invalid_argument("Could not verify the saved USB policy.");
    }
  }
  if(args.size()==6 && args[1]==dir+"display-white-balance")
    return {pk,args[1],args[2]+","+args[3]+","+args[4]+","+args[5]};
  if(args[0]==dir+"local-inference") {
    if(args[1]=="--cpu" && args[5]!="auto") throw std::invalid_argument("Choose auto for CPU.");
    args.pop_back(); // The prompt is delivered on stdin, never via the command line.
  }
  return args;
}

void open_tool(GtkWidget *parent,Tool tool,bool restricted);
void offer(GtkWidget *box,Tool tool) {
  auto *button=gtk_button_new_with_label(tool.title.c_str());
  clicked(button,[button,tool]{open_tool(GTK_WIDGET(gtk_widget_get_root(button)),tool,false);});
  gtk_box_append(GTK_BOX(box),button);
}

void hardware_options(GtkWidget *body, const Json::Value &data) {
  if(data.isObject() && data["audio_revision"].isString()){
    offer(body,{6,"Edit audio priorities",{session,"audio",data["audio_revision"].asString(),
      "?Playback priority#devices","?Recording priority#devices","?Output delay in ms#range","?Input delay in ms#range","?Wait for idle|false|true"},true,
      "Enter up to 32 comma-separated sink or source names in priority order. Use - for none. Delays are 0–5000 ms. Sign in again after saving."});
    return;
  }
  if(data.isObject() && data["applications"].isArray()){
    for(const auto &app:data["applications"]){
      if(!app["invocation"].isString() || !app["fingerprint"].isString()) continue;
      offer(body,{8,app["title"].asString()+" · "+app["unit"].asString(),
        {dir+"application-control",app["unit"].asString(),app["invocation"].asString(),app["fingerprint"].asString(),
        "?Profile|normal|priority|background|limited"},true,
        "Only this running application changes. Limited sets a 50% CPU quota and a 1 GiB memory threshold. Refresh after applying."});
    }
    return;
  }
  if(data.isObject() && data.isMember("devices")) {
    for (const auto &device : data["devices"]) {
      if(!device["writable"].asBool()) continue;
      auto kind=device["kind"].asString(), name=device["name"].asString();
      for(auto field:{"minimum","maximum","governor"}){
        std::string options="?New value";
        for(const auto &value:device[std::string(field)=="governor" ? "governors" : "frequencies"])
          options+="|"+value.asString();
        if(options.find('|')==options.npos) continue;
        offer(body,{8,kind+" · "+name+" · "+field+" ("+device[field].asString()+")",
          {pk,dir+"frequency-control",kind,name,field,device["minimum"].asString(),
           device["maximum"].asString(),device["governor"].asString(),options},true,
          "Runtime only. The driver verifies available values and the current limits before writing."});
      }
    }
  } else if (data.isArray()) {
    for (const auto &item : data) {
      if(!item["writable"].asBool() || item["status"]!="available" || item["path"].asString().empty()) continue;
      std::string request="?New value";
      for(const auto &value:item["choices"]) request+="|"+value.asString();
      if(item["choices"].empty()) request="?New value#range";
      auto value=item["value"].asString();
      auto note=item["choices"].empty() ?
        "Range "+item["minimum"].asString()+" to "+item["maximum"].asString()+" "+item["unit"].asString()+". " : "";
      offer(body,{8,item["title"].asString()+" ("+value+")",
        {pk,dir+"resource-control",item["id"].asString(),value,item["path"].asString(),request},
        true,note+"The kernel helper checks the current value before applying a runtime change."});
    }
  }
}

struct Job {
  GtkWidget *body;
  GtkWidget *status;
  GtkWidget *button;
  GSubprocess *process;
  bool options;
  GtkWidget *cancel;
  std::string output;
  ~Job(){g_object_unref(process);g_object_unref(body);}
  void finish(bool ok){
    if(cancel) gtk_box_remove(GTK_BOX(body),cancel);
    gtk_widget_set_sensitive(button,true);
    gtk_label_set_text(GTK_LABEL(status),ok ? "Request completed. Check the current state after changes." :
                       "Request did not complete. Check device support and authorization.");
    Json::Value doc;
    std::istringstream input(output);
    if(Json::parseFromStream(Json::CharReaderBuilder{},input,&doc,nullptr)){
      if(ok && options) hardware_options(body,doc);
      output=doc.toStyledString();
    }
    auto *valid=g_utf8_make_valid(output.data(),output.size());
    if(*valid) gtk_widget_add_css_class(paragraph(body,valid),"monospace");
    g_free(valid);
  }
  static void next(Job *job) {
    auto *stream=g_subprocess_get_stdout_pipe(job->process);
    g_input_stream_read_bytes_async(stream,8192,G_PRIORITY_DEFAULT,nullptr,
      +[](GObject *stream,GAsyncResult *result,gpointer data){
        auto *job=static_cast<Job*>(data);
        auto *bytes=g_input_stream_read_bytes_finish(G_INPUT_STREAM(stream),result,nullptr);
        if(bytes && g_bytes_get_size(bytes)){
          if(job->output.size()<256*1024) {
            job->output.append(static_cast<const char*>(g_bytes_get_data(bytes,nullptr)),g_bytes_get_size(bytes));
            if(job->output.size()>=256*1024) job->output+="\nOutput limit reached.";
          }
          g_bytes_unref(bytes);
          next(job);
          return;
        }
        if(bytes) g_bytes_unref(bytes);
        g_subprocess_wait_check_async(job->process,nullptr,+[](GObject *proc,GAsyncResult *result,gpointer data){
          std::unique_ptr<Job> job(static_cast<Job*>(data));
          try{job->finish(g_subprocess_wait_check_finish(G_SUBPROCESS(proc),result,nullptr));}
          catch(const std::exception &e){gtk_label_set_text(GTK_LABEL(job->status),e.what());}
        },job);
      },job);
  }
};

void run(GtkWidget *body,GtkWidget *status,GtkWidget *button,const Args &args,bool restricted,const std::string &prompt={}) {
  std::vector<const char*> argv;
  for(auto &arg:args) argv.push_back(arg.c_str());
  argv.push_back(nullptr);
  auto flags=static_cast<GSubprocessFlags>(G_SUBPROCESS_FLAGS_STDOUT_PIPE|G_SUBPROCESS_FLAGS_STDERR_MERGE);
  if(!prompt.empty()) flags=static_cast<GSubprocessFlags>(flags|G_SUBPROCESS_FLAGS_STDIN_PIPE);
  auto *child=g_subprocess_newv(argv.data(),flags,nullptr);
  if(!child) throw std::runtime_error("Cannot start this provider. Check the installed packages.");
  if(!prompt.empty()){
    auto *stream=g_subprocess_get_stdin_pipe(child);
    auto *bytes=g_bytes_new(prompt.data(),prompt.size());
    g_output_stream_write_bytes_async(stream,bytes,G_PRIORITY_DEFAULT,nullptr,
      +[](GObject *source,GAsyncResult *result,gpointer){
        g_output_stream_write_bytes_finish(G_OUTPUT_STREAM(source),result,nullptr);
        g_output_stream_close_async(G_OUTPUT_STREAM(source),G_PRIORITY_DEFAULT,nullptr,nullptr,nullptr);
      },nullptr);
    g_bytes_unref(bytes);
  }
  gtk_widget_set_sensitive(button,false);
  gtk_label_set_text(GTK_LABEL(status),"Running…");
  bool options=!restricted && (args[0]==dir+"frequency-status" || args[0]==dir+"resource-status" ||
      args[0]==dir+"application-status" || (args.size()==2 && args[0]==session && args[1]=="audio"));
  GtkWidget *cancel=nullptr;
  if ((args.size()>1 && args[0]==ctl && (args[1]=="io-budget" || args[1]=="media" || args[1]=="video" || args[1]=="audio")) ||
      args[0]==dir+"local-inference" || args[0]==dir+"read-ndef" || args[0]==bin+"uke-psi-background") {
    cancel=gtk_button_new_with_label("Stop task");
    gtk_box_append(GTK_BOX(body),cancel);
    clicked(cancel,[child,cancel] {
      gtk_widget_set_sensitive(cancel,false);
      g_subprocess_send_signal(child,SIGTERM);
    });
  }
  Job::next(new Job{GTK_WIDGET(g_object_ref(body)),status,button,child,options,cancel,{}});
}

struct Point {guint32 time; double charge; guint32 state;};
using History=std::vector<Point>;
using Variant=std::unique_ptr<GVariant,decltype(&g_variant_unref)>;
void history(GtkWidget *body) {
  auto *status=paragraph(body,"Loading existing UPower history…");
  auto *task=g_task_new(status,nullptr,+[](GObject *source,GAsyncResult *res,gpointer){
    auto *label=GTK_LABEL(source);
    auto *parent=gtk_widget_get_parent(GTK_WIDGET(label));
    std::unique_ptr<History> data(static_cast<History*>(g_task_propagate_pointer(G_TASK(res),nullptr)));
    if(!parent || !data || data->empty()){
      gtk_label_set_text(label,"Battery history is unavailable.");
      return;
    }
    gtk_label_set_text(label,"Charge level over 24 hours · 0–100%");
    auto *plot=gtk_drawing_area_new();
    gtk_drawing_area_set_content_height(GTK_DRAWING_AREA(plot),210);
    gtk_drawing_area_set_draw_func(GTK_DRAWING_AREA(plot),+[](GtkDrawingArea *plot,cairo_t *cr,int w,int h,gpointer raw){
      auto &points=*static_cast<History*>(raw);
      auto now=g_get_real_time()/G_USEC_PER_SEC;
      GdkRGBA color{};
      gtk_widget_get_color(GTK_WIDGET(plot),&color);
      cairo_set_source_rgba(cr,color.red,color.green,color.blue,0.16);
      for(int i=0;i<5;++i){
        double y=2+i*(h-4)/4.0;
        cairo_move_to(cr,0,y);cairo_line_to(cr,w,y);
      }
      cairo_stroke(cr);
      cairo_set_source_rgb(cr,0.15,0.62,0.64);
      cairo_set_line_width(cr,2.5);
      guint32 last=0;
      for(auto p:points){
        if(p.time<now-86400 || p.time>now || !p.state || !(p.charge>=0 && p.charge<=100)){
          last=0; continue;
        }
        double x=w*(p.time-now+86400.0)/86400.0, y=2+(h-4)*(1-p.charge/100.0);
        if(!last || p.time<=last || p.time-last>1800) {
          cairo_move_to(cr,x,y);
          cairo_line_to(cr,x+1,y);
        } else cairo_line_to(cr,x,y);
        last=p.time;
      }
      cairo_stroke(cr);
    },data.release(),+[](gpointer p){delete static_cast<History*>(p);});
    gtk_box_append(GTK_BOX(parent),plot);
  },nullptr);
  g_task_run_in_thread(task,+[](GTask *task,gpointer,gpointer,GCancellable*){
    auto samples=std::make_unique<History>();
    auto *bus=g_bus_get_sync(G_BUS_TYPE_SYSTEM,nullptr,nullptr);
    if(bus){
      auto call=[bus](const char *path,const char *iface,const char *name,GVariant *parameters,const char *type){
        return Variant(g_dbus_connection_call_sync(bus,"org.freedesktop.UPower",path,iface,name,parameters,
            G_VARIANT_TYPE(type),G_DBUS_CALL_FLAGS_NONE,3000,nullptr,nullptr),g_variant_unref);
      };
      auto devices=call("/org/freedesktop/UPower","org.freedesktop.UPower","EnumerateDevices",nullptr,"(ao)");
      if(devices){
        Variant paths(g_variant_get_child_value(devices.get(),0),g_variant_unref);
        const char *path;
        GVariantIter it;
        g_variant_iter_init(&it,paths.get());
        while(g_variant_iter_next(&it,"&o",&path)){
          if(!g_str_has_prefix(path,"/org/freedesktop/UPower/devices/battery_")) continue;
          auto props=call(path,"org.freedesktop.DBus.Properties","GetAll",g_variant_new("(s)","org.freedesktop.UPower.Device"),"(a{sv})");
          if(!props) continue;
          Variant fields(g_variant_get_child_value(props.get(),0),g_variant_unref);
          gboolean system=false,available=false;
          if(!g_variant_lookup(fields.get(),"PowerSupply","b",&system) || !system ||
             !g_variant_lookup(fields.get(),"HasHistory","b",&available) || !available) continue;
          auto reply=call(path,"org.freedesktop.UPower.Device","GetHistory",g_variant_new("(suu)","charge",86400u,720u),"(a(udu))");
          if(!reply) continue;
          Variant rows(g_variant_get_child_value(reply.get(),0),g_variant_unref);
          GVariantIter points;
          g_variant_iter_init(&points,rows.get());
          Point p{};
          while(samples->size()<2048 && g_variant_iter_next(&points,"(udu)",&p.time,&p.charge,&p.state)) samples->push_back(p);
          std::sort(samples->begin(),samples->end(),[](auto &a,auto &b){return a.time<b.time;});
          if(!samples->empty()) break;
        }
      }
      g_object_unref(bus);
    }
    g_task_return_pointer(task,samples.release(),+[](gpointer p){delete static_cast<History*>(p);});
  });
  g_object_unref(task);
}

void news(GtkWidget *body){
  std::ifstream stream("/usr/share/uke-control-gtk/changelog.json");
  Json::Value doc;
  paragraph(body,"Uke Control GTK " UKE_CONTROL_GTK_VERSION);
  paragraph(body,"Application limits and shortcuts, local model prompts, white balance, audio priorities, notification rules and NDEF reading are available on compatible systems.");
  if(!Json::parseFromStream(Json::CharReaderBuilder{},stream,&doc,nullptr)) return;
  for(auto group:{"kernel_releases","entries"}){
    int count=0;
    for(auto &entry:doc[group]){
      if(++count>30) break;
      gtk_widget_add_css_class(paragraph(body,entry["version"].asString()),"heading");
      paragraph(body,entry["summary"].asString());
      for(auto &change:entry["changes"]) if(change.isString()) paragraph(body,"• "+change.asString());
    }
  }
}

void open_tool(GtkWidget *parent,Tool tool,bool restricted){
  if(restricted && tool.review) return;
  auto *dialog=adw_dialog_new();
  adw_dialog_set_title(dialog,tool.title.c_str());
  adw_dialog_set_content_width(dialog,610);
  adw_dialog_set_content_height(dialog,480);
  auto *view=adw_toolbar_view_new();
  adw_toolbar_view_add_top_bar(ADW_TOOLBAR_VIEW(view),adw_header_bar_new());
  auto *scroll=gtk_scrolled_window_new();
  gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(scroll),GTK_POLICY_NEVER,GTK_POLICY_AUTOMATIC);
  auto *body=gtk_box_new(GTK_ORIENTATION_VERTICAL,14);
  gtk_widget_set_margin_top(body,18); gtk_widget_set_margin_bottom(body,18);
  gtk_widget_set_margin_start(body,20); gtk_widget_set_margin_end(body,20);
  gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll),body);
  adw_toolbar_view_set_content(ADW_TOOLBAR_VIEW(view),scroll);
  adw_dialog_set_child(dialog,view);
  adw_dialog_present(dialog,parent);
  if(!tool.description.empty()) paragraph(body,tool.description);
  const auto &argv=tool.command;
  if(argv[0]=="@news"){news(body);return;}
  if(argv[0]=="@history"){history(body);return;}
  const auto &executable=argv[0]==pk ? argv.at(1) : argv[0];
  if(access(executable.c_str(),X_OK)){
    paragraph(body,"This provider is unavailable on this installation.");
    paragraph(body,executable);
    return;
  }
  std::vector<Input> inputs;
  for(const auto &spec:argv) if(spec.starts_with("?")) inputs.push_back(field(body,spec));
  auto *button=gtk_button_new_with_label(tool.review ? "Review request" : "Open");
  gtk_widget_set_halign(button,GTK_ALIGN_START);
  gtk_box_append(GTK_BOX(body),button);
  auto *status=paragraph(body,"");
  clicked(button,[body,parent,button,status,tool,inputs,restricted]{
    try{
      Args args=resolve(tool,inputs);
      if(!tool.review) {run(body,status,button,args,restricted);return;}
      if(restricted) return;
      auto *review=ADW_ALERT_DIALOG(adw_alert_dialog_new("Apply this request?",client::display_command(args).c_str()));
      adw_alert_dialog_set_body_use_markup(review,false);
      adw_alert_dialog_add_response(review,"cancel","Cancel");
      adw_alert_dialog_add_response(review,"apply","Continue");
      adw_alert_dialog_set_close_response(review,"cancel");
      adw_alert_dialog_set_default_response(review,"cancel");
      adw_alert_dialog_set_response_appearance(review,"apply",ADW_RESPONSE_DESTRUCTIVE);
      using Action=std::function<void()>;
      const auto prompt=args[0]==dir+"local-inference" ? inputs.back().value() : std::string();
      auto callback=new Action([body,status,button,args,restricted,prompt]{
        if(!gtk_widget_get_root(button) || !gtk_widget_is_sensitive(button) || restricted) return;
        try{run(body,status,button,args,restricted,prompt);}
        catch(const std::exception &err){gtk_label_set_text(GTK_LABEL(status),err.what());}
      });
      g_object_set_data_full(G_OBJECT(review),"body-ref",g_object_ref(body),g_object_unref);
      g_signal_connect_data(review,"response",G_CALLBACK(+[](AdwAlertDialog*,const char *response,gpointer data){
        if(!g_strcmp0(response,"apply")) (*static_cast<Action*>(data))();
      }),callback,+[](gpointer data,GClosure*){delete static_cast<Action*>(data);},G_CONNECT_DEFAULT);
      adw_dialog_present(ADW_DIALOG(review),parent);
    } catch(const std::exception &err){gtk_label_set_text(GTK_LABEL(status),err.what());}
  });
  if(!tool.review && inputs.empty() && argv[0]!=pk) g_signal_emit_by_name(button,"clicked");
}
}

void add_tools(GtkWidget *parent,GtkWidget *box,int section,bool fixture,bool restricted) {
  auto *flow=gtk_flow_box_new();
  gtk_flow_box_set_selection_mode(GTK_FLOW_BOX(flow),GTK_SELECTION_NONE);
  gtk_flow_box_set_min_children_per_line(GTK_FLOW_BOX(flow),1);
  gtk_flow_box_set_max_children_per_line(GTK_FLOW_BOX(flow),3);
  gtk_flow_box_set_homogeneous(GTK_FLOW_BOX(flow),true);
  gtk_box_append(GTK_BOX(box),flow);
  if(section==11 && !fixture){
    for(auto driver:{"adreno","ufshcd-qcom","qcom-iris","qcom-camss-sm7675","msm_dpu"}){
      std::error_code ec;
      auto path=fs::path("/sys/bus/platform/drivers")/driver;
      fs::directory_iterator it(path,ec),end;
      for(;!ec && it!=end;it.increment(ec)){
        auto name=it->path().filename().string();
        if(name.empty() || name.size()>120 || !it->is_symlink(ec) ||
           !g_regex_match_simple("^[A-Za-z0-9_][A-Za-z0-9.,_:-]*$",name.c_str(),G_REGEX_DEFAULT,G_REGEX_MATCH_DEFAULT) ||
           access((it->path()/"power/runtime_status").c_str(),R_OK)) continue;
        Tool tool{11,"Power · "+name,{ukectl,"hardware","runtime-pm","platform",name,"1000","--json"}};
        auto *button=gtk_button_new_with_label(tool.title.c_str());
        clicked(button,[parent,tool,restricted]{open_tool(parent,tool,restricted);});
        gtk_flow_box_append(GTK_FLOW_BOX(flow),button);
      }
    }
  }
  for(const auto &tool:tools()){
    if(tool.section!=section) continue;
    auto *button=gtk_button_new_with_label(tool.title.c_str());
    gtk_label_set_wrap(GTK_LABEL(gtk_button_get_child(GTK_BUTTON(button))),true);
    gtk_widget_set_sensitive(button,!fixture && (!restricted || !tool.review));
    if(!tool.description.empty()) gtk_widget_set_tooltip_text(button,tool.description.c_str());
    clicked(button,[parent,tool,fixture,restricted]{ if(!fixture) open_tool(parent,tool,restricted); });
    gtk_flow_box_append(GTK_FLOW_BOX(flow),button);
  }
}
void file_button(GtkWidget *row,GtkWidget *entry,bool save){
  adw_action_row_add_suffix(ADW_ACTION_ROW(row),picker(entry,save ? "save":"file"));
}
void color_button(GtkWidget *row,GtkWidget *entry){
  auto *dialog=gtk_color_dialog_new();
  gtk_color_dialog_set_with_alpha(dialog,false);
  auto *button=gtk_color_dialog_button_new(dialog);
  GdkRGBA value{};
  if(gdk_rgba_parse(&value,gtk_editable_get_text(GTK_EDITABLE(entry))))
    gtk_color_dialog_button_set_rgba(GTK_COLOR_DIALOG_BUTTON(button),&value);
  g_signal_connect_object(button,"notify::rgba",G_CALLBACK(+[](GObject *obj,GParamSpec*,gpointer data){
    auto *color=gtk_color_dialog_button_get_rgba(GTK_COLOR_DIALOG_BUTTON(obj));
    auto channel=[](float f){ return static_cast<unsigned>(f*255+0.5);};
    char hex[8];
    g_snprintf(hex,sizeof(hex),"#%02X%02X%02X",channel(color->red),channel(color->green),channel(color->blue));
    gtk_editable_set_text(GTK_EDITABLE(data),hex);
  }),entry,G_CONNECT_DEFAULT);
  gtk_widget_set_valign(button,GTK_ALIGN_CENTER);
  adw_action_row_add_suffix(ADW_ACTION_ROW(row),button);
}
}
