// SPDX-License-Identifier: MIT
import {Media} from './media.js';
import Adw from 'gi://Adw?version=1';
import Gdk from 'gi://Gdk?version=4.0';
import Gio from 'gi://Gio';
import GioUnix from 'gi://GioUnix';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk?version=4.0';
import Graphene from 'gi://Graphene';
import {preferences,languages,labels,locale,layout,emoji,modifiers,t,tr,uuid} from './model.js';
import {actions,choices,assignments,defaults} from './actions.js';
import {groups} from './options.js';
import {Pipe} from './pipe.js';

const panel = ARGV.includes('--panel');
const check = ARGV.includes('--check-panel-renderer');
const settings = preferences();
const on = key => settings.get_boolean(key);
const int = key => settings.get_int(key);
const vertical = Gtk.Orientation.VERTICAL;
const box = (direction = Gtk.Orientation.HORIZONTAL, spacing = 5) => new Gtk.Box({orientation:direction,spacing});
const later = (ms,fn) => GLib.timeout_add_once(GLib.PRIORITY_DEFAULT,ms,fn);
const clear = container => {
    while (container.get_first_child()) container.remove(container.get_first_child());
};
const app = new Adw.Application({application_id:'org.senemos.Uke.Keyboard',
    flags:panel || check ? Gio.ApplicationFlags.NON_UNIQUE : Gio.ApplicationFlags.DEFAULT_FLAGS});
const action = (icon,description,fn) => {
    const button = new Gtk.Button({icon_name:icon,tooltip_text:description,focusable:false,css_classes:['flat','circular']});
    button.connect('clicked',fn);
    return button;
};
function chooseLanguage() {
    const names=Object.keys(languages);
    const row=new Adw.ComboRow({title:t('Keyboard language','Klavye dili'),model:Gtk.StringList.new(Object.values(languages)),
        selected:Math.max(0,names.indexOf(settings.get_string('language')))});
    row.connect('notify::selected',()=>settings.set_string('language',names[row.selected]));
    return row;
}
function assignmentGroup() {
    const group = new Adw.PreferencesGroup({title:t('Button assignments','Düğme atamaları')});
    const slots = defaults.map((_,i) => i < 12 ? 'F'+(i+1) :
        (i < 15 ? t('Left button ', 'Sol düğme ') : t('Right button ', 'Sağ düğme ')) + (i%3+1));
    const slot = new Adw.ComboRow({title:t('Button','Düğme'),model:Gtk.StringList.new(slots)});
    const choice = new Adw.ComboRow({title:t('Action','Eylem')});
    let updating = false;
    const sync = () => {
        updating = true;
        const valid = choices.slice(0,slot.selected < 12 ? 12 : choices.length);
        choice.model = Gtk.StringList.new(valid.map(key => actions[key][0]));
        choice.selected = valid.indexOf(assignments(settings.get_strv('actions'))[slot.selected]);
        updating = false;
    };
    slot.connect('notify::selected',sync);
    choice.connect('notify::selected',() => {
        if (updating || choice.selected >= choices.length) return;
        const saved = assignments(settings.get_strv('actions'));
        saved[slot.selected] = choices[choice.selected];
        settings.set_strv('actions',saved);
    });
    const reset = new Adw.ActionRow({title:t('Reset button assignments','Düğme atamalarını sıfırla'), activatable:true});
    reset.add_suffix(new Gtk.Image({icon_name:'edit-undo-symbolic'}));
    reset.connect('activated',() => {settings.reset('actions');sync();});
    sync();
    for (const row of [slot,choice,reset]) group.add(row);
    return group;
}
function preferencesWindow() {
    const win = new Adw.PreferencesWindow({application:app,title:t('Uke Keyboard','Uke Klavye'),default_width:610,default_height:700});
    const page = new Adw.PreferencesPage({title:t('Keyboard','Klavye'),icon_name:'input-keyboard-symbolic'});
    win.add(page);
    const general=new Adw.PreferencesGroup({title:t('Uke Keyboard','Uke Klavye'),description:
        t('Enable Uke Keyboard in GNOME Extensions to type in other apps.','Diğer uygulamalarda yazmak için GNOME Uzantılar’da Uke Keyboard’u etkinleştirin.')});
    page.add(general);
    general.add(chooseLanguage());
    const theme = new Adw.ComboRow({title:t('Theme','Tema'),model:Gtk.StringList.new([
        t('Follow system','Sistemi izle'), t('Light','Açık'), t('Dark','Koyu')]),selected:int('theme')});
    theme.connect('notify::selected',()=>settings.set_int('theme',theme.selected));
    general.add(theme);
    const preview = new Adw.ActionRow({title:t('Try the keyboard','Klavyeyi dene'),activatable:true});
    preview.add_suffix(new Gtk.Image({icon_name:'go-next-symbolic'}));
    preview.connect('activated',()=>new Keyboard().preview());
    general.add(preview);
    for (const [title,options] of groups) {
        const section = new Adw.PreferencesGroup({title});
        page.add(section);
        for (const [key,label,,min,max] of options) {
            const toggle = min===undefined;
            const row = toggle ? new Adw.SwitchRow({title:label}) : Adw.SpinRow.new_with_range(min,max,1);
            row.title=label;
            settings.bind(key,row,toggle?'active':'value',Gio.SettingsBindFlags.DEFAULT);
            section.add(row);
        }
    }
    page.add(assignmentGroup());
    const about = new Adw.PreferencesGroup({description:'Uke Keyboard · 1.1.0'});
    page.add(about);
    win.present();
}
const flags=Gio.SubprocessFlags.STDIN_PIPE|Gio.SubprocessFlags.STDOUT_PIPE;
class Keyboard {
    constructor() {
        this.win = new Adw.ApplicationWindow({application:app,title:'Uke Keyboard',decorated:!panel,focusable:!panel});
        this.win.add_css_class('uke');
        this.content=box(vertical,0);
        this.win.content=this.content;
        this.body=box(vertical,5);
        this.body.add_css_class('deck');
        this.body.vexpand=true;
        this.state={lang:tr?'tr':'us',shift:false,caps:false,symbols:false};
        this.contacts=new Map();
        this.generation=0;
        this.clips=[];
        this.images=[];
        this.epoch=0;
        this.mode='hide';
        this.toolbar=box();
        this.toolbar.add_css_class('tools');
        this.choices=box();
        this.choices.hexpand=true;
        this.choices.halign=Gtk.Align.CENTER;
        this.keys=box(vertical);
        this.keys.vexpand=true;
        this.body.append(this.toolbar);
        this.body.append(this.keys);
        this.css=new Gtk.CssProvider();
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(),this.css,Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION);
        this.style();
        if (panel) {
            this.content.append(this.body);
            const activity = new Gtk.EventControllerLegacy({propagation_phase:Gtk.PropagationPhase.CAPTURE});
            activity.connect('event',(_,event)=>{
                if([Gdk.EventType.TOUCH_BEGIN,Gdk.EventType.BUTTON_PRESS,Gdk.EventType.TOUCH_UPDATE].includes(event.get_event_type()))
                    this.wake();
                return false;
            });
            this.win.add_controller(activity);
            this.win.connect('map',()=>this.send('mapped'));
            this.channel = new Pipe(new GioUnix.InputStream({fd:0}),new GioUnix.OutputStream({fd:1}),msg=>this.receive(msg),()=>this.quit());
            this.proc=Gio.Subprocess.new(['/usr/bin/uke-gnome-keyboard-rs','--engine'],flags);
            this.engine=new Pipe(this.proc.get_stdout_pipe(),this.proc.get_stdin_pipe(),msg=>this.result(msg),()=>this.quit());
        }
        const id=settings.connect('changed',()=>{this.style();this.render();});
        this.win.connect('close-request',()=>{settings.disconnect(id);this.reset();Gtk.StyleContext.remove_provider_for_display(Gdk.Display.get_default(),this.css);return false;});
    }
    wake() {
        if (this.dimTimer) GLib.source_remove(this.dimTimer);
        this.dimTimer=0;
        this.body.opacity=1;
        this.body.margin_top=0;
        this.body.margin_start=0;
        if (this.mode==='static' && on('protect-screen')) {
            this.dimTimer=later(120000,()=>{
                this.dimTimer=0;
                this.body.opacity=0.45;
                this.body.margin_top=4;
                this.body.margin_start=4;
            });
        }
    }
    style() {
        this.css.load_from_string(`
            .uke .deck {background:alpha(@window_bg_color,${int('opacity')/100});padding:5px 8px 9px;}
            .uke .tools button {min-height:25px; min-width:25px; padding:3px 6px;}
            .uke .cap {min-width:0;min-height:0;padding:0 2px;border-radius:10px;
                background:alpha(@card_bg_color,${int('key-opacity')/100});color:@window_fg_color;box-shadow:0 1px 2px alpha(black,.17);
                font-weight:500;font-size:${int('font')}px;}
            .uke .cap.special {background:alpha(@window_fg_color,.09);font-size:${Math.min(15,int('font'))}px;}
            .uke .cap:hover {background:alpha(@accent_bg_color,.22);}
            .uke .cap.accent,.uke .cap.pressed,.uke .cap:active {background:@accent_bg_color;color:@accent_fg_color;}
            .uke .pad {background:alpha(@window_fg_color,.055);border-radius:18px;border:1px solid alpha(@window_fg_color,.14);}
            .uke .cap.selected {outline:3px solid @accent_bg_color;}
            window.uke.panel {background:transparent;border-radius:0;box-shadow:none;}
        `);
    }
    preview() {
        this.win.set_default_size(880,440);
        this.content.append(new Adw.HeaderBar());
        this.entry=new Gtk.Entry({placeholder_text:t('Type here','Buraya yazın'),margin_start:12,margin_end:12,margin_top:6,margin_bottom:10});
        this.content.append(this.entry);
        this.content.append(this.body);
        this.mode='dock';
        this.render();
        this.win.present();
        this.entry.grab_focus();
    }
    send(op,...args) {
        if (panel) { this.channel.send(op,this.epoch,...args);return; }
        if (op==='text') {
            const e=this.entry;
            const cursor=e.get_position();
            const chars=Array.from(e.text);
            chars.splice(cursor,0,...Array.from(args[0]));
            e.text=chars.join('');e.set_position(cursor+Array.from(args[0]).length);
        } else if (op==='key' && args[1]) {
            const e=this.entry,c=e.get_position(),a=Array.from(e.text);
            if(args[0]===Gdk.KEY_BackSpace && c>0){a.splice(c-1,1);e.text=a.join('');e.set_position(c-1);}
            if(args[0]===Gdk.KEY_Left)e.set_position(Math.max(0,c-1));
            if(args[0]===Gdk.KEY_Right)e.set_position(Math.min(a.length,c+1));
        } else if (op==='mode') {
            if(args[0]==='hide') this.win.close();
            else {this.mode=args[0];this.render();}
        }
    }
    quit() {
        this.stopVoice();
        this.proc?.force_exit();
        app.quit();
    }
    reset() {
        this.generation++;
        this.media?.destroy();this.media=null;
        this.stopVoice();
        this.png=null;
        this.before=null;this.shareText=null;
        this.page=null;
        this.items=null;this.index=0;
        this.state.shift=false;
        this.state.symbols=false;
        for(const c of this.contacts.values()) this.cancel(c);
        this.contacts.clear();
        this.endPad();
        clear(this.choices);
    }
    seat(request='') {
        this.engine?.send('seat',this.external,on('with-keyboard'),on('gamepad') && this.mode!=='hide',request);
    }
    receive([op,id,a,b,c]) {
        if(op==='indicators'){
            this.indicators=id;
            if(this.state.desktop)this.tools();
            return;
        }
        if(op==='seat'){this.external=id;this.seat();return;}
        if(op==='leave'){this.seat('leave');return;}
        if(op==='hide'||op==='show'){
            this.reset();this.epoch=id;
            this.mode=op==='hide'?'hide':a;
            this.wake();
            this.seat();
            if(op==='hide'){this.win.visible=false;return;}
            Object.assign(this.state,c);
            this.systemLang=c.lang;
            this.win.add_css_class('panel');
            this.win.set_default_size(b.w,b.h);
            this.render();
            this.win.visible=true;
            // Mutter can retain the previous layout's minimum height on the
            // first configure. Recheck once after GTK has allocated the new grid.
            let allocated=false;
            this.win.add_tick_callback(()=>{
                if(id!==this.epoch)return false;
                if(!allocated){allocated=true;return true;}
                if(this.win.get_height()!==b.h || this.win.get_width()!==b.w)this.send('mapped');
                return false;
            });
            return;
        }
        if(id!==this.epoch || this.state.private || this.mode==='hide')return;
        if(op==='context'){
            this.before=a;
            this.generation++;
            clear(this.choices);
            if(on('auto-cap') && !this.state.desktop && !this.state.symbols && !this.contacts.size && this.state.shift!==b && !this.state.caps){
                this.state.shift=b;this.render();
            }
            if(on('suggest') && a!==null)
                this.engine.send('words',this.generation,locale(this.state.lang),a,Math.min(6,Math.max(2,Math.floor(this.win.get_width()/210))));
        }
        if(op==='png'){
            if(this.png?.id!==a)this.png={id:a,data:''};
            this.png.data+=b;
            if(!c)return;
            const bytes=GLib.base64_decode(this.png.data);
            this.png=null;
            try {
                const header=new DataView(bytes.buffer,bytes.byteOffset,bytes.length);
                const width=header.getUint32(16),height=header.getUint32(20);
                if(header.getUint32(0)!==0x89504e47 || header.getUint32(12)!==0x49484452 ||
                    !width || !height || width>8192 || height>8192 || width*height>4194304)return;
                const texture=Gdk.Texture.new_from_bytes(new GLib.Bytes(bytes));
                this.images.unshift({id:a,texture});
                this.images.length=Math.min(this.images.length,3);
                if(this.page==='clipboard')this.clipboard();
            }catch { /* Ignore unsupported images. */ }
        }
        if(op==='clipboard') {
            this.clips=[a,...this.clips.filter(v=>v!==a)].slice(0,50);
            while(this.clips.join('').length>260000)this.clips.pop();
            if(this.page==='clipboard')this.clipboard();
        }
    }
    result([op,a,b,c]) {
        if(op==='hardware'){
            this.channel.send('physical',a);
            if(a!==this.hardware||b!==this.mouse){
                this.hardware=a;this.mouse=b;
                if(this.mode==='static')this.render();
            }
            return;
        }
        if(op==='static'){this.channel.send('static',a);return;}
        if(this.mode==='hide')return;
        if(op==='game'){this.game(a);return;}
        if(op==='move')this.send('pointer',a*int('pad-speed')/100,b*int('pad-speed')/100);
        if(op==='scroll'){const d=on('natural')?-1:1;this.send('scroll',a*d,b*d);}
        if(op==='drag')this.send('button',1,a);
        if(op==='tap')this.click(a===273?3:2);
        if(op==='double'){this.send('button',1,false);this.click(1);}
        if(op==='edge')this.velocity=[a,b];
        if(a!==this.generation || this.state.private)return;
        if(op==='words'||op==='glide') {
            clear(this.choices);
            for(const word of b){
                const button=new Gtk.Button({label:word,focusable:false,css_classes:['flat']});
                button.get_child().ellipsize=3;button.get_child().max_width_chars=14;
                button.connect('clicked',()=>{
                    if(a!==this.generation)return;
                    if(op==='words')this.send('word',word,this.before);
                    else this.send('text',word+' ');
                });
                this.choices.append(button);
            }
        }
        if(op==='devices') {
            this.list(b.map((name,i)=>[name,()=>{this.engine.send('share',a,i,this.shareText);this.shareText=null;this.render();}]));
        }
        if(op==='shared') this.message(b?t('Sent','Gönderildi'):t('Unavailable','Kullanılamıyor'));
    }
    click(n){this.send('button',n,true);this.send('button',n,false);}
    message(text) {clear(this.choices);this.choices.append(new Gtk.Label({label:text,ellipsize:3}));}
    tools() {
        clear(this.toolbar);
        const add=(icon,name,fn)=>this.toolbar.append(action(icon,name,fn));
        if(this.page) add('go-previous-symbolic',t('Back','Geri'),()=>this.render());
        else add('view-grid-symbolic',t('Modes','Kipler'),()=>this.modes());
        if(['float','desktop'].includes(this.mode)){
            const handle=action('list-drag-handle-symbolic',t('Move','Taşı'),()=>{});
            const drag=new Gtk.GestureDrag();
            drag.connect('drag-update',(_,x,y)=>this.send('move',x,y));
            handle.add_controller(drag);this.toolbar.append(handle);
            const grip=action('view-fullscreen-symbolic',t('Drag to resize','Boyutlandırmak için sürükle'),()=>{});
            const resize=new Gtk.GestureDrag();
            resize.connect('drag-end',(_,x,y)=>this.send('resize',x,y));
            grip.add_controller(resize);
            this.toolbar.append(grip);
        }
        if(!this.state.private && panel) {
            add('edit-paste-symbolic',t('Clipboard','Pano'),()=>{this.clipboard();this.send('clipboard');});
            add(this.voice?'media-playback-stop-symbolic':'audio-input-microphone-symbolic',t('Dictation','Dikte'),()=>this.dictate());
        }
        this.toolbar.append(this.choices);
        if(this.state.desktop && on('indicators')){
            for(const [i,icon] of (this.indicators??[]).entries()) if(icon && on(['wifi','bluetooth','audio'][i]))
                add(icon,t('Quick settings','Hızlı ayarlar'),()=>this.send('quick'));
        }
        if(this.state.desktop && on('media')){
            if(panel && !this.state.private && (on('media-title') || on('media-seek'))){
                this.media ??= new Media(settings);
                this.toolbar.append(this.media.box);
            }
            if(on('media-buttons'))
                for(const [icon,name] of [['skip-backward','AudioPrev'],['playback-start','AudioPlay'],['skip-forward','AudioNext']])
                    add('media-'+icon+'-symbolic',name,()=>this.stroke(name));
        }
        add('preferences-system-symbolic',t('Settings','Ayarlar'),()=>{
            if(panel)Gio.Subprocess.new(['/usr/bin/uke-gnome-keyboard-rs','--settings'],0);
            else preferencesWindow();
        });
        add('go-down-symbolic',t('Hide','Gizle'),()=>this.send('mode','hide'));
    }
    render() {
        if(this.mode==='hide')return;
        this.page=null;
        this.items=null;this.index=0;
        const s=this.state;
        this.slots=assignments(settings.get_strv('actions'));
        const lang=settings.get_string('language');
        s.lang=lang==='system'?(this.systemLang??(tr?'tr':'us')):lang;
        s.desktop=['desktop','static'].includes(this.mode);
        this.tools();
        clear(this.keys);
        const {rows,alternatives}=layout(s,settings);
        this.alternatives=alternatives;
        this.buttons=[];
        const grid=box(vertical);
        grid.homogeneous=true;grid.vexpand=true;
        for(const row of rows){
            const line=new Gtk.Grid({column_homogeneous:true,column_spacing:5,vexpand:true,hexpand:true});
            let col=0;
            for(const [i,key] of row.entries()){
                if(on('split') && this.mode==='dock' && i===Math.floor(row.length/2))col+=4;
                const width=key==='space'?9:key==='Return'||key==='BackSpace'?3:2;
                const button=this.cap(key);
                line.attach(button,col,0,width,1);
                col+=width;
            }
            grid.append(line);
        }
        const pad=s.desktop?this.touchpad():null;
        if(pad && on('pad-above'))this.keys.append(pad);
        if(!(this.mode==='static' && this.hardware && on('with-keyboard')))this.keys.append(grid);
        if(pad && !on('pad-above'))this.keys.append(pad);
    }
    cap(key) {
        const fn=this.fn && /^F([1-9]|1[0-2])$/.test(key) ? actions[this.slots[Number(key.slice(1))-1]] : null;
        const label=key==='space'?(languages[this.state.lang]??this.state.lang):labels[key]??key;
        const classes=['cap'];
        if(key==='Return'||(key==='Fn' && this.fn)||key==='Shift'&&(this.state.shift||this.state.caps))classes.push('accent');
        if(key.length>1)classes.push('special');
        const button=new Gtk.Button({label,css_classes:classes,focusable:false,hexpand:true,vexpand:true});
        if(fn){
            button.icon_name=fn[2];button.tooltip_text=fn[0];
            if(fn[1].startsWith('MonBrightness'))button.label=fn[1].endsWith('Up')?'☀ +':'☀ −';
        }else{
            const text=button.get_child();
            text.ellipsize=3;
            const hint=this.alternatives.get(key)?.[0];
            if(hint && on('alternate-hints') && !this.state.desktop){
                const overlay=new Gtk.Overlay();
                button.child=null;
                overlay.child=text;
                overlay.add_overlay(new Gtk.Label({label:hint,halign:Gtk.Align.END,valign:Gtk.Align.START,
                    css_classes:['caption','dim-label']}));
                button.child=overlay;
            }
        }
        this.buttons.push([key,button]);
        const drag=new Gtk.GestureDrag({propagation_phase:Gtk.PropagationPhase.CAPTURE});
        drag.connect('drag-begin',(_,x,y)=>{
            drag.set_state(Gtk.EventSequenceState.CLAIMED);
            this.press(button,key,x,y);
        });
        drag.connect('drag-update',(_,x,y)=>this.motion(button,x,y));
        drag.connect('drag-end',(_,x,y)=>this.release(button,x,y));
        drag.connect('cancel',()=>{this.cancel(this.contacts.get(button));this.contacts.delete(button);});
        button.add_controller(drag);
        return button;
    }
    point(button,x,y) {
        const [,p]=button.compute_point(this.keys,new Graphene.Point({x,y}));
        return [p.x,p.y];
    }
    press(button,key,x,y) {
        const c={button,key,x,y,trace:[],used:false};
        this.contacts.set(button,c);button.add_css_class('pressed');
        this.typed=GLib.get_monotonic_time();
        if(panel && on('sound'))this.send('sound');
        if(panel && on('haptic'))Gio.DBus.session.call('org.sigxcpu.Feedback','/org/sigxcpu/Feedback',
            'org.sigxcpu.Feedback.Haptic','Vibrate',new GLib.Variant('(sa(du))',['org.senemos.Uke.Keyboard',[[1,10]]]),null,
            Gio.DBusCallFlags.NO_AUTO_START,300,null,null);
        for(const other of this.contacts.values())if(other!==c && modifiers.has(other.key))other.used=true;
        if(modifiers.has(key) || ['BackSpace','Left','Right','Up','Down','Delete'].includes(key)){
            c.code=Gdk.keyval_from_name(key==='Shift'?'Shift_L':key);
            this.send('key',c.code,true);
            return;
        }
        if(on('preview')&&!this.state.private&&key.length===1)this.message(key);
        if(/^\p{L}$/u.test(key) && on('glide') && !this.state.private)c.trace.push(this.point(button,x,y).join(','));
        if(this.alternatives.has(key))c.timer=later(int('hold'),()=>{
            c.timer=0;c.used=true;
            this.list(this.alternatives.get(key).map(ch=>[ch,()=>{this.send('text',ch);this.render();}]));
        });
    }
    motion(button,x,y){
        const c=this.contacts.get(button);
        if(!c || Math.hypot(x,y)<8)return;
        if(c.timer){GLib.source_remove(c.timer);c.timer=0;}
        if(c.trace.length && c.trace.length<96)c.trace.push(this.point(button,c.x+x,c.y+y).join(','));
    }
    cancel(c){
        if(!c)return;
        if(c.timer)GLib.source_remove(c.timer);
        if(c.code)this.send('key',c.code,false);
        c.button.remove_css_class('pressed');
    }
    release(button,x,y) {
        const c=this.contacts.get(button);
        if(!c)return;
        this.contacts.delete(button);this.cancel(c);
        if(c.used){if(this.needsRender && !this.contacts.size){this.needsRender=false;this.render();}return;}
        if(c.key==='Shift'){this.activate('Shift');return;}
        if(c.code)return;
        if(on('slide') && y>this.keys.get_height()*0.5 && Math.abs(x)<40){this.send('mode','hide');return;}
        if(c.trace.length>2 && Math.hypot(x,y)>button.get_width() && this.engine){
            const letters=this.buttons.filter(([k])=>/^\p{L}$/u.test(k)).map(([k,b])=>
                [k.toLocaleLowerCase(this.state.lang.startsWith('tr')?'tr':'en'),...this.point(b,b.get_width()/2,b.get_height()/2),b.get_width()/2].join(','));
            this.engine.send('glide',++this.generation,locale(this.state.lang),letters,c.trace,this.state.shift,this.state.caps);
            return;
        }
        if(Math.abs(x)>button.get_width() || Math.abs(y)>button.get_height())return;
        this.activate(c.key);
    }
    stroke(key){
        const code=Gdk.keyval_from_name(key);
        this.send('key',code,true);this.send('key',code,false);
    }
    runAction(id){
        const [,key]=actions[id];
        if(['copy','paste','clipboard'].includes(id)){
            if(this.state.private || !panel)return;
            if(id==='clipboard'){this.clipboard();this.send('clipboard');return;}
            this.send('key',Gdk.KEY_Control_L,true);
            this.stroke(key);
            this.send('key',Gdk.KEY_Control_L,false);
        }else if(key)this.stroke(key);
    }
    activate(key){
        if(key==='Fn'){this.fn=!this.fn;return this.render();}
        if(this.fn && /^F([1-9]|1[0-2])$/.test(key))return this.runAction(this.slots[Number(key.slice(1))-1]);
        const s=this.state;
        if(key==='hide')return this.send('mode','hide');
        if(key==='language')return this.list(Object.entries(languages).map(([id,name])=>[name,()=>{settings.set_string('language',id);this.render();}]));
        if(key==='emoji')return !s.private && !s.noEmoji && this.emojis(0);
        if(key==='symbols'||key==='abc'){s.symbols=!s.symbols;s.shift=false;return this.render();}
        if(key==='Caps_Lock'){s.caps=!s.caps;return this.render();}
        if(key==='Shift'){
            const time=GLib.get_monotonic_time();
            if(s.caps){s.caps=false;s.shift=false;}
            else if(time-this.shiftTime<400000){s.caps=true;s.shift=false;}
            else s.shift=!s.shift;
            this.shiftTime=time;return this.render();
        }
        if(key==='space'||Array.from(key).length===1){
            clear(this.choices);
            const character=key==='space'?' ':key;
            const chord=[...this.contacts.values()].some(c=>modifiers.has(c.key));
            if (chord) {
                const code=Gdk.unicode_to_keyval(character.toLocaleLowerCase(s.lang.startsWith('tr')?'tr':'en').codePointAt(0));
                this.send('key',code,true);this.send('key',code,false);
            } else this.send('text',character);
            if(s.shift){s.shift=false;this.needsRender=true;}
            if(this.needsRender && !this.contacts.size){this.needsRender=false;this.render();}
        }else this.stroke(key);
    }
    list(items){
        this.page='list';this.tools();clear(this.keys);
        this.items=[];this.index=0;
        const list=box(vertical);
        const scroll=new Gtk.ScrolledWindow({child:list,vexpand:true,hscrollbar_policy:Gtk.PolicyType.NEVER});
        if(!items.length)list.append(new Adw.StatusPage({title:t('Nothing available','Kullanılabilir öğe yok'),icon_name:'edit-paste-symbolic'}));
        for(const [title,fn,extras=[]] of items){
            const line=box();
            const btn=new Gtk.Button({label:title,hexpand:true,focusable:false});
            btn.get_child().ellipsize=3;
            btn.connect('clicked',fn);
            line.append(btn);
            this.items.push(btn);
            for(const e of extras)line.append(e);
            list.append(line);
        }
        this.keys.append(scroll);
    }
    modes(){
        const modes=[['dock',t('Docked','Sabit')],['float',t('Floating','Yüzen')],['desktop',t('Desktop and touchpad','Masaüstü ve dokunmatik yüzey')]];
        const items=modes.map(([id,name])=>[name,()=>this.send('mode',id)]);
        if(this.external)items.push([t('Laptop mode','Dizüstü modu'),()=>this.seat('enter')]);
        for(const [key,name] of [['private',t('Private typing','Gizli yazma')],['split',t('Split keyboard','Bölünmüş klavye')]])
            items.push([(on(key)?'✓  ':'')+name,()=>settings.set_boolean(key,!on(key))]);
        this.list(items);
    }
    emojis(page){
        this.page='emoji';this.tools();clear(this.keys);
        this.items=[];this.index=0;
        const grid=new Gtk.Grid({column_homogeneous:true,row_homogeneous:true,row_spacing:4,column_spacing:4,vexpand:true});
        emoji(page).forEach((ch,i)=>{
            const button=new Gtk.Button({label:ch,focusable:false,css_classes:['cap']});
            button.connect('clicked',()=>this.send('text',ch));
            grid.attach(button,i%10,Math.floor(i/10),1,1);
            this.items.push(button);
        });
        this.keys.append(grid);
        const nav=box();
        nav.halign=Gtk.Align.CENTER;
        nav.append(action('go-previous-symbolic',t('Previous','Önceki'),()=>this.emojis(Math.max(0,page-1))));
        nav.append(action('go-next-symbolic',t('Next','Sonraki'),()=>this.emojis(page+1)));
        this.keys.append(nav);
    }
    gallery(selected=null){
        if(this.state.private)return;
        this.page='gallery';this.tools();clear(this.keys);
        this.items=[];this.index=0;
        const row=box();
        row.homogeneous=true;
        row.vexpand=true;
        for(const image of selected?[selected]:this.images){
            const picture=new Gtk.Picture({paintable:image.texture,can_shrink:true,content_fit:Gtk.ContentFit.CONTAIN});
            const item=new Gtk.Button({child:picture,focusable:false,hexpand:true});
            item.connect('clicked',()=>this.gallery(selected?null:image));
            row.append(item);
            this.items.push(item);
        }
        this.keys.append(row);
        if(selected){
            const paste=new Gtk.Button({label:t('Paste image','Görseli yapıştır'),focusable:false,css_classes:['suggested-action']});
            paste.connect('clicked',()=>{this.send('paste-image',selected.id);this.render();});
            this.keys.append(paste);
            this.items.push(paste);
        }
    }
    clipboard(){
        if(this.state.private)return;
        const pins=settings.get_strv('pins');
        const items=[...new Set([...pins,...this.clips])].map(text=>{
            const pinned=pins.includes(text);
            const pin=action(pinned?'starred-symbolic':'non-starred-symbolic',t('Pin','Sabitle'),()=>{
                const next=pinned?pins.filter(x=>x!==text):[text,...pins].slice(0,20);
                if(new TextEncoder().encode(next.join('')).length>48000){
                    this.message(t('Pin limit reached','Sabitleme sınırına ulaşıldı'));return;
                }
                settings.set_strv('pins',next);
                this.clipboard();
            });
            const share=action('send-to-symbolic',t('Share','Paylaş'),()=>{
                this.shareText=text;this.engine.send('devices',++this.generation);
            });
            return [text.slice(0,80).replace(/\s+/g,' '),()=>{this.send('text',text);this.render();},[pin,share]];
        });
        if(this.images.length)items.unshift([t('Images','Görseller')+' ('+this.images.length+')',()=>this.gallery()]);
        if(this.clips.length || this.images.length)items.push([t('Clear recent items','Son öğeleri temizle'),()=>{
            this.clips=[];this.images=[];this.send('clear-clips');this.clipboard();
        }]);
        this.list(items);this.page='clipboard';
    }
    touchpad(){
        const pad=box(vertical);
        pad.halign=Gtk.Align.CENTER;
        const available=(this.win.default_width||800)-(on("side-controls")?120:20);
        const fit=on("side-controls") && on("fit-sides");
        const width=Math.min(available,Math.round((this.win.default_width||800)*int("pad-width")/100));
        pad.set_size_request(fit?available:width,this.mouse && on("shrink")?58:100);
        pad.vexpand=true;
        pad.add_css_class('pad');
        const area=new Gtk.DrawingArea({vexpand:true,hexpand:true});
        pad.append(area);
        const drag=new Gtk.GestureDrag();
        const zoom=new Gtk.GestureZoom();
        const update=(fingers,x,y)=>{
            const guard=on('guard') && GLib.get_monotonic_time()-this.typed<180000;
            this.engine?.send('pad',fingers,x,y,guard);
            if(on('edge') && fingers===1)this.engine?.send('edge',area.get_width(),area.get_height(),this.buttonHeld);
        };
        const begin=(x,y)=>{
            if(this.retouch){GLib.source_remove(this.retouch);this.retouch=0;}
            this.padStart=[x,y]; update(1,x,y);
            this.hold=later(430,()=>{this.hold=0;this.engine?.send('hold');});
        };
        drag.connect('drag-begin',(_,x,y)=>begin(x,y));
        drag.connect('drag-update',(_,x,y)=>{
            if(!this.padStart)return;
            update(1,x+this.padStart[0],y+this.padStart[1]);
            if(this.velocity?.some(v=>v!==0) && !this.edgeTimer){
                this.edgeTimer=GLib.timeout_add(0,16,()=>{
                    if(!this.padStart||!this.velocity?.some(v=>v!==0)){this.edgeTimer=0;return false;}
                    this.send('pointer',this.velocity[0]*.016,this.velocity[1]*.016);return true;
                });
            }
        });
        const finish=()=>{
            if(this.hold)GLib.source_remove(this.hold);
            this.hold=0;this.padStart=null;
            update(0,0,0);
            if(this.retouch)GLib.source_remove(this.retouch);
            this.retouch=later(on('drag-lock')?650:170,()=>{this.retouch=0;this.endPad();});
        };
        drag.connect('drag-end',finish);drag.connect('cancel',()=>this.endPad());
        for(const event of ['begin','update'])zoom.connect(event,gesture=>{
            const [ok,x,y]=gesture.get_bounding_box_center();
            if(ok)update(2,x,y);
        });
        zoom.connect('end',finish);zoom.connect('cancel',()=>this.endPad());
        area.add_controller(drag);area.add_controller(zoom);
        const buttons=box();buttons.homogeneous=true;
        for(const [name,id] of [[t('Left','Sol'),1],[t('Middle','Orta'),2],[t('Right','Sağ'),3]]){
            if(!on(['left-button','middle-button','right-button'][id-1]))continue;
            const btn=new Gtk.Button({label:name,focusable:false,css_classes:['flat']});
            const gesture=new Gtk.GestureClick();
            gesture.connect('pressed',()=>{this.buttonHeld=true;this.send('button',id,true);});
            for(const signal of ['released','cancel'])gesture.connect(signal,()=>{this.buttonHeld=false;this.send('button',id,false);});
            btn.add_controller(gesture);buttons.append(btn);
        }
        if(buttons.get_first_child())pad.append(buttons);
        if(!on('side-controls'))return pad;
        const row=box();
        row.halign=Gtk.Align.CENTER;
        for(const start of [12,15]){
            const side=box(vertical,0);
            side.homogeneous=true;
            for(const id of this.slots.slice(start,start+3)){
                if(id==='hidden'||(this.state.private && ['copy','paste','clipboard'].includes(id)))continue;
                const [title,,icon]=actions[id];
                const btn=action(icon,title,()=>this.runAction(id));
                btn.vexpand=true;
                side.append(btn);
            }
            row.append(side);
            if(start===12)row.append(pad);
        }
        return row;
    }
    endPad(){
        for(const name of ['hold','retouch','edgeTimer'])if(this[name]){GLib.source_remove(this[name]);this[name]=0;}
        this.padStart=null;this.velocity=null;this.engine?.send('cancel');
    }
    game(key){
        if(!on('gamepad')||!this.buttons?.length)return;
        if(this.page){
            if(key==="back" || key==="dismiss")this.render();
            else if(key==="accept")this.items?.[this.index??0]?.emit("clicked");
            else if(this.items?.length){
                const stride=this.page==="emoji"?10:1;
                const delta=({up:-stride,down:stride,left:-1,right:1})[key]??0;
                this.items[this.index??0]?.remove_css_class("suggested-action");
                this.index=((this.index??0)+delta+this.items.length)%this.items.length;
                this.items[this.index].add_css_class("suggested-action");
            }
            return;
        }
        const buttons=this.buttons;
        let index=this.index??0;
        if(!buttons[index])index=0;
        buttons[index][1].remove_css_class('selected');
        if(['up','down','left','right'].includes(key)){
            const center=b=>this.point(b,b.get_width()/2,b.get_height()/2);
            const [x,y]=center(buttons[index][1]);
            let best=Infinity;
            buttons.forEach(([,btn],i)=>{
                const [u,v]=center(btn);
                const distance=({up:y-v,down:v-y,left:x-u,right:u-x})[key];
                const cross=['up','down'].includes(key)?Math.abs(x-u):Math.abs(y-v);
                if(distance>2 && distance+cross*2<best){index=i;best=distance+cross*2;}
            });
            buttons[index][1].add_css_class('selected');this.index=index;
        }else if(key==='back' || key==='dismiss')this.page?this.render():this.send('mode','hide');
        else this.activate(({accept:buttons[index][0],enter:'Return',backspace:'BackSpace',shift:'Shift',extra:'emoji'})[key]??key);
    }
    stopVoice(){
        if(this.voiceTimer){GLib.source_remove(this.voiceTimer);this.voiceTimer=0;}
        if(this.voice){this.voice.force_exit();this.voice=null;}
    }
    dictate(){
        if(this.state.private || !panel)return;
        if(this.voice){
            if(!this.stopping){
                this.stopping=true;
                this.voice.get_stdin_pipe().write_all_async(new Uint8Array([83]),0,null,null);
            }
            return;
        }
        this.stopping=false;
        const voice=Gio.Subprocess.new(['/usr/libexec/uke-gnome-dictation','--session',
            new Gio.Credentials().get_unix_pid().toString(),locale(this.state.lang)],flags);
        this.voice=voice;this.tools();
        const input=new Gio.DataInputStream({base_stream:voice.get_stdout_pipe()});
        const done=()=>{this.stopVoice();this.tools();clear(this.choices);};
        const read=()=>input.read_line_async(0,null,(stream,result)=>{
            if(this.voice!==voice)return;
            const [line]=stream.read_line_finish_utf8(result);
            if(line==='R'||line==='D'){
                this.message(line==='R'?t('Listening…','Dinleniyor…'):t('Transcribing…','Yazıya çevriliyor…'));
                read();
            }else{
                done();
                if(line?.startsWith('T') && !this.state.private)this.send('text',line.slice(1));
                else this.message(t('No speech detected','Konuşma algılanmadı'));
            }
        });
        this.voiceTimer=later(72000,()=>{this.voiceTimer=0;done();});
        read();
    }
}
let failed=false;
app.connect('activate',()=>{
    try {
        const updateTheme=()=>Adw.StyleManager.get_default().color_scheme=[
            Adw.ColorScheme.DEFAULT,Adw.ColorScheme.FORCE_LIGHT,Adw.ColorScheme.FORCE_DARK][int('theme')];
        updateTheme();
        settings.connect('changed::theme',updateTheme);
        if(panel){app.hold();new Keyboard();return;}
        if(check||ARGV.includes('--preview')){
            const k=new Keyboard();
            k.preview();
            if(check){
                later(500,()=>{
                    try{
                        if(k.buttons.length<30 || k.buttons.some(([,btn])=>!btn.get_width()))throw Error('Empty GTK layout');
                        k.activate('ü');k.activate('ğ');k.activate('BackSpace');
                        if(k.entry.text!=='ü')throw Error('Input');
                        k.activate('symbols');k.activate('abc');k.emojis(0);k.modes();
                        k.send('mode','desktop');k.activate('Fn');k.activate('Fn');k.send('mode','dock');
                        preferencesWindow();
                        print('GTK 4 / libadwaita OK');
                    }catch(e){failed=true;console.error(e);}
                    app.quit();
                });
            }
        }else preferencesWindow();
    }catch(e){console.error(e);failed=true;app.quit();}
});
app.run([]);
if(failed)throw Error('Keyboard startup or test failed');
