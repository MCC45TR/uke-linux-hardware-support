// SPDX-License-Identifier: GPL-3.0-or-later
#pragma once

#include <EGL/egl.h>
#include <EGL/eglext.h>
#include <GLES3/gl3.h>
#include <GLES2/gl2ext.h>

#include <cstdint>
#include <span>

namespace uke::video {

struct DmaBufPlane {
    int fd;
    std::uint32_t offset;
    std::uint32_t pitch;
};

// The caller keeps the source buffer and destination slot until the GPU fence signals.
struct DmaBufImage {
    std::uint32_t width;
    std::uint32_t height;
    std::uint32_t fourcc;
    std::uint64_t modifier;
    std::span<const DmaBufPlane> planes;
};

struct VisibleRect {
    std::uint32_t left;
    std::uint32_t top;
    std::uint32_t width;
    std::uint32_t height;
};

// Requires an exclusive, current EGL/GLES context, including during destruction.
// The caller supplies sRGB input and the encoder's negotiated linear NV12 geometry.
class EglNv12Renderer {
public:
    explicit EglNv12Renderer(EGLDisplay display);
    ~EglNv12Renderer();
    void abandonContext() { program_ = 0; framebuffer_ = 0; }
    EglNv12Renderer(const EglNv12Renderer&) = delete;
    EglNv12Renderer& operator=(const EglNv12Renderer&) = delete;

    [[nodiscard]] bool available() const;
    [[nodiscard]] GLuint importSource(const DmaBufImage& image) const;
    [[nodiscard]] GLuint importDestination(const DmaBufImage& image) const;

    // Textures are imported once per pool slot and deleted by the caller on retirement.
    // The returned fence is caller-owned. A negative result must never be queued to Iris.
    [[nodiscard]] int render(GLuint source, GLuint destination, std::uint32_t storageWidth,
                             std::uint32_t storageHeight, VisibleRect picture) const;

private:
    GLuint import(const DmaBufImage& image) const;
    EGLDisplay display_;
    EGLContext context_;
    GLuint program_ = 0;
    GLint pictureUniform_ = -1;
    GLuint framebuffer_ = 0;
    PFNEGLCREATEIMAGEKHRPROC createImage_ = nullptr;
    PFNEGLDESTROYIMAGEKHRPROC destroyImage_ = nullptr;
    PFNEGLCREATESYNCKHRPROC createSync_ = nullptr;
    PFNEGLDESTROYSYNCKHRPROC destroySync_ = nullptr;
    PFNEGLDUPNATIVEFENCEFDANDROIDPROC duplicateFence_ = nullptr;
    PFNGLEGLIMAGETARGETTEXTURE2DOESPROC bindImage_ = nullptr;
};

}
