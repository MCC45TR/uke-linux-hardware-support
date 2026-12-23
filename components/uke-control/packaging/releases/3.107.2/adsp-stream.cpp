// SPDX-License-Identifier: MIT
// Compressed playback transport for the fitted Uke route. The caller must
// already own the selected backend. Never change any mixer or volume control.
#include <algorithm>
#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <fcntl.h>
#include <fstream>
#include <poll.h>
#include <sound/asound.h>
#include <sound/compress_offload.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <vector>

using Bytes = std::vector<unsigned char>;
static unsigned be(const Bytes &b, size_t pos, size_t n) {
    unsigned value = 0;
    while (n--) value = value * 256 + b.at(pos++);
    return value;
}
static bool format(const Bytes &b, snd_codec &c) {
    c = {};
    c.sample_rate = 48000;
    c.ch_in = c.ch_out = 2;
    if (b.size() < 8) return false;
    if (!memcmp(b.data(), "fLaC", 4)) {
        if (b.size() <= 42 || (b[4] & 127) != 0 || be(b,5,3) != 34 ||
            (be(b,18,3) >> 4) != 48000 || ((b[20] >> 1) & 7) != 1) return false;
        c.id = SND_AUDIOCODEC_FLAC;
        c.format = SND_AUDIOSTREAMFORMAT_FLAC;
        auto &flac = c.options.flac_d;
        flac.sample_size = ((be(b,20,2) >> 4) & 31) + 1;
        flac.min_blk_size = be(b,8,2);
        flac.max_blk_size = be(b,10,2);
        const auto lo = be(b,12,3), hi = be(b,15,3);
        if (lo > 65535 || hi > 65535 || (hi && hi < lo)) return false;
        flac.min_frame_size = lo;
        flac.max_frame_size = hi;
        size_t off = 4;
        for (;;) {
            if (b.size() - off < 4 || (b[off] & 127) == 127) return false;
            const bool last = (b[off] & 128) != 0;
            const size_t length = be(b,off+1,3);
            off += 4;
            if (length > b.size() - off) return false;
            off += length;
            if (last) break;
        }
        return (flac.sample_size == 16 || flac.sample_size == 24) &&
               flac.min_blk_size >= 16 && flac.max_blk_size >= flac.min_blk_size &&
               b.size() - off >= 6 && (be(b,off,2) & 0xfffe) == 0xfff8;
    }
    for (size_t at = 0; at < b.size();) {
        // MPEG-4 ADTS, AAC LC, stereo 48 kHz, one access unit per frame.
        if (b.size() - at < 7 || b[at] != 255 || (b[at+1] & 254) != 240 ||
            (b[at+2] & 253) != 76 || (b[at+3] >> 6) != 2 || (b[at+6] & 3)) return false;
        const auto size = (be(b,at+3,3) >> 5) & 8191;
        if (size <= ((b[at+1]&1) ? 7u : 9u) || size > b.size()-at) return false;
        at += size;
    }
    c.id = SND_AUDIOCODEC_AAC;
    c.profile = SND_AUDIOPROFILE_AAC;
    c.ch_mode = SND_AUDIOMODE_AAC_LC;
    c.format = SND_AUDIOSTREAMFORMAT_MP4ADTS;
    return true;
}
static bool control(int fd, const char *name, long expected, bool pair=false) {
    snd_ctl_elem_value val{};
    val.id.iface = SNDRV_CTL_ELEM_IFACE_MIXER;
    if (strlen(name) >= sizeof(val.id.name)) return false;
    memcpy(val.id.name, name, strlen(name)+1);
    return ioctl(fd,SNDRV_CTL_IOCTL_ELEM_READ,&val) == 0 &&
           val.value.integer.value[0] == expected && (!pair || val.value.integer.value[1] == 0);
}
static bool route(int fd, bool active=false) {
    return control(fd,"SECONDARY_TDM_RX_0 Audio Mixer MultiMedia2",0,true) &&
           control(fd,"SECONDARY_TDM_RX_0 Audio Mixer MultiMedia4",1,true) &&
           control(fd,"TopLeft Digital Volume",223) && control(fd,"TopRight Digital Volume",223) &&
           control(fd,"BottomLeft Digital Volume",223) && control(fd,"BottomRight Digital Volume",223) &&
           (control(fd,"FS19xx Protection State",2) ||
            (active && (control(fd,"FS19xx Protection State",3) || control(fd,"FS19xx Protection State",4))));
}
static bool line(const char *path, const char *value) {
    std::ifstream in(path); std::string s;
    while (std::getline(in,s)) if (s==value) return true;
    return false;
}
static int fail(const char *where) { perror(where); return 1; }
int main(int argc, char **argv) {
    if (argc != 3 || (strcmp(argv[1],"--validate") && strcmp(argv[1],"--play"))) {
        std::fputs("Usage: adsp-stream --validate|--play FILE (Uke MM4, 48 kHz stereo ADTS LC or FLAC)\n",stderr);
        return 64;
    }
    const int input = open(argv[2], O_RDONLY|O_NOFOLLOW|O_NONBLOCK|O_CLOEXEC);
    struct stat st{};
    if (input < 0 || fstat(input,&st) || !S_ISREG(st.st_mode) || st.st_size <= 0 ||
        st.st_size > 64*1024*1024) return 66;
    Bytes b(static_cast<size_t>(st.st_size));
    for (size_t done=0; done < b.size();) {
        const auto n = read(input,b.data()+done,b.size()-done);
        if (n <= 0) return 66;
        done += n;
    }
    close(input);
    snd_compr_params p{};
    if (!format(b,p.codec)) return 65;
    std::printf("codec=%s rate=48000 channels=2 bytes=%zu\n",
        p.codec.id == SND_AUDIOCODEC_AAC ? "aac" : "flac", b.size());
    if (!strcmp(argv[1],"--validate")) return 0;
    if (!geteuid() || !line("/proc/asound/card0/id","POCOPadX1") ||
        !line("/proc/asound/card0/compr3/info","id: (MultiMedia4 Compressed Playback)")) return 77;
    const int ctl = open("/dev/snd/controlC0",O_RDONLY|O_CLOEXEC);
    if (ctl < 0 || !route(ctl)) return 77;
    const int fd = open("/dev/snd/comprC0D3",O_WRONLY|O_CLOEXEC|O_NONBLOCK);
    if (fd<0) return fail("open");
    snd_compr_caps caps{};
    if (ioctl(fd,SNDRV_COMPRESS_GET_CAPS,&caps)) return fail("caps");
    bool found = false;
    if (caps.num_codecs > sizeof(caps.codecs)/sizeof(caps.codecs[0])) return 65;
    for (unsigned i=0; i<caps.num_codecs; ++i) found |= caps.codecs[i] == p.codec.id;
    if (!found || caps.min_fragment_size>8192 || caps.max_fragment_size<8192 ||
        caps.min_fragments>4 || caps.max_fragments<4 || !route(ctl,true)) return 77;
    p.buffer.fragment_size = 8192;
    p.buffer.fragments = 4;
    if (ioctl(fd,SNDRV_COMPRESS_SET_PARAMS,&p)) return fail("set-params");
    size_t done = 0;
    bool started=false;
    while (done < b.size()) {
        if (!route(ctl,true)) return 77;
        auto n=write(fd,b.data()+done,std::min(size_t(32768),b.size()-done));
        if (n<0 && errno!=EAGAIN && errno!=EINTR) return fail("write");
        if (n>0) done+=n;
        if (!started && done && (done>=8192 || done==b.size())) {
            if (ioctl(fd,SNDRV_COMPRESS_START)) return fail("start");
            started=true;
        }
        if (n<=0) {
            pollfd poller{fd,POLLOUT,0};
            if (poll(&poller,1,3000)!=1 || !(poller.revents&POLLOUT)) return 75;
        }
    }
    std::printf("submitted=%zu\n",done);
    if (fcntl(fd,F_SETFL,0)<0 || ioctl(fd,SNDRV_COMPRESS_DRAIN)) return fail("drain");
    if (close(fd)) return fail("close");
    close(ctl);
    std::puts("drained");
    return 0;
}
