// SPDX-License-Identifier: GPL-3.0-or-later
#include "egl_nv12.hpp"

#include <gst/allocators/gstdmabuf.h>
#include <gst/base/gstbasetransform.h>
#include <gst/video/video-info-dma.h>
#include <gst/video/gstvideometa.h>

#include <poll.h>
#include <sys/stat.h>
#include <unistd.h>

#include <array>
#include <cstdint>
#include <limits>
#include <memory>
#include <new>
#include <optional>

namespace {

using uke::video::DmaBufPlane;
using uke::video::EglNv12Renderer;
using uke::video::VisibleRect;

constexpr guint outputWidth = 1920;
constexpr guint outputHeight = 1080;
constexpr std::uint32_t nv12 = GST_MAKE_FOURCC('N', 'V', '1', '2');
constexpr auto rgbCaps =
    "video/x-raw(memory:DMABuf), format=(string)DMA_DRM,"
    "drm-format=(string){XR24,AR24,XR24:0x0500000000000001,AR24:0x0500000000000001}";
constexpr auto nv12Caps =
    "video/x-raw, format=(string)NV12, width=(int)1920, height=(int)1080,"
    "pixel-aspect-ratio=(fraction)1/1, colorimetry=(string)bt709,"
    "interlace-mode=(string)progressive";

struct CurrentContext {
    EGLDisplay display;
    ~CurrentContext() { eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT); }
};

struct TextureSlot {
    dev_t device = 0;
    ino_t inode = 0;
    GLuint texture = 0;
    guint width = 0;
    guint height = 0;
};

struct Context {
    EGLDisplay display = EGL_NO_DISPLAY;
    EGLContext egl = EGL_NO_CONTEXT;
    std::unique_ptr<EglNv12Renderer> renderer;
    std::array<TextureSlot, 12> targets{};
    std::size_t nextTarget = 0;

    bool makeCurrent() const
    {
        return egl != EGL_NO_CONTEXT && eglBindAPI(EGL_OPENGL_ES_API) &&
               eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, egl);
    }

    bool create()
    {
        constexpr EGLint configAttributes[] = {
            EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT_KHR,
            EGL_NONE,
        };
        constexpr EGLint contextAttributes[] = {EGL_CONTEXT_CLIENT_VERSION, 3, EGL_NONE};
        display = eglGetPlatformDisplay(EGL_PLATFORM_SURFACELESS_MESA, EGL_DEFAULT_DISPLAY, nullptr);
        EGLConfig config = nullptr;
        EGLint count = 0;
        if (display == EGL_NO_DISPLAY || !eglInitialize(display, nullptr, nullptr))
            return false;
        if (!eglBindAPI(EGL_OPENGL_ES_API) ||
            !eglChooseConfig(display, configAttributes, &config, 1, &count) || count != 1)
            return false;
        egl = eglCreateContext(display, config, EGL_NO_CONTEXT, contextAttributes);
        if (!makeCurrent())
            return false;
        const CurrentContext current{display};
        renderer.reset(new (std::nothrow) EglNv12Renderer(display));
        return renderer && renderer->available();
    }

    ~Context()
    {
        if (makeCurrent()) {
            const CurrentContext current{display};
            for (auto& slot : targets) {
                if (slot.texture)
                    glDeleteTextures(1, &slot.texture);
            }
            renderer.reset();
        }
        if (egl != EGL_NO_CONTEXT) {
            // Without a current context, destruction of the context reclaims its GL objects.
            if (renderer)
                renderer->abandonContext();
            renderer.reset();
            eglDestroyContext(display, egl);
        }
        if (display != EGL_NO_DISPLAY)
            eglTerminate(display);
    }

    GLuint target(guint width, guint height, const std::array<DmaBufPlane, 2>& planes)
    {
        struct stat identity {};
        if (fstat(planes[0].fd, &identity) != 0)
            return 0;
        for (const auto& slot : targets) {
            if (slot.texture && slot.device == identity.st_dev && slot.inode == identity.st_ino &&
                slot.width == width && slot.height == height)
                return slot.texture;
        }
        const GLuint texture = renderer->importDestination({width, height, nv12, 0, planes});
        if (!texture)
            return 0;
        auto& slot = targets[nextTarget];
        if (slot.texture)
            glDeleteTextures(1, &slot.texture);
        slot = {identity.st_dev, identity.st_ino, texture, width, height};
        nextTarget = (nextTarget + 1) % targets.size();
        return texture;
    }
};

struct State {
    GstVideoInfoDmaDrm input{};
    std::unique_ptr<Context> context;
};

struct GstUkeEglNv12 {
    GstBaseTransform parent;
    State* state;
};
struct GstUkeEglNv12Class {
    GstBaseTransformClass parent;
};
G_DEFINE_TYPE(GstUkeEglNv12, gst_uke_egl_nv12, GST_TYPE_BASE_TRANSFORM)

State* stateOf(GstBaseTransform* transform)
{
    return reinterpret_cast<GstUkeEglNv12*>(transform)->state;
}

GstCaps* transformCaps(GstBaseTransform*, GstPadDirection direction, GstCaps* caps, GstCaps* filter)
{
    auto* prototype = gst_caps_from_string(direction == GST_PAD_SINK ? nv12Caps : rgbCaps);
    if (gst_caps_is_empty(caps)) {
        gst_caps_unref(prototype);
        return gst_caps_new_empty();
    }
    auto* transformed = gst_caps_new_empty();
    for (guint index = 0; index < gst_caps_get_size(caps); ++index) {
        auto* candidate = gst_caps_copy(prototype);
        const GValue* fps = gst_structure_get_value(gst_caps_get_structure(caps, index), "framerate");
        if (fps)
            gst_structure_set_value(gst_caps_get_structure(candidate, 0), "framerate", fps);
        gst_caps_append(transformed, candidate);
    }
    if (gst_caps_is_any(caps))
        gst_caps_append(transformed, gst_caps_ref(prototype));
    gst_caps_unref(prototype);
    if (!filter)
        return transformed;
    auto* accepted = gst_caps_intersect_full(filter, transformed, GST_CAPS_INTERSECT_FIRST);
    gst_caps_unref(transformed);
    return accepted;
}

gboolean setCaps(GstBaseTransform* transform, GstCaps* input, GstCaps*)
{
    auto* state = stateOf(transform);
    if (!state)
        return FALSE;
    state->context.reset();
    return gst_video_info_dma_drm_from_caps(&state->input, input);
}

gboolean proposeAllocation(GstBaseTransform*, GstQuery*, GstQuery* query)
{
    gst_query_add_allocation_meta(query, GST_VIDEO_META_API_TYPE, nullptr);
    return TRUE;
}

gboolean decideAllocation(GstBaseTransform* transform, GstQuery* query)
{
    if (!gst_query_get_n_allocation_pools(query))
        return FALSE;
    GstBufferPool* pool = nullptr;
    gst_query_parse_nth_allocation_pool(query, 0, &pool, nullptr, nullptr, nullptr);
    if (!pool)
        return FALSE;
    auto* config = gst_buffer_pool_get_config(pool);
    gst_buffer_pool_config_add_option(config, GST_BUFFER_POOL_OPTION_VIDEO_META);
    const gboolean accepted = gst_buffer_pool_set_config(pool, config);
    gst_object_unref(pool);
    return accepted && GST_BASE_TRANSFORM_CLASS(gst_uke_egl_nv12_parent_class)
                           ->decide_allocation(transform, query);
}

std::optional<DmaBufPlane> bufferPlane(GstBuffer* buffer, gsize offset, gint stride)
{
    guint index = 0;
    guint length = 0;
    gsize skip = 0;
    if (stride < 1 || !gst_buffer_find_memory(buffer, offset, 1, &index, &length, &skip))
        return std::nullopt;
    GstMemory* memory = gst_buffer_peek_memory(buffer, index);
    if (!gst_is_dmabuf_memory(memory))
        return std::nullopt;
    gsize start = 0;
    gst_memory_get_sizes(memory, &start, nullptr);
    constexpr auto limit = std::numeric_limits<std::uint32_t>::max();
    if (start > limit || skip > limit - start)
        return std::nullopt;
    return DmaBufPlane{gst_dmabuf_memory_get_fd(memory), static_cast<std::uint32_t>(start + skip),
                       static_cast<std::uint32_t>(stride)};
}

VisibleRect aspectFit(guint width, guint height, guint parN, guint parD)
{
    const std::uint64_t aspectN = std::uint64_t(width) * parN;
    const std::uint64_t aspectD = std::uint64_t(height) * parD;
    if (aspectN * outputHeight > aspectD * outputWidth) {
        const auto rows = static_cast<guint>(outputWidth * aspectD / aspectN) & ~1U;
        return {0, ((outputHeight - rows) / 2) & ~1U, outputWidth, rows};
    }
    const auto columns = static_cast<guint>(outputHeight * aspectN / aspectD) & ~1U;
    return {((outputWidth - columns) / 2) & ~1U, 0, columns, outputHeight};
}

bool waitReadable(int fd)
{
    pollfd descriptor{fd, POLLIN, 0};
    const int result = poll(&descriptor, 1, 1000);
    return result == 1 && (descriptor.revents & POLLIN) &&
           !(descriptor.revents & (POLLERR | POLLHUP | POLLNVAL));
}

GstFlowReturn streamError(GstBaseTransform* transform, const char* detail)
{
    GST_ELEMENT_ERROR(transform, RESOURCE, FAILED, ("%s", detail), (nullptr));
    return GST_FLOW_ERROR;
}

GstFlowReturn transformFrame(GstBaseTransform* transform, GstBuffer* input, GstBuffer* output)
{
    auto& state = *stateOf(transform);
    const GstVideoMeta* inMeta = gst_buffer_get_video_meta(input);
    const GstVideoMeta* outMeta = gst_buffer_get_video_meta(output);
    if (!inMeta || inMeta->n_planes != 1 || !outMeta || outMeta->n_planes != 2 ||
        outMeta->format != GST_VIDEO_FORMAT_NV12 ||
        outMeta->width != outputWidth || outMeta->height != outputHeight ||
        inMeta->width != static_cast<guint>(state.input.vinfo.width) ||
        inMeta->height != static_cast<guint>(state.input.vinfo.height) ||
        !inMeta->width || !inMeta->height)
        return streamError(transform, "The capture or encoder did not provide its expected video layout");
    if (const auto* crop = gst_buffer_get_video_crop_meta(input);
        crop && (crop->x || crop->y || crop->width != inMeta->width || crop->height != inMeta->height))
        return streamError(transform, "The captured image uses an unsupported visible crop");
    const auto source = bufferPlane(input, inMeta->offset[0], inMeta->stride[0]);
    const auto luma = bufferPlane(output, outMeta->offset[0], outMeta->stride[0]);
    const auto chroma = bufferPlane(output, outMeta->offset[1], outMeta->stride[1]);
    if (!source || !luma || !chroma || luma->fd != chroma->fd || luma->offset ||
        luma->pitch < outputWidth || luma->pitch != chroma->pitch || chroma->offset % luma->pitch ||
        gst_buffer_n_memory(output) != 1)
        return streamError(transform, "The downstream encoder pool did not provide a contiguous NV12 DMA-BUF");
    const guint storageHeight = chroma->offset / luma->pitch;
    if (storageHeight < outputHeight ||
        std::uint64_t(chroma->offset) + std::uint64_t(luma->pitch) * (storageHeight / 2) >
            gst_buffer_get_size(output))
        return streamError(transform, "The encoder DMA-BUF does not contain its padded NV12 planes");
    if (!waitReadable(source->fd))
        return streamError(transform, "The compositor DMA-BUF did not become ready");

    if (!state.context) {
        auto context = std::unique_ptr<Context>(new (std::nothrow) Context);
        if (!context || !context->create())
            return streamError(transform, "EGL YUV rendering with native fences is unavailable");
        state.context = std::move(context);
    }
    auto& egl = *state.context;
    if (!egl.makeCurrent())
        return streamError(transform, "The EGL conversion context could not become current");
    const CurrentContext current{egl.display};
    const std::array sourcePlanes{*source};
    const std::array targetPlanes{*luma, *chroma};
    const GLuint src = egl.renderer->importSource({inMeta->width, inMeta->height,
        state.input.drm_fourcc, state.input.drm_modifier, sourcePlanes});
    const GLuint dst = egl.target(luma->pitch, storageHeight, targetPlanes);
    const guint parN = state.input.vinfo.par_n > 0 ? state.input.vinfo.par_n : 1;
    const guint parD = state.input.vinfo.par_d > 0 ? state.input.vinfo.par_d : 1;
    const auto visible = aspectFit(inMeta->width, inMeta->height, parN, parD);
    const int fence = src && dst ? egl.renderer->render(src, dst, luma->pitch, storageHeight, visible) : -1;
    const bool finished = fence >= 0 && waitReadable(fence);
    if (fence >= 0) {
        if (!finished)
            glFinish(); // Retain the buffers until submitted GPU work finishes on error.
        close(fence);
    }
    if (src)
        glDeleteTextures(1, &src);
    if (!finished)
        return streamError(transform, "Rendering into the encoder DMA-BUF failed");
    return GST_FLOW_OK;
}

gboolean stop(GstBaseTransform* transform)
{
    if (auto* state = stateOf(transform))
        state->context.reset();
    return TRUE;
}

void finalize(GObject* object)
{
    delete reinterpret_cast<GstUkeEglNv12*>(object)->state;
    G_OBJECT_CLASS(gst_uke_egl_nv12_parent_class)->finalize(object);
}

void gst_uke_egl_nv12_class_init(GstUkeEglNv12Class* type)
{
    auto* element = GST_ELEMENT_CLASS(type);
    gst_element_class_set_static_metadata(element, "Uke EGL NV12 converter", "Filter/Converter/Video",
        "Renders desktop DMA-BUF video into the encoder's NV12 pool", "Uke Linux");
    for (auto direction : {GST_PAD_SINK, GST_PAD_SRC}) {
        const bool sink = direction == GST_PAD_SINK;
        GstCaps* caps = gst_caps_from_string(sink ? rgbCaps : nv12Caps);
        gst_element_class_add_pad_template(element,
            gst_pad_template_new(sink ? "sink" : "src", direction, GST_PAD_ALWAYS, caps));
        gst_caps_unref(caps);
    }
    G_OBJECT_CLASS(type)->finalize = finalize;
    auto* transform = GST_BASE_TRANSFORM_CLASS(type);
    transform->set_caps = setCaps;
    transform->transform_caps = transformCaps;
    transform->propose_allocation = proposeAllocation;
    transform->decide_allocation = decideAllocation;
    transform->transform = transformFrame;
    transform->stop = stop;
}

void gst_uke_egl_nv12_init(GstUkeEglNv12* self)
{
    self->state = new (std::nothrow) State;
}

gboolean pluginInit(GstPlugin* plugin)
{
    return gst_element_register(plugin, "ukeeglnv12", GST_RANK_NONE, gst_uke_egl_nv12_get_type());
}

}

#ifndef PACKAGE
#define PACKAGE "uke-control"
#endif

GST_PLUGIN_DEFINE(GST_VERSION_MAJOR, GST_VERSION_MINOR, ukeeglnv12, "Uke EGL video conversion",
    pluginInit, UKE_VERSION, "GPL", "Uke Control", "https://github.com/MCC45TR/uke-linux-hardware-support")
