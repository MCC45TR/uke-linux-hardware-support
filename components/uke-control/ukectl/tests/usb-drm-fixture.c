// SPDX-License-Identifier: MIT
// Libdrm fixture used only with a temporary directory of regular test files.
#include <assert.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <unistd.h>
#include <xf86drm.h>
#include <xf86drmMode.h>
#include <systemd/sd-bus-vtable.h>

_Static_assert(sizeof(sd_bus_vtable) == 56, "sd-bus table size");
_Static_assert(offsetof(sd_bus_vtable, x.method.handler) == 32, "sd-bus handler offset");
_Static_assert(sizeof(drmModeModeInfo) == 68, "libdrm mode size");

static uint32_t connector_ids[] = {11, 12, 13, 14};
static uint32_t property_ids[] = {1, 2};
static uint64_t property_values[] = {10, 28};
static drmModeModeInfo modes[] = {
    {.clock = 287999, .hdisplay = 2560, .vdisplay = 1440, .htotal = 2720, .vtotal = 1490,
     .type = DRM_MODE_TYPE_PREFERRED},
    {.clock = 288000, .hdisplay = 2560, .vdisplay = 1440},
    {.clock = 270000, .hdisplay = 2560, .vdisplay = 1440, .flags = DRM_MODE_FLAG_INTERLACE},
};

drmVersionPtr drmGetVersion(int fd) {
    static drmVersion msm = {.name_len = 3, .name = "msm"};
    static drmVersion display = {.name_len = 7, .name = "msm-kms"};
    static drmVersion foreign = {.name_len = 10, .name = "virtio_gpu"};
    char marker = '\0';
    if (pread(fd, &marker, 1, 0) != 1) return NULL;
    return marker == 'M' ? &msm : marker == 'K' ? &display : &foreign;
}

void drmFreeVersion(drmVersionPtr version) { assert(version != NULL); }

static int is_msm_kms_device(int fd) {
    drmVersionPtr version = drmGetVersion(fd);
    return version && (strcmp(version->name, "msm") == 0 || strcmp(version->name, "msm-kms") == 0);
}

drmModeResPtr drmModeGetResources(int fd) {
    static drmModeRes resources = {.count_connectors = 4, .connectors = connector_ids};
    assert(is_msm_kms_device(fd));
    return &resources;
}

void drmModeFreeResources(drmModeResPtr resources) { assert(resources != NULL); }

drmModeConnectorPtr drmModeGetConnectorCurrent(int fd, uint32_t id) {
    static drmModeConnector dsi = {
        .connector_id = 11, .connector_type = DRM_MODE_CONNECTOR_DSI, .encoder_id = 21,
        .connection = DRM_MODE_CONNECTED, .count_modes = 1, .modes = modes,
    };
    static drmModeConnector dp = {
        .connector_id = 12, .connector_type = DRM_MODE_CONNECTOR_DisplayPort, .encoder_id = 22,
        .connection = DRM_MODE_CONNECTED, .count_props = 2, .props = property_ids,
        .prop_values = property_values, .count_modes = 3, .modes = modes,
    };
    static drmModeConnector hdmi = {.connector_id = 13, .connector_type = DRM_MODE_CONNECTOR_HDMIA};
    static drmModeConnector malformed = {
        .connector_id = 14, .connector_type = DRM_MODE_CONNECTOR_DisplayPort, .count_modes = 513,
    };
    assert(is_msm_kms_device(fd));
    switch (id) {
    case 11: return &dsi;
    case 12: return &dp;
    case 13: return &hdmi;
    case 14: return &malformed;
    default: assert(0); return NULL;
    }
}

drmModeConnectorPtr drmModeGetConnector(int fd, uint32_t id) {
    (void)fd;
    (void)id;
    assert(0 && "USB observation must use cached connectors");
    return NULL;
}

void drmModeFreeConnector(drmModeConnectorPtr connector) { assert(connector != NULL); }

drmModePropertyPtr drmModeGetProperty(int fd, uint32_t id) {
    static drmModePropertyRes bpc = {.name = "max bpc"};
    static drmModePropertyRes edid = {.name = "EDID"};
    assert(is_msm_kms_device(fd) && (id == 1 || id == 2));
    return id == 1 ? &bpc : &edid;
}

void drmModeFreeProperty(drmModePropertyPtr property) { assert(property != NULL); }

drmModeEncoderPtr drmModeGetEncoder(int fd, uint32_t id) {
    static drmModeEncoder encoder = {.crtc_id = 31};
    assert(is_msm_kms_device(fd) && (id == 21 || id == 22));
    return &encoder;
}

void drmModeFreeEncoder(drmModeEncoderPtr encoder) { assert(encoder != NULL); }

drmModeCrtcPtr drmModeGetCrtc(int fd, uint32_t id) {
    static drmModeCrtc crtc = {.crtc_id = 31, .mode_valid = 1, .x = 17, .y = 19};
    assert(is_msm_kms_device(fd) && id == 31);
    crtc.mode = modes[0];
    return &crtc;
}

void drmModeFreeCrtc(drmModeCrtcPtr crtc) { assert(crtc != NULL); }
