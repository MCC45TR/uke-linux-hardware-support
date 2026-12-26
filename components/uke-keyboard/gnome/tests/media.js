// SPDX-License-Identifier: MIT
import Gtk from 'gi://Gtk?version=4.0';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import {Media} from '../extension/media.js';
import {preferences} from '../extension/model.js';

Gtk.init();
const loop=new GLib.MainLoop(null,false);
const iface='org.mpris.MediaPlayer2.Player';
const xml='<node><interface name="'+iface+'">'+
    '<property name="PlaybackStatus" type="s" access="read"/>'+
    '<property name="CanSeek" type="b" access="read"/>'+
    '<property name="Metadata" type="a{sv}" access="read"/>'+
    '<method name="SetPosition"><arg direction="in" type="o"/><arg direction="in" type="x"/></method>'+
    '</interface></node>';
let passed=false;
const object=Gio.DBusExportedObject.wrapJSObject(xml,{
    PlaybackStatus:'Playing',CanSeek:true,
    Metadata:{
        'xesam:title':new GLib.Variant('s','Uke'),
        'mpris:length':new GLib.Variant('x',10000000),
        'mpris:trackid':new GLib.Variant('o','/track/1'),
    },
    SetPosition(id,value){
        passed=id==='/track/1' && value===2500000;
        loop.quit();
    },
});
object.export(Gio.DBus.session,'/org/mpris/MediaPlayer2');
const owner=Gio.bus_own_name_on_connection(Gio.DBus.session,'org.mpris.MediaPlayer2.UkeFixture',0,null,null);
const media=new Media(preferences());
media.title.connect('notify::label',()=>{
    GLib.idle_add_once(0,()=>{
        if(media.title.label==='Uke' && media.seek.visible)
            media.seek.emit('change-value',Gtk.ScrollType.JUMP,25);
    });
});
GLib.timeout_add_once(0,4000,()=>loop.quit());
loop.run();
media.destroy();
Gio.bus_unown_name(owner);
object.unexport();
if(!passed)throw Error('MPRIS title and seek');
print('MPRIS OK');
