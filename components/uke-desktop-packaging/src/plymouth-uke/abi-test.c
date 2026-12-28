// SPDX-License-Identifier: GPL-2.0-or-later
// Exercise the actual shared library against Fedora Plymouth, replacing only
// the renderer backend with memory-backed heads. No display or DRM access.
#include <ply-boot-splash-plugin.h>
#include <ply-label.h>
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
extern ply_boot_splash_plugin_interface_t *ply_boot_splash_plugin_get_interface(void);
static unsigned flushes;
ply_pixel_buffer_t *ply_renderer_get_buffer_for_head(ply_renderer_t *r,ply_renderer_head_t *head){
    (void)r;return (ply_pixel_buffer_t *)head;
}
void ply_renderer_flush_head(ply_renderer_t *r,ply_renderer_head_t *head){(void)r;(void)head;flushes++;}
const char *ply_renderer_get_device_name(ply_renderer_t *r){(void)r;return NULL;}
const char *ply_renderer_get_keymap(ply_renderer_t *r){(void)r;return "tr";}
bool ply_renderer_get_capslock_state(ply_renderer_t *r){(void)r;return true;}
static void finish(void *data,ply_event_loop_t *loop){(void)data;ply_event_loop_exit(loop,0);}
int main(int argc,char **argv){
    assert(argc==3);
    FILE *f=fopen(argv[2],"w");assert(f);
    fprintf(f,"[uke-physical]\nImageDir=%s\n",argv[1]);fclose(f);
    ply_key_file_t *key=ply_key_file_new(argv[2]);assert(ply_key_file_load(key));
    ply_boot_splash_plugin_interface_t *api=ply_boot_splash_plugin_get_interface();
    assert(api&&!api->display_prompt&&!api->validate_input);
    ply_boot_splash_plugin_t *p=api->create_plugin(key);assert(p);
    ply_pixel_buffer_t *pixels=ply_pixel_buffer_new(800,600);
    ply_pixel_display_t *d=ply_pixel_display_new((ply_renderer_t*)pixels,(ply_renderer_head_t*)pixels);
    ply_pixel_buffer_t *portrait=ply_pixel_buffer_new(480,640);
    ply_pixel_buffer_set_device_scale(portrait,2);
    ply_pixel_display_t *d2=ply_pixel_display_new((ply_renderer_t*)portrait,(ply_renderer_head_t*)portrait);
    ply_event_loop_t *l=ply_event_loop_new();
    for(int mode=0;mode<PLY_BOOT_SPLASH_MODE_COUNT;mode++){
        assert(!api->show_splash_screen(p,l,NULL,mode));
        api->hide_splash_screen(p,l);
        api->add_pixel_display(p,d);api->add_pixel_display(p,d);
        assert(api->show_splash_screen(p,l,NULL,mode));
        api->on_boot_progress(p,1.,0.5);api->system_update(p,73);
        if(mode==PLY_BOOT_SPLASH_MODE_UPDATES){
            uint32_t *argb=ply_pixel_buffer_get_argb32_data(pixels);
            assert(argb[354*800+319]==0xff76bbff);
            assert(argb[354*800+479]==0xff323945);
            assert(argb[353*800+317] != 0xff76bbff); // rounded corner
            assert(argb[355*800+437] == 0xff76bbff);
            assert(argb[355*800+438] == 0xff323945);
        }
        api->system_update(p,100);
        api->update_status(p,"uke-event:failure");
        api->update_status(p,"uke-boot-failure:bad.service");
        api->display_password(p,"Unlock",8);
        api->add_pixel_display(p,d2);
        // Check the lower logo on a scaled head, then repaint only that area.
        // A logical clip accidentally applied twice drops the whole image.
        ply_pixel_display_draw_area(d2,0,260,240,60);
        uint32_t *scaled=ply_pixel_buffer_get_argb32_data(portrait);
        unsigned visible=0;
        for(int k=540*480;k<640*480;k++) visible+=(scaled[k]&0xffffff)!=0;
        assert(visible>100);
        api->display_password(p,"Unlock",0);
        api->remove_pixel_display(p,d2);
        api->display_question(p,"Question","Answer");
        api->display_normal(p);api->on_root_mounted(p);
        api->display_message(p,"Offline update");api->hide_message(p,"Offline update");
        api->on_boot_output(p,"test",4);
        ply_trigger_t *t=ply_trigger_new(NULL);
        api->become_idle(p,t);ply_trigger_free(t);
        api->hide_splash_screen(p,l);api->remove_pixel_display(p,d);
    }
    api->add_pixel_display(p,d);
    assert(api->show_splash_screen(p,l,NULL,PLY_BOOT_SPLASH_MODE_REBOOT));
    unsigned before=flushes;
    ply_event_loop_watch_for_timeout(l,0.30,finish,NULL);
    assert(!ply_event_loop_run(l));assert(flushes>before);
    api->destroy_plugin(p);
    ply_event_loop_free(l);
    ply_pixel_display_free(d);ply_pixel_display_free(d2);
    ply_pixel_buffer_free(pixels);ply_pixel_buffer_free(portrait);
    ply_key_file_free(key);
    printf("PASS: 7 modes, two displays, real pixels, labels, prompts and teardown (%u flushes)\n",flushes);
    return 0;
}
