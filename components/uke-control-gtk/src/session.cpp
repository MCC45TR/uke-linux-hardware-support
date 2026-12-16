// SPDX-License-Identifier: MIT
#include <glib.h>
#include <json/json.h>
#include <algorithm>
#include <filesystem>
#include <fstream>
#include <iostream>
#include <set>
#include <sstream>
#include <unistd.h>
#include <fcntl.h>

namespace {
namespace fs=std::filesystem;
using Args=std::vector<std::string>;
constexpr auto header="# Uke Control audio priorities v1\n";
void require(bool ok){
  if(!ok) throw std::runtime_error("Check the selected values and permissions. Existing or modified files are preserved.");
}
std::string digest(const std::string &data){
  auto *sum=g_compute_checksum_for_string(G_CHECKSUM_SHA256,data.data(),data.size());
  std::string out=sum;
  g_free(sum);
  return out;
}
std::string list(const Json::Value &names,bool capture){
  require(names.isArray() && names.size()<=32);
  if(names.empty()) return "[]";
  std::set<std::string> seen;
  std::string out="[";
  for(auto &item:names){
    auto name=item.asString();
    require(item.isString() && !name.empty() && name.size()<=256 && name.front()!='-' &&
      !(capture && name.ends_with(".monitor")) && seen.insert(name).second &&
      name.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_.:-")==name.npos);
    if(out!="[") out+=",";
    out+="\n        \""+name+"\"";
  }
  return out+"\n    ]";
}
std::string delay(const Json::Value &v){
  require(v.isUInt() && v.asUInt()<=5000);
  return v.asString();
}
std::string encode(const Json::Value &p){
  auto &capture=p["uke.capture-return"];
  require(capture["wait-for-idle"].isBool());
  return std::string(header)+"\"uke.capture-fallback\": "+list(p["uke.capture-fallback"],true)+
    ",\n    \"uke.capture-return\": {\n        \"delay-ms\": "+delay(capture["delay-ms"])+
    ",\n        \"wait-for-idle\": "+capture["wait-for-idle"].asString()+
    "\n    },\n    \"uke.playback-fallback\": "+list(p["uke.playback-fallback"],false)+
    ",\n    \"uke.playback-return\": {\n        \"delay-ms\": "+delay(p["uke.playback-return"]["delay-ms"])+"\n    }\n";
}
std::string read_file(const fs::path &path){
  require(fs::is_regular_file(fs::symlink_status(path)) && fs::file_size(path)<=65536);
  std::ifstream f(path);
  require(f.good());
  return {std::istreambuf_iterator<char>(f),{}};
}
std::string current(const fs::path &path){
  if(!fs::exists(fs::symlink_status(path))) return {};
  auto bytes=read_file(path);
  require(bytes.starts_with(header));
  Json::Value p;
  std::istringstream input("{"+bytes.substr(strlen(header))+"}");
  input>>p;
  require(encode(p)==bytes);
  return bytes;
}
Json::Value names(const std::string &csv){
  Json::Value array(Json::arrayValue);
  if(csv!="-"){
    std::string item;
    std::istringstream in(csv);
    while(std::getline(in,item,',')) array.append(item);
    require(!array.empty() && !csv.ends_with(','));
  }
  return array;
}
struct Lock {
  fs::path path;
  explicit Lock(const fs::path &p):path(p.string()+".lock"){
    int fd=open(path.c_str(),O_RDWR|O_CLOEXEC|O_CREAT|O_EXCL|O_NOFOLLOW,0600);
    require(fd>=0);
    close(fd);
  }
  ~Lock(){unlink(path.c_str());}
};
void audio(const Args &a) {
  require(fs::is_regular_file("/usr/share/wireplumber/scripts/uke-playback-fallback.lua"));
  auto path=fs::path(g_get_user_config_dir())/"wireplumber/wireplumber.conf.d/99-uke-audio-fallback.conf";
  auto bytes=current(path);
  if(a.size()==1){
    Json::Value result;
    result["audio_revision"]=digest(bytes);
    if(!bytes.empty()){
      std::istringstream in("{"+bytes.substr(strlen(header))+"}");
      in>>result["settings"];
    }
    std::cout<<result;
    return;
  }
  require(a.size()==7 && (a[6]=="true" || a[6]=="false"));
  Json::Value p;
  p["uke.playback-fallback"]=names(a[2]);
  p["uke.capture-fallback"]=names(a[3]);
  p["uke.playback-return"]["delay-ms"]=std::stoul(a[4]);
  p["uke.capture-return"]["delay-ms"]=std::stoul(a[5]);
  p["uke.capture-return"]["wait-for-idle"]=a[6]=="true";
  auto next=encode(p);
  fs::create_directories(path.parent_path());
  Lock lock(path);
  require(a[1]==digest(current(path)));
  require(g_file_set_contents_full(path.c_str(),next.c_str(),next.size(),G_FILE_SET_CONTENTS_CONSISTENT,0600,nullptr));
  std::cout<<"Audio priorities saved. Sign in again to apply them.\n";
}
std::string quote(const std::string &s){
  std::string result="\"";
  for(char c:s){
    require(static_cast<unsigned char>(c)>=32 && c!=127);
    if(c=='%' ) result+='%';
    if(c=='"' || c=='\\' || c=='$' || c=='`') result+='\\';
    result+=c;
  }
  return result+"\"";
}
void shortcut(const Args &a) {
  require(a.size()>=4 && (a[1]=="create" || a[1]=="remove"));
  fs::path app=a.back();
  require(app.is_absolute() && !app.filename().empty());
  std::string exec,title;
  if(a[2]=="cpu" && a.size()==6){
    const std::set<std::string> boost={"5","10","20","30","40"},ms={"100","500","1000","2000","5000"};
    require(boost.contains(a[3]) && ms.contains(a[4]));
    exec="/usr/bin/ukectl cpu-boost run "+a[3]+" "+a[4]+" -- ";
    title="CPU "+a[3]+"% "+a[4]+" ms";
  }else if(a[2]=="thp" && a.size()==5 && (a[3]=="advised" || a[3]=="off")){
    exec="/usr/bin/ukectl thp run "+a[3]+" -- ";
    title="THP "+a[3];
  }else{
    require(a.size()==4 && (a[2]=="FEX" || a[2]=="Vulkan"));
    exec=a[2]=="FEX"?"/usr/bin/FEX ":"/usr/bin/uke-fex-vulkan -- ";
    title="FEX "+a[2];
  }
  auto data=fs::path(g_get_user_data_dir())/"applications";
  auto name=app.filename().string()+" ("+title+")";
  exec+=quote(app.string());
  auto path=data/("org.uke.Gtk."+digest(exec)+".desktop");
  auto *file=g_key_file_new();
  for(const auto &[key,value]:std::vector<std::pair<const char*,std::string>>{
      {"Type","Application"},{"Name",name},{"Exec",exec},{"Icon","applications-system"},{"Categories","Utility;"}})
    g_key_file_set_string(file,"Desktop Entry",key,value.c_str());
  auto *encoded=g_key_file_to_data(file,nullptr,nullptr);
  std::string text=encoded;
  g_free(encoded);g_key_file_unref(file);
  fs::create_directories(data);
  Lock lock(path);
  if(a[1]=="remove"){
    require(read_file(path)==text && fs::remove(path));
    std::cout<<"Removed menu shortcut.\n";
    return;
  }
  require(fs::is_regular_file(app) && !access(app.c_str(),a[2]=="cpu" || a[2]=="thp"?X_OK:R_OK));
  require(!access(exec.substr(0,exec.find(' ')).c_str(),X_OK));
  require(!fs::exists(fs::symlink_status(path)));
  require(g_file_set_contents_full(path.c_str(),text.c_str(),text.size(),G_FILE_SET_CONTENTS_CONSISTENT,0600,nullptr));
  std::cout<<"Added "<<name<<" to the applications menu.\n";
}
}
int main(int argc,char **argv) try{
  Args a(argv+1,argv+argc);
  if(a==Args{"--self-test"}){
    require(quote("/x a%")=="\"/x a%%\"");
    require(list(names("one,two"),false)=="[\n        \"one\",\n        \"two\"\n    ]");
    for(auto invalid:{"a,a","mic.monitor","bad name","-flag"}){
      bool rejected=false;
      try{list(names(invalid),true);}catch(...){rejected=true;}
      require(rejected);
    }
    return 0;
  }
  require(geteuid()!=0 && !a.empty());
  if(a[0]=="audio") audio(a);
  else if(a[0]=="shortcut") shortcut(a);
  else return 64;
  return 0;
}catch(const std::exception &e){std::cerr<<e.what()<<"\n";return 1;}
