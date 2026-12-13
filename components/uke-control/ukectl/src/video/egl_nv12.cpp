// SPDX-License-Identifier: GPL-3.0-or-later
#include "egl_nv12.hpp"

#include <array>
#include <limits>
#include <string_view>


namespace uke::video {
namespace {

constexpr std::string_view vertex = R"GLSL(#version 300 es
void main() {
    const vec2 vertices[3] = vec2[3](vec2(-1.0, -1.0),
                                    vec2( 3.0, -1.0),
                                    vec2(-1.0,  3.0));
    gl_Position = vec4(vertices[gl_VertexID], 0.0, 1.0);
}
)GLSL";

constexpr std::string_view fragment = R"GLSL(#version 300 es
#extension GL_OES_EGL_image_external_essl3 : require
#extension GL_EXT_YUV_target : require
precision highp float;
uniform samplerExternalOES desktop;
uniform vec4 picture;
layout(yuv) out vec4 color;
void main() {
    vec2 uv = (gl_FragCoord.xy - picture.xy) / picture.zw;
    if (any(lessThan(uv, vec2(0.0))) || any(greaterThanEqual(uv, vec2(1.0)))) {
        color = vec4(16.0, 128.0, 128.0, 255.0) / 255.0;
    } else {
        color = vec4(rgb_2_yuv(texture(desktop, uv).rgb, itu_709), 1.0);
    }
}
)GLSL";

constexpr std::uint32_t fourcc(char a, char b, char c, char d)
{
    return std::uint32_t(a) | (std::uint32_t(b) << 8) |
           (std::uint32_t(c) << 16) | (std::uint32_t(d) << 24);
}

constexpr EGLint maxAttribute = std::numeric_limits<EGLint>::max();

struct PlaneKeys {
    EGLint fd;
    EGLint offset;
    EGLint pitch;
    EGLint modifierLo;
    EGLint modifierHi;
};

constexpr std::array planeKeys{
    PlaneKeys{EGL_DMA_BUF_PLANE0_FD_EXT, EGL_DMA_BUF_PLANE0_OFFSET_EXT,
              EGL_DMA_BUF_PLANE0_PITCH_EXT, EGL_DMA_BUF_PLANE0_MODIFIER_LO_EXT,
              EGL_DMA_BUF_PLANE0_MODIFIER_HI_EXT},
    PlaneKeys{EGL_DMA_BUF_PLANE1_FD_EXT, EGL_DMA_BUF_PLANE1_OFFSET_EXT,
              EGL_DMA_BUF_PLANE1_PITCH_EXT, EGL_DMA_BUF_PLANE1_MODIFIER_LO_EXT,
              EGL_DMA_BUF_PLANE1_MODIFIER_HI_EXT},
    PlaneKeys{EGL_DMA_BUF_PLANE2_FD_EXT, EGL_DMA_BUF_PLANE2_OFFSET_EXT,
              EGL_DMA_BUF_PLANE2_PITCH_EXT, EGL_DMA_BUF_PLANE2_MODIFIER_LO_EXT,
              EGL_DMA_BUF_PLANE2_MODIFIER_HI_EXT},
    PlaneKeys{EGL_DMA_BUF_PLANE3_FD_EXT, EGL_DMA_BUF_PLANE3_OFFSET_EXT,
              EGL_DMA_BUF_PLANE3_PITCH_EXT, EGL_DMA_BUF_PLANE3_MODIFIER_LO_EXT,
              EGL_DMA_BUF_PLANE3_MODIFIER_HI_EXT},
};

bool eglExtension(std::string_view extensions, std::string_view name)
{
    while (!extensions.empty()) {
        const auto separator = extensions.find(' ');
        if (extensions.substr(0, separator) == name)
            return true;
        if (separator == std::string_view::npos)
            break;
        extensions.remove_prefix(separator + 1);
    }
    return false;
}

bool glExtension(std::string_view name)
{
    GLint count = 0;
    glGetIntegerv(GL_NUM_EXTENSIONS, &count);
    for (GLint index = 0; index < count; ++index) {
        const auto* entry = reinterpret_cast<const char*>(glGetStringi(GL_EXTENSIONS, index));
        if (entry && entry == name)
            return true;
    }
    return false;
}

GLuint compile(GLenum type, std::string_view source)
{
    const GLuint shader = glCreateShader(type);
    if (!shader)
        return 0;
    const auto* text = source.data();
    const auto size = static_cast<GLint>(source.size());
    glShaderSource(shader, 1, &text, &size);
    glCompileShader(shader);
    GLint compiled = GL_FALSE;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &compiled);
    if (compiled != GL_TRUE) {
        glDeleteShader(shader);
        return 0;
    }
    return shader;
}

GLuint linkProgram()
{
    const GLuint vs = compile(GL_VERTEX_SHADER, vertex);
    const GLuint fs = compile(GL_FRAGMENT_SHADER, fragment);
    GLuint program = 0;
    if (vs && fs) {
        program = glCreateProgram();
        if (program) {
            glAttachShader(program, vs);
            glAttachShader(program, fs);
            glLinkProgram(program);
            GLint linked = GL_FALSE;
            glGetProgramiv(program, GL_LINK_STATUS, &linked);
            if (linked != GL_TRUE) {
                glDeleteProgram(program);
                program = 0;
            }
        }
    }
    glDeleteShader(vs);
    glDeleteShader(fs);
    return program;
}

}

EglNv12Renderer::EglNv12Renderer(EGLDisplay display)
    : display_(display), context_(eglGetCurrentContext())
{
    if (context_ == EGL_NO_CONTEXT || eglGetCurrentDisplay() != display_)
        return;
    const char* extensions = eglQueryString(display_, EGL_EXTENSIONS);
    if (!extensions || !eglExtension(extensions, "EGL_EXT_image_dma_buf_import_modifiers") ||
        !eglExtension(extensions, "EGL_ANDROID_native_fence_sync") ||
        !glExtension("GL_EXT_YUV_target") || !glExtension("GL_OES_EGL_image_external_essl3"))
        return;

    createImage_ = reinterpret_cast<PFNEGLCREATEIMAGEKHRPROC>(eglGetProcAddress("eglCreateImageKHR"));
    destroyImage_ = reinterpret_cast<PFNEGLDESTROYIMAGEKHRPROC>(eglGetProcAddress("eglDestroyImageKHR"));
    createSync_ = reinterpret_cast<PFNEGLCREATESYNCKHRPROC>(eglGetProcAddress("eglCreateSyncKHR"));
    destroySync_ = reinterpret_cast<PFNEGLDESTROYSYNCKHRPROC>(eglGetProcAddress("eglDestroySyncKHR"));
    duplicateFence_ = reinterpret_cast<PFNEGLDUPNATIVEFENCEFDANDROIDPROC>(
        eglGetProcAddress("eglDupNativeFenceFDANDROID"));
    bindImage_ = reinterpret_cast<PFNGLEGLIMAGETARGETTEXTURE2DOESPROC>(
        eglGetProcAddress("glEGLImageTargetTexture2DOES"));
    if (!createImage_ || !destroyImage_ || !createSync_ || !destroySync_ || !duplicateFence_ || !bindImage_)
        return;

    program_ = linkProgram();
    if (!program_)
        return;
    pictureUniform_ = glGetUniformLocation(program_, "picture");
    glUseProgram(program_);
    glUniform1i(glGetUniformLocation(program_, "desktop"), 0);
    glGenFramebuffers(1, &framebuffer_);
}

EglNv12Renderer::~EglNv12Renderer()
{
    if (framebuffer_)
        glDeleteFramebuffers(1, &framebuffer_);
    if (program_)
        glDeleteProgram(program_);
}

bool EglNv12Renderer::available() const
{
    return program_ && framebuffer_ && pictureUniform_ >= 0 &&
           eglGetCurrentContext() == context_ && eglGetCurrentDisplay() == display_;
}

GLuint EglNv12Renderer::importSource(const DmaBufImage& image) const
{
    if (image.fourcc != fourcc('X', 'R', '2', '4') && image.fourcc != fourcc('A', 'R', '2', '4'))
        return 0;
    return import(image);
}

GLuint EglNv12Renderer::importDestination(const DmaBufImage& image) const
{
    if (image.fourcc != fourcc('N', 'V', '1', '2') || image.modifier != 0 ||
        image.planes.size() != 2 || ((image.width | image.height) & 1))
        return 0;
    const auto& luma = image.planes[0];
    const auto& chroma = image.planes[1];
    if (luma.fd != chroma.fd || luma.offset != 0 ||
        luma.pitch < image.width || (luma.pitch & 1) || chroma.pitch != luma.pitch ||
        std::uint64_t(chroma.offset) != std::uint64_t(luma.pitch) * image.height)
        return 0;
    return import(image);
}

GLuint EglNv12Renderer::import(const DmaBufImage& image) const
{
    if (!available() || !image.width || !image.height ||
        image.width > maxAttribute || image.height > maxAttribute ||
        image.planes.empty() || image.planes.size() > planeKeys.size())
        return 0;

    std::array<EGLint, 7 + planeKeys.size() * 10> attributes{
        EGL_WIDTH, static_cast<EGLint>(image.width),
        EGL_HEIGHT, static_cast<EGLint>(image.height),
        EGL_LINUX_DRM_FOURCC_EXT, static_cast<EGLint>(image.fourcc),
    };
    std::size_t count = 6;
    for (std::size_t index = 0; index < image.planes.size(); ++index) {
        const auto& plane = image.planes[index];
        const auto& keys = planeKeys[index];
        if (plane.fd < 0 || plane.offset > maxAttribute || !plane.pitch || plane.pitch > maxAttribute)
            return 0;
        attributes[count++] = keys.fd;
        attributes[count++] = plane.fd;
        attributes[count++] = keys.offset;
        attributes[count++] = static_cast<EGLint>(plane.offset);
        attributes[count++] = keys.pitch;
        attributes[count++] = static_cast<EGLint>(plane.pitch);
        attributes[count++] = keys.modifierLo;
        attributes[count++] = static_cast<EGLint>(static_cast<std::uint32_t>(image.modifier));
        attributes[count++] = keys.modifierHi;
        attributes[count++] = static_cast<EGLint>(image.modifier >> 32);
    }
    attributes[count] = EGL_NONE;

    EGLImageKHR imported = createImage_(display_, EGL_NO_CONTEXT, EGL_LINUX_DMA_BUF_EXT,
                                        nullptr, attributes.data());
    if (imported == EGL_NO_IMAGE_KHR)
        return 0;
    GLuint texture = 0;
    glGenTextures(1, &texture);
    glBindTexture(GL_TEXTURE_EXTERNAL_OES, texture);
    bindImage_(GL_TEXTURE_EXTERNAL_OES, imported);
    glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
    glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
    glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
    destroyImage_(display_, imported);
    if (glGetError() != GL_NO_ERROR) {
        glDeleteTextures(1, &texture);
        return 0;
    }
    return texture;
}

int EglNv12Renderer::render(GLuint source, GLuint destination, std::uint32_t width,
                            std::uint32_t height, VisibleRect picture) const
{
    if (!available() || !source || !destination || source == destination ||
        !width || !height || width > maxAttribute || height > maxAttribute ||
        picture.left > width || picture.top > height ||
        !picture.width || picture.width > width - picture.left ||
        !picture.height || picture.height > height - picture.top ||
        ((width | height | picture.left | picture.top | picture.width | picture.height) & 1))
        return -1;

    glBindFramebuffer(GL_FRAMEBUFFER, framebuffer_);
    glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_EXTERNAL_OES, destination, 0);
    const auto detach = [] {
        glFramebufferTexture2D(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_EXTERNAL_OES, 0, 0);
    };
    if (glCheckFramebufferStatus(GL_FRAMEBUFFER) != GL_FRAMEBUFFER_COMPLETE) {
        detach();
        return -1;
    }

    glDisable(GL_BLEND);
    glDisable(GL_DEPTH_TEST);
    glDisable(GL_SCISSOR_TEST);
    glDisable(GL_CULL_FACE);
    glDisable(GL_DITHER);
    glDisable(GL_RASTERIZER_DISCARD);
    glColorMask(GL_TRUE, GL_TRUE, GL_TRUE, GL_TRUE);
    glViewport(0, 0, static_cast<GLsizei>(width), static_cast<GLsizei>(height));
    glUseProgram(program_);
    glUniform4f(pictureUniform_, static_cast<float>(picture.left), static_cast<float>(picture.top),
                static_cast<float>(picture.width), static_cast<float>(picture.height));
    glActiveTexture(GL_TEXTURE0);
    glBindTexture(GL_TEXTURE_EXTERNAL_OES, source);
    glDrawArrays(GL_TRIANGLES, 0, 3);
    detach();
    if (glGetError() != GL_NO_ERROR) {
        glFinish();
        return -1;
    }

    const EGLint attributes[] = {EGL_NONE};
    EGLSyncKHR sync = createSync_(display_, EGL_SYNC_NATIVE_FENCE_ANDROID, attributes);
    if (sync == EGL_NO_SYNC_KHR) {
        glFinish();
        return -1;
    }
    glFlush();
    const int fd = duplicateFence_(display_, sync);
    destroySync_(display_, sync);
    if (fd < 0)
        glFinish();
    return fd;
}

}
