// SPDX-License-Identifier: MIT
#include <gio/gio.h>
#include <glib-unix.h>
#include <csignal>
#include <iostream>
#include <memory>
#include <string>

namespace {
using Object = std::unique_ptr<GDBusInterface,decltype(&g_object_unref)>;
using Value = std::unique_ptr<GVariant,decltype(&g_variant_unref)>;

bool active(GDBusInterface *adapter,const char *name) {
    Value v(g_dbus_proxy_get_cached_property(G_DBUS_PROXY(adapter),name),g_variant_unref);
    return v && g_variant_is_of_type(v.get(),G_VARIANT_TYPE_BOOLEAN) && g_variant_get_boolean(v.get());
}

bool command(GDBusInterface *adapter,const char *name,GVariant *args) {
    Value reply(g_dbus_proxy_call_sync(G_DBUS_PROXY(adapter),name,args,G_DBUS_CALL_FLAGS_NO_AUTO_START,
                                       2500,nullptr,nullptr),g_variant_unref);
    return bool(reply);
}

bool read_record(GDBusInterface *record){
    unsigned count=0;
    for(const auto *name:{"Type","Language","Representation","URI","MIMEType"}){
        Value value(g_dbus_proxy_get_cached_property(G_DBUS_PROXY(record),name),g_variant_unref);
        if(!value || !g_variant_is_of_type(value.get(),G_VARIANT_TYPE_STRING)) continue;
        gsize len{};
        const char *raw=g_variant_get_string(value.get(),&len);
        if(len>4096) continue;
        std::cout<<name<<"   ";
        for(const auto *p=raw;*p;p=g_utf8_next_char(p)) {
            auto c=g_utf8_get_char(p);
            if(g_unichar_isprint(c) && g_unichar_type(c)!=G_UNICODE_FORMAT)
                std::cout.write(p,g_utf8_next_char(p)-p);
        }
        std::cout<<"\n";
        ++count;
    }
    return count>0;
}

struct Scan {
    GMainLoop *loop;
    std::string prefix;
    bool found=false;
    void added(GDBusObject *object){
        std::string path=g_dbus_object_get_object_path(object);
        if(!path.starts_with(prefix)) return;
        Object record(g_dbus_object_get_interface(object,"org.neard.Record"),g_object_unref);
        if(!record || !read_record(record.get()) || found) return;
        found=true;
        // Allow the remaining records on a multi-record tag to arrive.
        g_timeout_add(300,quit,loop);
    }
    static gboolean quit(gpointer loop){g_main_loop_quit(static_cast<GMainLoop*>(loop));return G_SOURCE_REMOVE;}
};
}

int main(){
    auto *manager=g_dbus_object_manager_client_new_for_bus_sync(G_BUS_TYPE_SYSTEM,
        G_DBUS_OBJECT_MANAGER_CLIENT_FLAGS_DO_NOT_AUTO_START,"org.neard","/",nullptr,nullptr,nullptr,nullptr,nullptr);
    if(!manager){std::cerr<<"Start the NFC reader service first.\n";return 69;}
    Object adapter(nullptr,g_object_unref);
    auto *list=g_dbus_object_manager_get_objects(manager);
    for(auto *row=list;row;row=row->next){
        Object current(g_dbus_object_get_interface(G_DBUS_OBJECT(row->data),"org.neard.Adapter"),g_object_unref);
        if(current && active(current.get(),"Powered") && !active(current.get(),"Polling")){
            adapter=std::move(current);
            break;
        }
    }
    g_list_free_full(list,g_object_unref);
    if(!adapter){std::cerr<<"No idle, powered NFC reader. Connect a supported USB reader.\n";return 69;}
    Scan scan{g_main_loop_new(nullptr,false),std::string(g_dbus_proxy_get_object_path(G_DBUS_PROXY(adapter.get())))+"/"};
    g_signal_connect(manager,"object-added",G_CALLBACK(+[](GDBusObjectManager*,GDBusObject *obj,gpointer scan){
        static_cast<Scan*>(scan)->added(obj);
    }),&scan);
    g_unix_signal_add(SIGTERM,Scan::quit,scan.loop);
    g_unix_signal_add(SIGINT,Scan::quit,scan.loop);
    if(!command(adapter.get(),"StartPollLoop",g_variant_new("(s)","Initiator"))){
        std::cerr<<"Reader refused the scan. Check permissions.\n";return 69;
    }
    g_timeout_add(30000,Scan::quit,scan.loop);
    g_main_loop_run(scan.loop);
    if(active(adapter.get(),"Polling")) command(adapter.get(),"StopPollLoop",nullptr);
    g_main_loop_unref(scan.loop);
    g_object_unref(manager);
    if(!scan.found) std::cerr<<"Scan ended without an NDEF record.\n";
    return scan.found?0:1;
}
