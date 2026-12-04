// SPDX-License-Identifier: GPL-2.0-or-later
// A theme plugin for the unmodified Fedora Plymouth engine. No private ABI or modesetting.
#include "physical-layout.hpp"
#include <algorithm>
#include <array>
#include <cstdio>
#include <cstdlib>
#include <libintl.h>
#include <map>
#include <memory>
#include <new>
#include <string>
#include <string_view>
#include <vector>
#include <fcntl.h>
#include <unistd.h>
#include <xf86drm.h>
#include <xf86drmMode.h>
extern "C" {
#include <ply-boot-splash-plugin.h>
#include <ply-image.h>
#include "label-bridge.h"
#include <ply-renderer.h>
}

namespace uke_splash {
struct ImageDeleter { void operator()(ply_image_t* image) const { if (image) ply_image_free(image); } };
using Image = std::unique_ptr<ply_image_t, ImageDeleter>;
Image load(const std::string& directory, const char* name) {
    Image image(ply_image_new((directory + "/" + name).c_str()));
    if (!image || !ply_image_load(image.get())) return {};
    return image;
}
enum class Brand { Fedora, Poco, Xiaomi };

Brand brand(std::string_view model, std::string_view compatible) {
    if (compatible != "xiaomi,uke") return Brand::Fedora;
    if (model == "POCO Pad X1") return Brand::Poco;
    if (model == "Xiaomi Pad 7") return Brand::Xiaomi;
    return Brand::Fedora;
}

std::string device_tree_string(const char* path) {
    const int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return {};
    char value[256];
    const auto count = read(fd, value, sizeof value);
    close(fd);
    if (count <= 0 || count == static_cast<ssize_t>(sizeof value)) return {};
    const std::string_view bytes(value, static_cast<std::size_t>(count));
    return std::string(bytes.substr(0, bytes.find('\0')));
}

const char* translate(const char* text) { return dgettext("uke-plymouth", text); }

struct Artwork {
    Image logo, fedora;
};
struct View {
    ply_pixel_display_t* display{};
    uke_label_t* label{uke_label_new()};
    uke::splash::Layout position{};
    std::shared_ptr<Artwork> artwork;
    std::string text;
    bool label_positioned{};
    int bar_offset{-1};
    unsigned bar_width{};
    ~View() {
        ply_pixel_display_set_draw_handler(display, nullptr, nullptr);
        if (label) { uke_label_hide(label); uke_label_free(label); }
    }
};
std::vector<uke::splash::Output> outputs(ply_renderer_t* renderer) {
    std::vector<uke::splash::Output> result;
    const char* name = ply_renderer_get_device_name(renderer);
    if (!name || ply_renderer_get_type(renderer) != PLY_RENDERER_TYPE_DRM) return result;
    const int fd = open(name, O_RDONLY | O_NONBLOCK | O_CLOEXEC | O_NOFOLLOW);
    if (fd < 0) return result;
    drmModeRes* resources = drmModeGetResources(fd);
    if (resources && resources->count_connectors <= 128) {
        for (int i = 0; i < resources->count_connectors; ++i) {
            // Cached DRM metadata only: never force EDID detection or acquire DRM master.
            drmModeConnector* connector = drmModeGetConnectorCurrent(fd, resources->connectors[i]);
            if (!connector) continue;
            if (connector->connection == DRM_MODE_CONNECTED) {
                drmModeEncoder* encoder = connector->encoder_id ? drmModeGetEncoder(fd, connector->encoder_id) : nullptr;
                drmModeCrtc* crtc = encoder && encoder->crtc_id ? drmModeGetCrtc(fd, encoder->crtc_id) : nullptr;
                if (crtc && crtc->mode_valid) {
                    result.push_back({crtc->mode.hdisplay, crtc->mode.vdisplay, connector->mmWidth, connector->mmHeight});
                } else if (connector->count_modes <= 256) {
                    // Plymouth can publish its display before applying the selected mode.
                    // The exact display size selects an advertised mode, with ambiguity refused below.
                    for (int j = 0; j < connector->count_modes; ++j)
                        result.push_back({connector->modes[j].hdisplay, connector->modes[j].vdisplay,
                                          connector->mmWidth, connector->mmHeight});
                }
                if (crtc) drmModeFreeCrtc(crtc);
                if (encoder) drmModeFreeEncoder(encoder);
            }
            drmModeFreeConnector(connector);
        }
    }
    if (resources) drmModeFreeResources(resources);
    close(fd);
    return result;
}
}

struct _ply_boot_splash_plugin {
    std::vector<std::unique_ptr<uke_splash::View>> views;
    uke_splash::Image logo, fedora;
    std::map<std::array<unsigned, 4>, std::weak_ptr<uke_splash::Artwork>> artwork;
    double logo_aspect{1.0};
    ply_event_loop_t* loop{};
    ply_boot_splash_mode_t mode{PLY_BOOT_SPLASH_MODE_BOOT_UP};
    std::string message, prompt, failed_service;
    double progress{};
    unsigned step{};
    bool visible{}, timer{}, idle{}, percent_known{}, secret_prompt{};
};

namespace uke_splash {
using Plugin = ply_boot_splash_plugin_t;
bool updating(const Plugin* plugin) {
    return plugin->mode == PLY_BOOT_SPLASH_MODE_UPDATES || plugin->mode == PLY_BOOT_SPLASH_MODE_SYSTEM_UPGRADE ||
           plugin->mode == PLY_BOOT_SPLASH_MODE_FIRMWARE_UPGRADE || plugin->mode == PLY_BOOT_SPLASH_MODE_SYSTEM_RESET;
}
bool stopping(const Plugin* plugin) {
    return plugin->mode == PLY_BOOT_SPLASH_MODE_SHUTDOWN || plugin->mode == PLY_BOOT_SPLASH_MODE_REBOOT;
}
bool rebooting(const Plugin* plugin) { return plugin->mode == PLY_BOOT_SPLASH_MODE_REBOOT; }

ply_rectangle_t progress_rect(const Plugin* plugin, const uke::splash::Layout& p) {
    unsigned width = static_cast<unsigned>(std::round(p.bar_w * plugin->progress));
    unsigned offset = 0;
    if (!plugin->failed_service.empty()) {
        width = p.bar_w;
    } else if (rebooting(plugin)) {
        width = std::max(1u, p.bar_w / 4);
        const auto position = plugin->step < 16 ? plugin->step : 32 - plugin->step;
        offset = (p.bar_w - width) * position / 16;
    } else if (stopping(plugin)) {
        width = std::max(1u, p.bar_w * (32 - std::min(plugin->step, 24u)) / 32);
        offset = (p.bar_w - width) / 2;
    }
    return {p.bar_x + static_cast<int>(offset), p.bar_y, width, p.bar_h};
}

void draw_bar(const Plugin* plugin, ply_pixel_buffer_t* buffer, const uke::splash::Layout& p,
              ply_rectangle_t& clip) {
    ply_rectangle_t track{p.bar_x, p.bar_y, p.bar_w, p.bar_h};
    ply_pixel_buffer_push_clip_area(buffer, &clip);
    ply_pixel_buffer_fill_with_hex_color(buffer, &track, 0x323945);
    auto bar = progress_rect(plugin, p);
    const auto color = !plugin->failed_service.empty() ? 0xff525f :
        plugin->mode == PLY_BOOT_SPLASH_MODE_SHUTDOWN ? 0xd3dae5 : 0x76bbff;
    if (bar.width) ply_pixel_buffer_fill_with_hex_color(buffer, &bar, color);
    ply_pixel_buffer_pop_clip_area(buffer);
}

void draw(void* data, ply_pixel_buffer_t* buffer, int x, int y, int width, int height,
          ply_pixel_display_t* display) {
    auto* plugin = static_cast<Plugin*>(data);
    const auto it = std::find_if(plugin->views.begin(), plugin->views.end(),
                                 [display](const auto& view) { return view->display == display; });
    if (it == plugin->views.end() || !plugin->visible) return;
    auto& view = **it;
    const auto& p = view.position;
    ply_rectangle_t clip{x, y, static_cast<unsigned long>(width), static_cast<unsigned long>(height)};
    ply_pixel_buffer_fill_with_hex_color(buffer, &clip, 0x000000);
    if (view.artwork && view.artwork->logo)
        ply_pixel_buffer_fill_with_buffer_with_clip(buffer, ply_image_get_buffer(view.artwork->logo.get()), p.logo_x, p.logo_y, &clip);
    if (view.artwork && view.artwork->fedora)
        ply_pixel_buffer_fill_with_buffer_with_clip(buffer, ply_image_get_buffer(view.artwork->fedora.get()), p.fedora_x, p.fedora_y, &clip);
    draw_bar(plugin, buffer, p, clip);
    if (view.label) uke_label_draw_area(view.label, buffer, x, y, width, height);
}
void redraw(Plugin* plugin, bool full) {
    if (!plugin->visible) return;
    for (auto& view : plugin->views) {
        const auto& p = view->position;
        const auto bar = progress_rect(plugin, p);
        if (full) {
            ply_pixel_display_draw_area(view->display, 0, 0,
                ply_pixel_display_get_width(view->display), ply_pixel_display_get_height(view->display));
        } else if (view->bar_offset != bar.x || view->bar_width != bar.width) {
            ply_pixel_display_draw_area(view->display, p.bar_x, p.bar_y, p.bar_w, p.bar_h);
        }
        view->bar_offset = bar.x;
        view->bar_width = bar.width;
    }
}
void label(Plugin* plugin) {
    std::string status = plugin->message;
    if (!plugin->failed_service.empty()) status = std::string(translate("Error")) + "\n" + plugin->failed_service;
    else if (stopping(plugin)) status = translate(rebooting(plugin) ? "Restart" : "Shut Down");
    else if (updating(plugin)) {
        if (status.empty()) status = translate("Updating");
        if (plugin->percent_known) status += " " + std::to_string(std::lround(plugin->progress * 100)) + "%";
    }
    for (auto& view : plugin->views) {
        if (!view->label) continue;
        std::string text = plugin->prompt.empty() ? status : plugin->prompt;
        if (plugin->secret_prompt) {
            auto* renderer = ply_pixel_display_get_renderer(view->display);
            const char* keymap = ply_renderer_get_keymap(renderer);
            if (keymap && *keymap) text += "\n" + std::string(keymap);
            if (ply_renderer_get_capslock_state(renderer)) text += "  ⇪";
        }
        if (view->label_positioned && text == view->text) continue;
        view->text = text;
        view->label_positioned = true;
        uke_label_hide(view->label);
        uke_label_set_text(view->label, text.c_str());
        uke_label_center(view->label);
        uke_label_set_width(view->label, ply_pixel_display_get_width(view->display) * 4 / 5);
        const auto font = "Sans " + std::to_string(view->position.font_px) + "px";
        uke_label_set_font(view->label, font.c_str());
        uke_label_set_color(view->label, 0.96f, 0.96f, 0.96f, 1.0f);
        if (!text.empty() && plugin->visible)
            uke_label_show(view->label, view->display, ply_pixel_display_get_width(view->display) / 10,
                           view->position.message_y);
    }
}
void configure(Plugin* plugin) {
    std::map<ply_renderer_t*, std::vector<uke::splash::Output>> metadata;
    for (auto& view : plugin->views) {
        auto* renderer = ply_pixel_display_get_renderer(view->display);
        auto* buffer = ply_renderer_get_buffer_for_head(renderer, ply_pixel_display_get_renderer_head(view->display));
        if (!buffer) continue;
        auto [entry, added] = metadata.try_emplace(renderer);
        if (added) entry->second = outputs(renderer);
        const auto rotation = ply_pixel_buffer_get_device_rotation(buffer);
        const bool rotated = rotation == PLY_PIXEL_BUFFER_ROTATE_CLOCKWISE || rotation == PLY_PIXEL_BUFFER_ROTATE_COUNTER_CLOCKWISE;
        const auto density = uke::splash::physical_density(ply_pixel_display_get_width(view->display),
            ply_pixel_display_get_height(view->display), ply_pixel_display_get_device_scale(view->display), rotated, entry->second);
        view->position = uke::splash::layout(ply_pixel_display_get_width(view->display),
                                             ply_pixel_display_get_height(view->display), density);
        auto& p = view->position;
        const auto logo_height = std::max(1u, static_cast<unsigned>(std::round(p.logo_h * plugin->logo_aspect)));
        p.logo_y += (p.logo_h - logo_height) / 2;
        const std::array<unsigned, 4> size{p.logo_w, logo_height, p.fedora_w, p.fedora_h};
        auto& cached = plugin->artwork[size];
        auto artwork = cached.lock();
        if (!artwork) {
            artwork = std::make_shared<Artwork>();
            if (plugin->logo) artwork->logo.reset(ply_image_resize(plugin->logo.get(), size[0], size[1]));
            if (plugin->fedora) artwork->fedora.reset(ply_image_resize(plugin->fedora.get(), size[2], size[3]));
            cached = artwork;
        }
        view->artwork = std::move(artwork);
        view->label_positioned = false;
    }
    for (auto it = plugin->artwork.begin(); it != plugin->artwork.end();)
        if (it->second.expired()) it = plugin->artwork.erase(it);
        else ++it;
    label(plugin);
    redraw(plugin, true);
}
void tick(void* data, ply_event_loop_t* loop) {
    auto* plugin = static_cast<Plugin*>(data);
    plugin->timer = false;
    if (!plugin->visible || plugin->idle || !stopping(plugin)) return;
    plugin->step = (plugin->step + 1) % 32;
    redraw(plugin, false);
    if (!rebooting(plugin) && plugin->step == 24) return;
    plugin->timer = true;
    ply_event_loop_watch_for_timeout(loop, 0.125, tick, plugin);
}
void cancel_timer(Plugin* plugin) {
    if (plugin->loop && plugin->timer) ply_event_loop_stop_watching_for_timeout(plugin->loop, tick, plugin);
    plugin->timer = false;
}
void loop_exit(void* data, int, ply_event_loop_t*) {
    auto* plugin = static_cast<Plugin*>(data);
    plugin->loop = nullptr; plugin->timer = false; plugin->visible = false;
}
Plugin* create(ply_key_file_t* key) {
    auto* plugin = new (std::nothrow) Plugin;
    if (!plugin) return nullptr;
    char* configured = key ? ply_key_file_get_value(key, "uke-physical", "ImageDir") : nullptr;
    const std::string directory = configured ? configured : "/usr/share/plymouth/themes/senemos-uke";
    free(configured);
    bindtextdomain("uke-plymouth", "/usr/share/locale");
    bind_textdomain_codeset("uke-plymouth", "UTF-8");
    const auto identity = brand(device_tree_string("/proc/device-tree/model"),
                                device_tree_string("/proc/device-tree/compatible"));
    plugin->fedora = load(directory, "fedora-logo.png");
    if (identity == Brand::Poco) plugin->logo = load(directory, "poco-logo.png");
    else if (identity == Brand::Xiaomi) plugin->logo = load(directory, "xiaomi-logo.png");
    if (!plugin->fedora) { delete plugin; return nullptr; }
    if (plugin->logo) {
        plugin->logo_aspect = std::min(1.0, double(ply_image_get_height(plugin->logo.get())) / ply_image_get_width(plugin->logo.get()));
    }
    return plugin;
}
void hide(Plugin* plugin, ply_event_loop_t*) {
    cancel_timer(plugin); plugin->visible = false;
    for (auto& view : plugin->views) {
        if (view->label) uke_label_hide(view->label);
        view->label_positioned = false;
    }
    if (plugin->loop) ply_event_loop_stop_watching_for_exit(plugin->loop, loop_exit, plugin);
    plugin->loop = nullptr;
}
void destroy(Plugin* plugin) { hide(plugin, plugin->loop); delete plugin; }
void add(Plugin* plugin, ply_pixel_display_t* display) {
    if (std::any_of(plugin->views.begin(), plugin->views.end(), [display](const auto& v) { return v->display == display; })) return;
    auto view = std::make_unique<View>(); view->display = display;
    plugin->views.push_back(std::move(view));
    ply_pixel_display_set_draw_handler(display, draw, plugin);
    configure(plugin); // Re-evaluate all heads on hotplug; no periodic connector polling.
}
void remove(Plugin* plugin, ply_pixel_display_t* display) {
    plugin->views.erase(std::remove_if(plugin->views.begin(), plugin->views.end(),
        [display](const auto& v) { return v->display == display; }), plugin->views.end());
    configure(plugin);
}
bool show(Plugin* plugin, ply_event_loop_t* loop, ply_buffer_t*, ply_boot_splash_mode_t mode) {
    if (plugin->visible) hide(plugin, plugin->loop);
    if (plugin->mode != mode) {
        plugin->failed_service.clear();
        plugin->percent_known = false;
        plugin->progress = 0;
    }
    plugin->mode = mode; plugin->loop = loop; plugin->visible = true; plugin->idle = false; plugin->step = 0;
    ply_event_loop_watch_for_exit(loop, loop_exit, plugin);
    configure(plugin);
    if (stopping(plugin)) tick(plugin, loop);
    return !plugin->views.empty();
}
void progress(Plugin* plugin, double, double fraction) {
    if (updating(plugin) || stopping(plugin)) return;
    plugin->progress = std::isfinite(fraction) ? std::clamp(fraction, 0.0, 1.0) : 0;
    if (plugin->secret_prompt) label(plugin);
    redraw(plugin, false);
}
void update(Plugin* plugin, int percent) {
    if (!updating(plugin)) return;
    plugin->percent_known = percent >= 0 && percent <= 100;
    plugin->progress = std::clamp(percent, 0, 100) / 100.0;
    label(plugin);
    redraw(plugin, false);
}
void message(Plugin* plugin, const char* text) {
    const std::string_view value = text ? text : "";
    constexpr std::string_view prefix = "uke-boot-failure:";
    if (value.substr(0, prefix.size()) == prefix) {
        const auto unit = value.substr(prefix.size());
        if (plugin->mode == PLY_BOOT_SPLASH_MODE_BOOT_UP && unit.size() > 8 && unit.size() <= 255 &&
            unit.substr(unit.size() - 8) == ".service" &&
            unit.find_first_not_of("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789:_.@\\-") == std::string_view::npos) {
            plugin->failed_service = unit;
            label(plugin);
            redraw(plugin, true);
        }
        return;
    }
    plugin->message = value.substr(0, 4096);
    label(plugin);
}
void hide_message(Plugin* plugin, const char* text) {
    if (!text || plugin->message == text) { plugin->message.clear(); label(plugin); }
}
void normal(Plugin* plugin) { plugin->prompt.clear(); plugin->secret_prompt = false; label(plugin); }
void password(Plugin* plugin, const char* text, int bullets) {
    plugin->secret_prompt = true;
    plugin->prompt = text ? text : ""; plugin->prompt += "  ";
    for (int i = 0; i < std::clamp(bullets, 0, 256); ++i) plugin->prompt += "•";
    label(plugin);
}
void question(Plugin* plugin, const char* text, const char* entry) {
    plugin->secret_prompt = false;
    plugin->prompt = std::string(text ? text : "") + "  " + (entry ? entry : ""); label(plugin);
}
void prompt(Plugin* plugin, const char* text, const char* entry, bool secret) {
    if (secret) {
        // Count UTF-8 codepoints, never display or retain the secret.
        int bullets = 0;
        if (entry) for (const unsigned char* p = reinterpret_cast<const unsigned char*>(entry); *p; ++p)
            if ((*p & 0xc0) != 0x80) ++bullets;
        password(plugin, text, bullets);
    } else question(plugin, text, entry);
}
void idle(Plugin* plugin, ply_trigger_t* trigger) {
    plugin->idle = true; cancel_timer(plugin); ply_trigger_pull(trigger, nullptr);
}
void status(Plugin* plugin, const char* text) {
    if (updating(plugin) || (text && std::string_view(text).find("uke-boot-failure:") == 0)) message(plugin, text);
}
void root_mounted(Plugin* plugin) { label(plugin); }
void boot_output(Plugin*, const char*, size_t) {} // The journal remains the diagnostic log.
}

extern "C" __attribute__((visibility("default")))
ply_boot_splash_plugin_interface_t* ply_boot_splash_plugin_get_interface() {
    using namespace uke_splash;
    static ply_boot_splash_plugin_interface_t interface{};
    interface.create_plugin = create; interface.destroy_plugin = destroy;
    interface.add_pixel_display = add; interface.remove_pixel_display = remove;
    interface.show_splash_screen = show; interface.hide_splash_screen = hide;
    interface.on_boot_progress = progress; interface.system_update = update;
    interface.on_root_mounted = root_mounted;
    interface.update_status = status; interface.on_boot_output = boot_output;
    interface.display_message = message; interface.hide_message = hide_message;
    interface.display_normal = normal; interface.display_password = password;
    interface.display_question = question; interface.display_prompt = prompt;
    interface.become_idle = idle;
    return &interface;
}
