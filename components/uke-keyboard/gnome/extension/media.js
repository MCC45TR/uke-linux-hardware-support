// SPDX-License-Identifier: MIT
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';
import {t} from './model.js';

const prefix = 'org.mpris.MediaPlayer2.';
const path = '/org/mpris/MediaPlayer2';
const iface = 'org.mpris.MediaPlayer2.Player';
const bus = 'org.freedesktop.DBus';

// Subscribe only while the desktop controls are visible. Position is sampled
// on interaction instead of waking the keyboard for every playback second.
export class Media {
    constructor(settings) {
        this.settings = settings;
        this.cancel = new Gio.Cancellable();
        this.players = new Map();
        this.box = new Gtk.Box({spacing:4});
        this.title = new Gtk.Label({ellipsize:3,max_width_chars:16,css_classes:['caption']});
        this.seek = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL,0,100,1);
        this.seek.width_request=110;
        this.seek.focusable=false;
        this.seek.tooltip_text=t('Seek','Konum');
        this.seek.connect('change-value',(_,scroll,value)=>{
            const track=this.track;
            if(!track || !track.id || !track.duration || !this.player)return false;
            const position=Math.round(track.duration*Math.min(100,Math.max(0,value))/100);
            this.player.call('SetPosition',new GLib.Variant('(ox)',[track.id,position]),
                Gio.DBusCallFlags.NO_AUTO_START,1000,this.cancel,null);
            return false;
        });
        this.box.append(this.title);
        this.box.append(this.seek);
        this.box.visible=false;
        this.listener=Gio.DBus.session.signal_subscribe(bus,bus,'NameOwnerChanged','/org/freedesktop/DBus',null,0,
            (_bus,_sender,_path,_iface,_signal,args)=>{
                const [name,,owner]=args.deep_unpack();
                if(!name.startsWith(prefix))return;
                this.remove(name);
                if(owner)this.add(name);
            });
        Gio.DBus.session.call(bus,'/org/freedesktop/DBus',bus,'ListNames',null,null,0,1000,this.cancel,(c,result)=>{
            try {
                const [names]=c.call_finish(result).deep_unpack();
                for(const name of names)if(name.startsWith(prefix))this.add(name);
            }catch { /* Session ended. */ }
        });
    }
    add(name) {
        if(this.cancel.is_cancelled() || this.players.has(name))return;
        this.players.set(name,null);
        Gio.DBusProxy.new_for_bus(Gio.BusType.SESSION,Gio.DBusProxyFlags.DO_NOT_AUTO_START,
            null,name,path,iface,this.cancel,(_,result)=>{
                try {
                    const proxy=Gio.DBusProxy.new_for_bus_finish(result);
                    if(!proxy.g_name_owner || this.players.get(name)!==null)return;
                    const changed=proxy.connect('g-properties-changed',()=>this.refresh());
                    const signal=proxy.connect('g-signal',(_p,_sender,method,args)=>{
                        if(method==='Seeked' && proxy===this.player)this.position(args.deep_unpack()[0]);
                    });
                    this.players.set(name,{proxy,changed,signal});
                    this.refresh();
                }catch { /* The player may have closed during discovery. */ }
            });
    }
    remove(name) {
        const item=this.players.get(name);
        if(item){
            item.proxy.disconnect(item.changed);
            item.proxy.disconnect(item.signal);
        }
        this.players.delete(name);
        this.refresh();
    }
    position(value) {
        if(this.track?.duration)this.seek.set_value(100*value/this.track.duration);
    }
    refresh() {
        const players=Array.from(this.players.values()).filter(Boolean).map(v=>v.proxy);
        const p=players.find(v=>v.get_cached_property('PlaybackStatus')?.unpack()==='Playing')??players[0];
        this.player=p;
        this.box.visible=!!p;
        if(!p)return;
        const meta=p.get_cached_property('Metadata')?.deep_unpack()??{};
        this.track={id:meta['mpris:trackid']?.unpack(),duration:meta['mpris:length']?.unpack()};
        this.title.label=meta['xesam:title']?.unpack()??'';
        this.title.visible=this.settings.get_boolean('media-title');
        this.seek.visible=!!(this.settings.get_boolean('media-seek') && this.track.id &&
            this.track.duration>0 && p.get_cached_property('CanSeek')?.unpack());
        this.position(p.get_cached_property('Position')?.unpack()??0);
    }
    destroy() {
        this.cancel.cancel();
        Gio.DBus.session.signal_unsubscribe(this.listener);
        for(const name of this.players.keys())this.remove(name);
    }
}
