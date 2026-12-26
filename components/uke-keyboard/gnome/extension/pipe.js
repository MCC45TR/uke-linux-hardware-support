// SPDX-License-Identifier: MIT
import Gio from 'gi://Gio';

// One outstanding write per pipe. Never wait for the renderer from Mutter.
export class Pipe {
    constructor(input, output, receive, closed) {
        this.input = new Gio.DataInputStream({base_stream:input});
        this.output = output;
        this.cancel = new Gio.Cancellable();
        this.queue = [];
        this.closed = closed;
        this.receive = receive;
        this.read();
    }
    read() {
        this.input.read_line_async(0, this.cancel, (stream,result) => {
            if (this.cancel.is_cancelled()) return;
            try {
                const [line] = stream.read_line_finish_utf8(result);
                if (line === null || line.length > 131072) return this.close();
                this.receive(JSON.parse(line));
                this.read();
            } catch (error) { console.error(error.message); this.close(); }
        });
    }
    send(...args) {
        if (this.cancel.is_cancelled()) return;
        if (this.queue.length >= 512) return this.close();
        this.queue.push(new TextEncoder().encode(JSON.stringify(args)+'\n'));
        if (this.queue.length === 1) this.flush();
    }
    flush() {
        this.output.write_all_async(this.queue[0],0,this.cancel,(stream,result) => {
            if (this.cancel.is_cancelled()) return;
            try {
                stream.write_all_finish(result);
                this.queue.shift();
                if (this.queue.length) this.flush();
            } catch { this.close(); }
        });
    }
    close() {
        if (this.cancel.is_cancelled()) return;
        this.cancel.cancel();
        this.queue.length = 0;
        this.closed();
    }
}
