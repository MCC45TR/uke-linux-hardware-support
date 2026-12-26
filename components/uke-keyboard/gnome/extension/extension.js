// SPDX-License-Identifier: MIT
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import {Clipboard} from './clipboard.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {getInputSourceManager} from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import {geometry,preferences,privateField,context,replacement} from './model.js';
import {Pipe} from './pipe.js';

const xml = '<node><interface name="org.gnome.Shell.Extensions.UkeKeyboard"><method name="Show"><arg direction="in" type="s" name="mode"/></method></interface></node>';
const now = () => GLib.get_monotonic_time();
const ime = () => Main.inputMethod;
const seat = () => global.stage.context.get_backend().get_default_seat();
const monitor = () => Main.layoutManager.focusMonitor ?? Main.layoutManager.primaryMonitor;
const terminal = () => ime().contentPurpose === Clutter.InputContentPurpose.TERMINAL;

export default class KeyboardExtension extends Extension {
    enable() {
        this.settings = preferences();
        this.sources = getInputSourceManager();
        this.keys = new Set();
        this.buttons = new Set();
        this.signals = [];
        this.epoch = 0;
        this.mode = 'hide';
        this.touch = 0;
        this.statusSignals=[];
        this.physical=null;
        this.keyboard = seat().create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        this.pointer = seat().create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const on = (object, signal, fn) => this.signals.push([object,object.connect(signal,fn)]);
        on(global.display,'window-created',(_,window) => {
            if (window.get_client_type() !== Meta.WindowClientType.WAYLAND || !this.client?.owns_window(window)) return;
            this.panel = window;
            window.set_type(Meta.WindowType.DOCK);
            window.hide_from_window_list();
            this.mapped=false;
            window.connect('unmanaged', () => { if (this.panel === window) this.panel = null; });
        });
        on(global.window_manager,'map',(_,actor)=>{
            if (!this.panel || actor.meta_window!==this.panel) return;
            this.mapped=true;
            this.panel.stick();
            this.panel.make_above();
            this.place();
        });
        on(global.display,'notify::focus-window',() => this.invalidate());
        on(global.stage,'captured-event',(_,event) => {
            const type = event.type();
            if (type === Clutter.EventType.TOUCH_BEGIN || type === Clutter.EventType.BUTTON_PRESS) {
                const [x,y] = event.get_coords();
                const r = this.panel?.get_frame_rect();
                if (!r || x<r.x || y<r.y || x>=r.x+r.width || y>=r.y+r.height)
                    this.touch = type === Clutter.EventType.TOUCH_BEGIN ? now() : 0;
            }
            return Clutter.EVENT_PROPAGATE;
        });
        on(ime(),'input-panel-state',(_,state) => {
            this.invalidate();
            if (state === Clutter.InputPanelState.OFF || (state === Clutter.InputPanelState.TOGGLE && this.mode === 'dock')) {
                if (this.mode === 'dock') this.show('hide');
            } else if (this.mode === 'hide' && this.touch && now()-this.touch < 900000 &&
                       !(ime().contentHints & Clutter.InputContentHintFlags.INHIBIT_OSK) && this.physical === false) {
                this.show('dock');this.autoDock=true;
            }
            this.touch = 0;
        });
        on(ime(),'notify::content-purpose',() => this.invalidate());
        on(ime(),'notify::content-hints',() => this.invalidate());
        on(ime(),'surrounding-text-set',() => this.surrounding());
        on(this.sources,'current-source-changed',() => this.invalidate());
        on(this.settings,'changed',() => {this.monitors(); this.trackIndicators(); this.invalidate();});
        on(Main.layoutManager,'monitors-changed',() => this.monitors());
        on(Main.overview,'showing',() => this.show('hide'));
        on(Main.sessionMode,'updated',() => { if (!this.allowed()) this.show('hide'); });
        on(Main.keyboard,'visibility-changed',() => {
            if (Main.keyboard.visible && this.mode !== 'hide' && this.allowed())
                Main.keyboard.keyboardActor?.close(true);
        });
        const launcher = new Gio.SubprocessLauncher({flags:Gio.SubprocessFlags.STDIN_PIPE|Gio.SubprocessFlags.STDOUT_PIPE});
        launcher.setenv('GDK_BACKEND','wayland',true);
        this.client = Meta.WaylandClient.new_subprocess(global.context,launcher,
            ['/usr/bin/gjs','-m',this.path+'/app.js','--panel']);
        this.process = this.client.get_subprocess();
        this.pipe = new Pipe(this.process.get_stdout_pipe(),this.process.get_stdin_pipe(),
            msg => this.receive(msg),() => {this.release();this.process?.force_exit();this.mode="hide";this.barrier?.destroy();this.barrier=null;this.trackIndicators();});
        this.clips = new Clipboard(this);
        this.api = Gio.DBusExportedObject.wrapJSObject(xml,this);
        this.api.export(Gio.DBus.session,'/org/gnome/Shell/Extensions/UkeKeyboard');
        this.monitors();
    }
    allowed() {
        return !Main.sessionMode.isLocked && !Main.sessionMode.isGreeter && !Main.overview.visible;
    }
    Show(mode) {
        if (this.allowed() && ['float','desktop','dock','hide'].includes(mode))
            this.show(mode === this.mode ? 'hide' : mode);
    }
    monitors() {
        this.barrier?.destroy();
        this.barrier = null;
        const monitors = Main.layoutManager.monitors;
        const builtIn=global.backend.get_monitor_manager().get_logical_monitors()
            .find(m=>m.get_monitors().some(device=>device.is_builtin()));
        this.internal=monitors.find(m=>m.index===builtIn?.get_number());
        // A static deck requires a real built-in display and one adjoining output.
        if (this.internal && monitors.length === 2 && this.settings.get_boolean('auto-static')) {
            const a=this.internal, b=monitors.find(m=>m!==a);
            const right=a.x+a.width===b.x, left=b.x+b.width===a.x;
            const bottom=a.y+a.height===b.y, top=b.y+b.height===a.y;
            const D=Meta.BarrierDirection;
            const edge = right || left ? {x1:right?b.x:a.x,x2:right?b.x:a.x,y1:a.y,y2:a.y+a.height,directions:right?D.POSITIVE_X:D.NEGATIVE_X} :
                top || bottom ? {x1:a.x,x2:a.x+a.width,y1:bottom?b.y:a.y,y2:bottom?b.y:a.y,directions:bottom?D.POSITIVE_Y:D.NEGATIVE_Y} : null;
            this.boundary=edge;
        } else this.boundary=null;
        if (this.mode === 'static' && (!this.boundary || !this.protect())) this.show('hide');
        this.pipe?.send('seat',Boolean(this.boundary));
        if (this.mode !== 'hide') this.sync();
    }
    protect() {
        if (!this.boundary) return false;
        if (!this.barrier) {
            try {this.barrier=new Meta.Barrier({backend:global.backend,...this.boundary});}
            catch {return false;}
        }
        return this.barrier.is_active();
    }
    show(mode) {
        if (mode !== 'hide' && !this.allowed()) return;
        if (mode === 'static' && !this.protect()) return;
        if (mode !== 'static') {
            this.barrier?.destroy(); this.barrier=null;
            if (this.mode === 'static') this.pipe.send('leave');
        }
        this.autoDock=false;
        this.mode=mode;
        this.trackIndicators();
        if (mode !== 'hide') Main.keyboard.keyboardActor?.close(true);
        this.invalidate();
    }
    trackIndicators() {
        for(const [icon,id] of this.statusSignals)icon.disconnect(id);
        this.statusSignals=[];
        if (!['desktop','static'].includes(this.mode) || !this.settings.get_boolean('indicators')) return;
        const quick=Main.panel.statusArea.quickSettings;
        const icons=[quick._network,quick._bluetooth,quick._volumeOutput]
            .map(item=>item?.get_children().find(child=>child.icon_name));
        const publish=()=>this.pipe?.send('indicators',icons.map(icon=>icon?.visible ? icon.icon_name : null));
        for(const icon of icons.filter(Boolean))
            for(const prop of ['notify::icon-name','notify::visible'])
                this.statusSignals.push([icon,icon.connect(prop,publish)]);
        publish();
    }
    invalidate() {
        this.clips?.cancel();
        this.release();
        this.epoch++;
        this.focus=ime().currentFocus;
        if (this.pipe) this.sync();
    }
    sync() {
        const mode = this.mode;
        if (mode==='hide') {this.pipe.send('hide',this.epoch); return;}
        const m=mode==='static'?this.internal:monitor();
        if (!m) return;
        this.rect=geometry(mode,m,this.settings);
        this.place();
        const p=Clutter.InputContentPurpose;
        const purpose=ime().contentPurpose;
        this.pipe.send('show',this.epoch,mode,this.rect,{
            lang:this.sources.currentSource?.xkbId ?? 'us',private:this.sensitive(),
            terminal:terminal(),numeric:[p.NUMBER,p.DIGITS,p.PHONE].includes(purpose),
            email:purpose===p.EMAIL,url:purpose===p.URL,
            noEmoji:Boolean(ime().contentHints & Clutter.InputContentHintFlags.NO_EMOJI),
        });
        this.surrounding();
    }
    place() {
        if (!this.panel || !this.mapped || this.mode==='hide' || !this.rect) return;
        const {x,y,w,h}=this.rect;
        this.panel.move_resize_frame(false,x,y,w,h);
        const actor=this.panel.get_compositor_private();
        if (actor && this.settings.get_boolean('blur') && !actor.get_effect('uke-blur'))
            actor.add_effect_with_name('uke-blur',new Shell.BlurEffect({mode:Shell.BlurMode.BACKGROUND,radius:24,brightness:1}));
        if (actor && !this.settings.get_boolean('blur') && actor.get_effect('uke-blur')) actor.remove_effect_by_name('uke-blur');
    }
    sensitive() {
        return privateField(ime().contentPurpose,ime().contentHints,this.settings.get_boolean('private')) || !ime().currentFocus;
    }
    surrounding() {
        if (this.mode==='hide' || !this.pipe || this.sensitive() || !this.allowed()) return;
        if (!this.settings.get_boolean('suggest') && !this.settings.get_boolean('auto-cap')) return;
        const ctx=context(...ime().getSurroundingText());
        this.ctx=ctx;
        this.pipe.send('context',this.epoch,this.settings.get_boolean('suggest') ? ctx?.before : null,
            !!ctx && /(^$|[.!?]\s+$|\n$)/u.test(ctx.before));
    }
    key(code,down) {
        if (this.keys.has(code) === down) return;
        if (down) this.keys.add(code); else this.keys.delete(code);
        this.keyboard.notify_keyval(now(),code,down ? Clutter.KeyState.PRESSED : Clutter.KeyState.RELEASED);
    }
    button(code,down) {
        if (this.buttons.has(code) === down) return;
        if (down) this.buttons.add(code); else this.buttons.delete(code);
        this.pointer.notify_button(now(),code,down ? Clutter.ButtonState.PRESSED : Clutter.ButtonState.RELEASED);
    }
    release() {
        for (const key of this.keys) this.key(key,false);
        for (const b of this.buttons) this.button(b,false);
        this.ctx=null;
    }
    receive([op,epoch,a,b]) {
        if (op==='physical') {
            this.physical=epoch;
            if(epoch && this.mode==='dock' && this.autoDock)this.show('hide');
            return;
        }
        if (!this.allowed()) return;
        if (op==='static') {
            if (epoch) {this.show('static');if(this.mode!=='static')this.pipe.send('leave');}
            else if (this.mode==='static') this.show('hide');
            return;
        }
        if (epoch!==this.epoch || this.mode==='hide' || this.focus!==ime().currentFocus) return;
        switch(op) {
        case 'mode': this.show(a); break;
        case 'mapped': this.place(); break;
        case 'resize':
            if (['float','desktop'].includes(this.mode)) {
                const m=monitor();
                const width=Math.round(100*(this.rect.w+2*a)/m.width);
                const height=Math.round(100*(this.rect.h-b)/m.height);
                this.settings.set_int('float-width',Math.max(40,Math.min(100,width)));
                this.settings.set_int('float-height',Math.max(25,Math.min(85,height)));
            }
            break;
        case 'move':
            if (['float','desktop'].includes(this.mode)) {
                const m=monitor(),r=this.rect;
                r.x=Math.max(m.x,Math.min(m.x+m.width-r.w,r.x+Math.round(a)));
                r.y=Math.max(m.y,Math.min(m.y+m.height-r.h,r.y+Math.round(b)));
                this.place();
            }
            break;
        case 'text':
            if (ime().currentFocus && !this.keys.size) ime().commit(a);
            else for (const c of a) {
                const code=Clutter.unicode_to_keysym(c.codePointAt(0));
                this.key(code,true);this.key(code,false);
            }
            break;
        case 'word': {
            if (this.sensitive() || !this.ctx) break;
            const current=context(...ime().getSurroundingText());
            if (!current || current.before!==b || current.next!==this.ctx.next) break;
            const [offset,n,word]=replacement(current,a);
            if (n) ime().delete_surrounding(offset,n);
            ime().commit(word);this.ctx=null;break;
        }
        case 'key': this.key(a,b); break;
        case 'button': this.button(a,b); break;
        case 'pointer': this.pointer.notify_relative_motion(now(),a,b); break;
        case 'scroll': this.pointer.notify_scroll_continuous(now(),a,b,Clutter.ScrollSource.FINGER,0); break;
        case 'clipboard':
            this.clips.read();
            break;
        case 'clear-clips':
            this.clips.clear();
            break;
        case 'paste-image':
            if (!this.keys.size && this.clips.restore(a)) {
                this.key(Clutter.KEY_Control_L,true);
                this.key(Clutter.KEY_v,true);
                this.key(Clutter.KEY_v,false);
                this.key(Clutter.KEY_Control_L,false);
            }
            break;
        case 'quick': Main.panel.statusArea.quickSettings.menu.toggle();break;
        case 'sound': global.display.get_sound_player().play_from_theme('button-pressed','Uke',null); break;
        }
    }
    disable() {
        this.mode="hide";this.trackIndicators();
        this.api?.unexport();
        this.clips?.destroy();
        for (const [object,id] of this.signals) object.disconnect(id);
        this.barrier?.destroy();this.barrier=null;
        this.pipe?.close();this.pipe=null;
        this.process=null;this.client=null;this.panel=null;
        this.release();
        this.keyboard.run_dispose();this.pointer.run_dispose();
    }
}
