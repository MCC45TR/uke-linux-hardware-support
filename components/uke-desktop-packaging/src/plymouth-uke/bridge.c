// SPDX-License-Identifier: GPL-2.0-or-later
// Keep the public callback table, libdrm records and Cairo/Plymouth objects
// on the C side. Rust never mirrors the versioned Plymouth plugin interface.
#define _GNU_SOURCE
#include <ply-boot-splash-plugin.h>
#include <ply-label.h>
#include <ply-image.h>
#include <xf86drmMode.h>
#include <xf86drm.h>
#include <locale.h>
#include <stdio.h>
#include <math.h>
#include <stdlib.h>
#include <fcntl.h>
#include <string.h>
#include <libintl.h>
#include "touch-input.h"
typedef ply_boot_splash_plugin_t Plugin;
typedef ply_pixel_display_t Display;
typedef ply_event_loop_t Loop;
typedef struct {int w,h,mmw,mmh; bool internal;} Output;
typedef struct {int x,y,w,h;} Rect;
typedef struct {Rect box;ply_label_t *label;bool accent;} Key;
typedef struct {Rect logo,fedora,bar;int font,label_y;} Layout;
typedef struct {int offset,length;uint32_t color;float opacity;bool dots,contrast,prompt;} Frame;
typedef struct {
    Display *display;
    ply_image_t *logo,*fedora;
    ply_label_t *label;
    Layout layout;
    Frame frame;
    char *text;
    Key keys[56];
    int nkeys,width,height;
} View;
typedef struct {ply_image_t *logo,*fedora;} Art;
extern void uke_tap(Plugin *,int);
extern void uke_lost(Plugin *,int);
static void tap_ready(void *p,int fd){uke_tap(p,fd);}
static void tap_lost(void *p,int fd){uke_lost(p,fd);}
ply_fd_watch_t *uke_watch(Loop *loop,int fd,Plugin *p){
    return ply_event_loop_watch_fd(loop,fd,PLY_EVENT_LOOP_FD_STATUS_HAS_DATA,tap_ready,tap_lost,p);
}
bool uke_pad_ready(View *v){
    ply_renderer_t *r=ply_pixel_display_get_renderer(v->display);
    if(!r||!v->label)return false;
    ply_pixel_buffer_t *b=ply_renderer_get_buffer_for_head(r,ply_pixel_display_get_renderer_head(v->display));
    return b&&ply_pixel_buffer_get_device_rotation(b)==PLY_PIXEL_BUFFER_ROTATE_UPRIGHT;
}
void uke_pad_clear(View *v){
    while(v->nkeys){
        ply_label_t *label=v->keys[--v->nkeys].label;
        ply_label_hide(label);
        ply_label_free(label);
    }
    free(v->text);v->text=NULL;
}
bool uke_pad_key(View *v,Rect box,const char *text,bool accent){
    if(v->nkeys>=56)return false;
    ply_label_t *label=ply_label_new();
    if(!label)return false;
    char font[48];snprintf(font,sizeof font,"Sans %dpx",box.h/3);
    ply_label_set_font(label,font);
    ply_label_set_width(label,box.w);
    ply_label_set_alignment(label,PLY_LABEL_ALIGN_CENTER);
    ply_label_set_text(label,text);
    ply_label_set_color(label,1.f,1.f,1.f,1.f);
    int height=ply_label_get_height(label);
    if(!ply_label_show(label,v->display,box.x,box.y+(box.h-height)/2)){
        ply_label_free(label);
        return false;
    }
    v->keys[v->nkeys++]=(Key){box,label,accent};
    return true;
}

static ply_image_t *load(const char *dir,const char *name) {
    char *path=NULL;
    if (asprintf(&path,"%s/%s",dir,name)<0) return NULL;
    ply_image_t *im=ply_image_new(path);
    free(path);
    if (im && !ply_image_load(im)) {ply_image_free(im);return NULL;}
    return im;
}
// Plymouth can keep the initramfs locale after switching to the real root.
// Scope the system message locale to gettext, leaving the daemon unchanged.
locale_t uke_open_locale(const char *name) {
    return newlocale(LC_MESSAGES_MASK, name, (locale_t)0);
}
void uke_close_locale(locale_t locale) {
    if (locale) freelocale(locale);
}
const char *uke_translate(locale_t locale, const char *key) {
    locale_t previous = locale ? uselocale(locale) : (locale_t)0;
    const char *text = dgettext("uke-plymouth", key);
    if (previous) uselocale(previous);
    return text;
}
Art *uke_art(ply_key_file_t *key,int brand,double *aspect) {
    bindtextdomain("uke-plymouth","/usr/share/locale");
    bind_textdomain_codeset("uke-plymouth","UTF-8");
    char *configured=key?ply_key_file_get_value(key,"uke-physical","ImageDir"):NULL;
    const char *dir=configured?configured:"/usr/share/plymouth/themes/senemos-uke";
    Art *a=calloc(1,sizeof *a);
    if (a) {
        a->fedora=load(dir,"fedora-logo.png");
        if (!a->fedora) {free(a);a=NULL;}
        else if (brand) {
            a->logo=load(dir,brand==1?"poco-logo.png":"xiaomi-logo.png");
            if (a->logo && ply_image_get_width(a->logo))
                *aspect=(double)ply_image_get_height(a->logo)/ply_image_get_width(a->logo);
        }
    }
    free(configured);
    return a;
}
void uke_free_art(Art *a) {
    if(a->logo) ply_image_free(a->logo);
    ply_image_free(a->fedora);free(a);
}
// Only read cached modes. Never probe a connector or take DRM master.
int uke_outputs(Display *d,int *w,int *h,int *scale,bool *rot,Output *out,int cap) {
    *w=ply_pixel_display_get_width(d);*h=ply_pixel_display_get_height(d);
    *scale=ply_pixel_display_get_device_scale(d);
    ply_renderer_t *r=ply_pixel_display_get_renderer(d);
    if (!r) return 0;
    ply_pixel_buffer_t *buf=ply_renderer_get_buffer_for_head(r,ply_pixel_display_get_renderer_head(d));
    if (!buf) return 0;
    ply_pixel_buffer_rotation_t angle=ply_pixel_buffer_get_device_rotation(buf);
    *rot=angle==PLY_PIXEL_BUFFER_ROTATE_CLOCKWISE||angle==PLY_PIXEL_BUFFER_ROTATE_COUNTER_CLOCKWISE;
    const char *name=ply_renderer_get_device_name(r);
    if (!name||ply_renderer_get_type(r)!=PLY_RENDERER_TYPE_DRM) return 0;
    int fd=open(name,O_RDONLY|O_CLOEXEC|O_NONBLOCK|O_NOFOLLOW);
    if(fd<0) return 0;
    drmModeRes *res=drmModeGetResources(fd);
    int n=0;
    if(res && res->count_connectors<=128) for(int i=0;i<res->count_connectors;i++) {
        drmModeConnector *c=drmModeGetConnectorCurrent(fd,res->connectors[i]);
        if(!c) continue;
        // simpledrm can manufacture millimetres at 96 DPI. It does not
        // identify a physical panel and cannot authorize a private prompt.
        if(c->connector_type==DRM_MODE_CONNECTOR_Unknown){
            drmVersionPtr version=drmGetVersion(fd);
            bool simple=version && version->name && !strcmp(version->name,"simpledrm");
            if(version)drmFreeVersion(version);
            if(simple){drmModeFreeConnector(c);continue;}
        }
        if(c->connection==DRM_MODE_CONNECTED){
            drmModeEncoder *enc=c->encoder_id?drmModeGetEncoder(fd,c->encoder_id):NULL;
            drmModeCrtc *crtc=enc&&enc->crtc_id?drmModeGetCrtc(fd,enc->crtc_id):NULL;
            bool active=crtc&&crtc->mode_valid;
            int count=active?1:c->count_modes;
            bool panel=c->connector_type==DRM_MODE_CONNECTOR_DSI || c->connector_type==DRM_MODE_CONNECTOR_eDP || c->connector_type==DRM_MODE_CONNECTOR_LVDS;
            for(int j=0;j<count && j<256;j++){
                drmModeModeInfo m=active?crtc->mode:c->modes[j];
                if(*scale<=0 || (*rot?m.vdisplay:m.hdisplay)/ *scale!=*w || (*rot?m.hdisplay:m.vdisplay)/ *scale!=*h)continue;
                if(n<cap)out[n]=(Output){m.hdisplay,m.vdisplay,c->mmWidth,c->mmHeight,panel};
                n++;
            }
            if(crtc)drmModeFreeCrtc(crtc);
            if(enc)drmModeFreeEncoder(enc);
        }
        drmModeFreeConnector(c);
    }
    if(res)drmModeFreeResources(res);
    close(fd);
    return n<=cap?n:0;
}
static void image(ply_pixel_buffer_t *buf,ply_image_t *img,Rect r,float alpha){
    // The canvas clip is already pushed in logical units. The optional image
    // clip is in source pixels, so passing that same rectangle clips HiDPI art.
    if(img)ply_pixel_buffer_fill_with_buffer_at_opacity(buf,ply_image_get_buffer(img),r.x,r.y,alpha);
}
// Scan only the small meter. Blend fractional end pixels, using Plymouth's
// own clipping and rotation even for a fill narrower than the track height.
static void capsule(ply_pixel_buffer_t *buf, Rect b, uint32_t color, float alpha) {
    if (b.w <= 0 || b.h <= 0) return;
    double radius = (b.w < b.h ? b.w : b.h) * 0.5;
    for (int y = 0; y < b.h; ++y) {
        double dy = radius - (y < b.h / 2 ? y : b.h - 1 - y) - 0.5;
        double inset = dy > 0 ? radius - sqrt(radius * radius - dy * dy) : 0;
        int pad = (int)inset;
        ply_rectangle_t row = {b.x + pad, b.y + y, b.w - 2 * pad, 1};
        if (inset > pad && row.width >= 2) {
            ply_rectangle_t edge = {row.x, row.y, 1, 1};
            float coverage = alpha * (1.0 - (inset - pad));
            ply_pixel_buffer_fill_with_hex_color_at_opacity(buf, &edge, color, coverage);
            edge.x += row.width - 1;
            ply_pixel_buffer_fill_with_hex_color_at_opacity(buf, &edge, color, coverage);
            ++row.x;
            row.width -= 2;
        }
        if (row.width)
            ply_pixel_buffer_fill_with_hex_color_at_opacity(buf, &row, color, alpha);
    }
}

static void meter(ply_pixel_buffer_t *buf, Rect b, const Frame *f) {
    uint32_t track = f->contrast ? 0x606060 : 0x323945;
    if (f->dots && b.w >= 48) {
        int size = b.h < b.w / 24 ? b.h : b.w / 24;
        for (int i = 0; i < 16; ++i) {
            int center = (2 * i + 1) * b.w / 32;
            bool active = center >= f->offset && center < f->offset + f->length;
            Rect dot = {b.x + i * (b.w - size) / 15, b.y + (b.h - size) / 2, size, size};
            capsule(buf, dot, active ? f->color : track, f->opacity);
        }
    } else {
        capsule(buf, b, track, f->opacity);
        b.x += f->offset;
        b.w = f->length;
        capsule(buf, b, f->color, f->opacity);
    }
}
static void draw(void *data,ply_pixel_buffer_t *buf,int x,int y,int w,int h,Display *d){
    View *v=data;
    if(w<=0||h<=0||v->display!=d)return;
    const Layout *p=&v->layout;
    const Frame *f=&v->frame;
    ply_rectangle_t clip={x,y,w,h};
    ply_pixel_buffer_push_clip_area(buf,&clip);
    ply_pixel_buffer_fill_with_hex_color(buf,&clip,0);
    if(v->nkeys){
        for(int i=0;i<v->nkeys;i++){
            Key *k=&v->keys[i];
            ply_rectangle_t r={k->box.x,k->box.y,k->box.w,k->box.h};
            ply_pixel_buffer_fill_with_hex_color(buf,&r,k->accent?0x1756ad:0x263445);
            ply_label_draw_area(k->label,buf,x,y,w,h);
        }
    }else{
    image(buf,v->logo,p->logo,f->opacity);
    image(buf,v->fedora,p->fedora,f->opacity);
    }
    Rect b=p->bar;
    if (!f->prompt && y < b.y + b.h && y + h > b.y)
        meter(buf, b, f);
    if(v->label)ply_label_draw_area(v->label,buf,x,y,w,h);
    ply_pixel_buffer_pop_clip_area(buf);
}
View *uke_view(Display *d){
    View *v=calloc(1,sizeof *v);
    if(v){v->display=d;v->label=ply_label_new();}
    return v;
}
void uke_hide(View *v){
    ply_pixel_display_set_draw_handler(v->display,NULL,NULL);
    if(v->label)ply_label_hide(v->label);
    free(v->text);v->text=NULL;
}
void uke_free_view(View *v){
    uke_hide(v);
    if(v->label)ply_label_free(v->label);
    if(v->logo)ply_image_free(v->logo);
    if(v->fedora)ply_image_free(v->fedora);
    free(v);
}
// Resize once per display at device resolution. A logical-size bitmap
// would be enlarged by the renderer, losing most of the edge coverage.
static ply_image_t *display_image(ply_image_t *src, Rect box, int scale) {
    if (!src) return NULL;
    if (scale < 1 || scale > 4 || box.w > 4096/scale || box.h > 4096/scale)
        scale = 1;
    ply_image_t *image = ply_image_resize(src, box.w * scale, box.h * scale);
    if (image && scale > 1)
        ply_pixel_buffer_set_device_scale(ply_image_get_buffer(image), scale);
    return image;
}
void uke_configure(View *v,Art *a,const Layout *p,int w,int h,bool logo){
    uke_hide(v);
    if(v->logo)ply_image_free(v->logo);
    if(v->fedora)ply_image_free(v->fedora);
    v->layout=*p;v->width=w;v->height=h;
    int scale = ply_pixel_display_get_device_scale(v->display);
    v->logo = logo ? display_image(a->logo, p->logo, scale) : NULL;
    v->fedora = display_image(a->fedora, p->fedora, scale);
    ply_pixel_display_set_draw_handler(v->display,draw,v);
}
void uke_frame(View *v,const Frame *f,const char *text,bool secret,bool full){
    Rect b=v->layout.bar;
    Frame old=v->frame;
    v->frame=*f;
    if(text&&v->label){
        char *decorated=NULL;
        if(secret&&!v->nkeys){
            ply_renderer_t *r=ply_pixel_display_get_renderer(v->display);
            const char *layout=r?ply_renderer_get_keymap(r):NULL;
            if(asprintf(&decorated,"%s\n%.48s%s",text,layout?layout:"",r&&ply_renderer_get_capslock_state(r)?"  ⇪":"")>=0)text=decorated;
        }
        if(!v->text||strcmp(v->text,text)){
            ply_label_hide(v->label);
            free(v->text);v->text=strdup(text);
            ply_label_set_text(v->label,text);
            ply_label_set_alignment(v->label,PLY_LABEL_ALIGN_CENTER);
            ply_label_set_width(v->label,v->width*4/5);
            int size=v->layout.font;
            int top=v->nkeys?v->height/11:v->layout.label_y;
            do{
                char font[48];snprintf(font,sizeof font,"Sans %dpx",size);
                ply_label_set_font(v->label,font);
                if(ply_label_get_height(v->label)<=(v->nkeys?v->height/5:v->layout.fedora.y-top))break;
                size=size*9/10;
            }while(size>8);
            ply_label_set_color(v->label,1.f,1.f,1.f,1.f);
            if(*text)ply_label_show(v->label,v->display,v->width/10,top);
            full=true;
        }
        free(decorated);
    }
    if (full || old.prompt != f->prompt) {
        ply_pixel_display_draw_area(v->display, 0, 0, v->width, v->height);
    } else {
        if (old.opacity != f->opacity) {
            Rect a = v->layout.logo, d = v->layout.fedora;
            if (v->logo) ply_pixel_display_draw_area(v->display, a.x, a.y, a.w, a.h);
            if (v->fedora) ply_pixel_display_draw_area(v->display, d.x, d.y, d.w, d.h);
        }
        if (old.opacity != f->opacity || old.offset != f->offset ||
            old.length != f->length || old.color != f->color)
            ply_pixel_display_draw_area(v->display, b.x, b.y, b.w, b.h);
    }
}
extern Plugin *uke_create(ply_key_file_t *);
extern void uke_destroy(Plugin *);
extern void uke_add(Plugin *,Display *);
extern void uke_remove(Plugin *,Display *);
extern bool uke_show(Plugin *,Loop *,ply_buffer_t *,int);
static bool show(Plugin *p,Loop *l,ply_buffer_t *b,ply_boot_splash_mode_t mode){
    switch(mode){
#define MODE(m,id) case PLY_BOOT_SPLASH_MODE_##m: return uke_show(p,l,b,id)
        MODE(BOOT_UP,0);MODE(SHUTDOWN,1);MODE(REBOOT,2);MODE(UPDATES,3);MODE(SYSTEM_UPGRADE,4);MODE(FIRMWARE_UPGRADE,5);MODE(SYSTEM_RESET,6);
#undef MODE
        default:return false;
    }
}
extern void uke_update(Plugin *,int);
extern void uke_progress(Plugin *,double,double);
extern void uke_status(Plugin *,const char *);
extern void uke_message(Plugin *,const char *);
extern void uke_dismiss(Plugin *,const char *);
extern void uke_normal(Plugin *);
extern void uke_password(Plugin *,const char *,int);
extern void uke_question(Plugin *,const char *,const char *);
extern void uke_root(Plugin *);
extern void uke_stop(Plugin *,Loop *);
extern void uke_idle(Plugin *,ply_trigger_t *);
static void ignore(Plugin *p,const char *s,size_t n){(void)p;(void)s;(void)n;}
ply_boot_splash_plugin_interface_t *uke_api(void){
    // Do not register display_prompt or validate_input. Plymouth calls
    // display_password with a bullet count before offering the raw secret.
    static ply_boot_splash_plugin_interface_t callbacks={
        .create_plugin=uke_create,.destroy_plugin=uke_destroy,.add_pixel_display=uke_add,.remove_pixel_display=uke_remove,
        .show_splash_screen=show,.hide_splash_screen=uke_stop,.on_boot_progress=uke_progress,.system_update=uke_update,
        .on_root_mounted=uke_root,.update_status=uke_status,.on_boot_output=ignore,.display_message=uke_message,
        .hide_message=uke_dismiss,.display_normal=uke_normal,.display_password=uke_password,
        .display_question=uke_question,.become_idle=uke_idle};
    return &callbacks;
}

#include <sys/mman.h>
#include <time.h>
uint64_t uke_monotonic_usec(void) {
    struct timespec ts;
    if(clock_gettime(CLOCK_MONOTONIC,&ts))return 0;
    return (uint64_t)ts.tv_sec*1000000+ts.tv_nsec/1000;
}
void *uke_locked(size_t len){
    void *m=mmap(NULL,len,PROT_READ|PROT_WRITE,MAP_PRIVATE|MAP_ANONYMOUS,-1,0);
    if(m==MAP_FAILED)return NULL;
    if(madvise(m,len,MADV_DONTDUMP)||madvise(m,len,MADV_DONTFORK)||mlock(m,len)){
        munmap(m,len);return NULL;
    }
    return m;
}
void uke_erase(void *mem,size_t len){
    explicit_bzero(mem,len);
    munmap(mem,len);
}
