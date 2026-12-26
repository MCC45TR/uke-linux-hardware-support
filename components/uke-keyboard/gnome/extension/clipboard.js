// SPDX-License-Identifier: MIT
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Meta from 'gi://Meta';
import St from 'gi://St';

const type = Meta.SelectionType.SELECTION_CLIPBOARD;
const limit = 3 * 1024 * 1024;

// Never wait for an unresponsive clipboard owner in the compositor.
export class Clipboard {
    constructor(extension) {
        this.owner = extension;
        this.selection = global.display.get_selection();
        this.images = new Map();
        this.serial = 0;
        this.listener = this.selection.connect('owner-changed', (_,kind,source) => {
            if (source && kind === type && extension.settings.get_boolean('history'))
                this.read();
        });
    }
    allowed() {
        const e = this.owner;
        return e.pipe && e.allowed() && e.mode !== 'hide' && !e.sensitive();
    }
    cancel() {
        this.request?.cancel();
        this.request = null;
    }
    read() {
        this.cancel();
        if (!this.allowed()) return;
        const types = this.selection.get_mimetypes(type) ?? [];
        if (types.some(s => /password|secret|x-kde-passwordManagerHint/i.test(s))) return;
        const mime = ['image/png','text/plain;charset=utf-8','UTF8_STRING','text/plain'].find(s=>types.includes(s));
        if (!mime) return;
        const e = this.owner;
        const epoch = e.epoch;
        const image = mime === 'image/png';
        const max = image ? limit : 60000;
        const stream = Gio.MemoryOutputStream.new_resizable();
        const request = this.request = new Gio.Cancellable();
        const timer = GLib.timeout_add_once(0,2000,()=>request.cancel());
        this.selection.transfer_async(type,mime,max+1,stream,request,(selection,result)=>{
            if (!request.is_cancelled()) GLib.source_remove(timer);
            try {
                selection.transfer_finish(result);
                stream.close(null);
                if (request.is_cancelled() || epoch !== e.epoch || !this.allowed()) return;
                const bytes = stream.steal_as_bytes();
                if (!bytes.get_size() || bytes.get_size()>max) return;
                const data = bytes.get_data();
                if (!image) {
                    const text = new TextDecoder('utf-8',{fatal:true}).decode(data);
                    if (!text.includes('\0') && JSON.stringify(text).length < 120000)
                        e.pipe.send('clipboard',epoch,text);
                    return;
                }
                for (const previous of this.images.values()) if (bytes.equal(previous)) return;
                const id = ++this.serial;
                this.images.set(id,bytes);
                while (this.images.size > 3) this.images.delete(this.images.keys().next().value);
                const encoded = GLib.base64_encode(data);
                for (let i=0; i<encoded.length; i+=65536)
                    e.pipe.send('png',epoch,id,encoded.slice(i,i+65536),i+65536>=encoded.length);
            } catch { /* Cancelled, malformed or expired selection. */ }
        });
    }
    restore(id) {
        const bytes = this.images.get(id);
        if (!bytes || !this.allowed()) return false;
        St.Clipboard.get_default().set_content(St.ClipboardType.CLIPBOARD,'image/png',bytes);
        return true;
    }
    clear() {
        this.cancel();
        this.images.clear();
    }
    destroy() {
        this.selection.disconnect(this.listener);
        this.clear();
    }
}
