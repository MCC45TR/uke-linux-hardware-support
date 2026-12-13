// SPDX-License-Identifier: MIT
#include <gst/audio/gstaudiodecoder.h>
#include <stdbool.h>

typedef struct JocSession JocSession;
typedef struct { float *data; gsize bytes; gpointer owner; } Pcm;
extern JocSession *uke_joc_new(void);
extern void uke_joc_free(JocSession *);
extern bool uke_joc_push(JocSession *, const guint8 *, gsize);
extern int uke_joc_pull(JocSession *, Pcm *);
extern void uke_joc_release(gpointer);

typedef struct {
    GstAudioDecoder parent;
    JocSession *session;
    bool partial;
} UkeJoc;
typedef GstAudioDecoderClass UkeJocClass;
G_DEFINE_TYPE(UkeJoc, uke_joc, GST_TYPE_AUDIO_DECODER)

static GstStaticPadTemplate input = GST_STATIC_PAD_TEMPLATE("sink",
    GST_PAD_SINK, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("audio/x-eac3, framed=(boolean)true, rate=(int)48000"));
static GstStaticPadTemplate output = GST_STATIC_PAD_TEMPLATE("src",
    GST_PAD_SRC, GST_PAD_ALWAYS,
    GST_STATIC_CAPS("audio/x-raw, format=(string)" GST_AUDIO_NE(F32)
                    ", rate=(int)48000, channels=(int)2, layout=(string)interleaved"));

static gboolean stop(GstAudioDecoder *dec)
{
    UkeJoc *self = (UkeJoc *)dec;
    g_clear_pointer(&self->session, uke_joc_free);
    self->partial = false;
    return TRUE;
}

static void flush(GstAudioDecoder *dec, gboolean hard)
{
    (void)hard;
    stop(dec);
}

// Compressed channel counts describe the stream before rendering. The
// default GstAudioDecoder proxy would restrict them to the stereo sink.
static GstCaps *get_caps(GstAudioDecoder *dec, GstCaps *filter)
{
    GstCaps *caps = gst_pad_get_pad_template_caps(GST_AUDIO_DECODER_SINK_PAD(dec));
    if (!filter)
        return caps;
    GstCaps *intersection = gst_caps_intersect_full(filter, caps, GST_CAPS_INTERSECT_FIRST);
    gst_caps_unref(caps);
    return intersection;
}

static gboolean set_format(GstAudioDecoder *dec, GstCaps *caps)
{
    (void)caps;
    stop(dec);
    GstAudioInfo info;
    gst_audio_info_init(&info);
    gst_audio_info_set_format(&info, GST_AUDIO_FORMAT_F32, 48000, 2, NULL);
    return gst_audio_decoder_set_output_format(dec, &info);
}

static GstFlowReturn handle_frame(GstAudioDecoder *dec, GstBuffer *in)
{
    UkeJoc *self = (UkeJoc *)dec;
    if (in) {
        GstMapInfo map;
        gsize size = gst_buffer_get_size(in);
        if (size < 6 || size > 4096)
            goto invalid;
        if (!self->session)
            self->session = uke_joc_new();
        if (!self->session || !gst_buffer_map(in, &map, GST_MAP_READ))
            goto invalid;
        bool ok = uke_joc_push(self->session, map.data, map.size);
        gst_buffer_unmap(in, &map);
        if (!ok)
            goto invalid;
    } else {
        if (!self->session)
            return GST_FLOW_OK;
        if (!uke_joc_push(self->session, NULL, 0))
            goto invalid;
    }

    // The limiter holds 32 stereo samples. Discard only the startup
    // padding, then finish each input with the next block's prefix.
    // Subframes share the renderer's memory and can flow immediately.
    const gsize prefix = 32 * 2 * sizeof(float);
    const gsize unit = 1536 * 2 * sizeof(float);
    Pcm pcm;
    int result = 0;
    while (self->session && (result = uke_joc_pull(self->session, &pcm)) > 0) {
        if (pcm.bytes != unit && (pcm.bytes != prefix || !self->partial || in)) {
            uke_joc_release(pcm.owner);
            goto invalid;
        }
        GstBuffer *out = gst_buffer_new_wrapped_full(GST_MEMORY_FLAG_READONLY,
            pcm.data, pcm.bytes, 0, pcm.bytes, pcm.owner, uke_joc_release);
        if (self->partial) {
            GstBuffer *tail = gst_buffer_copy_region(out, GST_BUFFER_COPY_MEMORY, 0, prefix);
            if (!tail) {
                gst_buffer_unref(out);
                goto invalid;
            }
            self->partial = false;
            GstFlowReturn flow = gst_audio_decoder_finish_frame(dec, tail, 1);
            if (flow != GST_FLOW_OK || !self->session) {
                gst_buffer_unref(out);
                return flow;
            }
        }
        if (pcm.bytes == prefix) {
            gst_buffer_unref(out);
            continue;
        }
        gst_buffer_resize(out, prefix, unit - prefix);
        self->partial = true;
        GstFlowReturn flow = gst_audio_decoder_finish_subframe(dec, out);
        if (flow != GST_FLOW_OK)
            return flow;
    }
    if (result < 0 || (!in && self->partial))
        goto invalid;
    if (!in)
        stop(dec);
    return GST_FLOW_OK;

invalid:
    stop(dec);
    GST_ELEMENT_ERROR(dec, STREAM, DECODE,
                      ("Expected independent six-block 48 kHz E-AC-3 with JOC objects"), (NULL));
    return GST_FLOW_ERROR;
}

static void uke_joc_init(UkeJoc *self)
{
    gst_audio_decoder_set_needs_format(GST_AUDIO_DECODER(self), TRUE);
    gst_audio_decoder_set_drainable(GST_AUDIO_DECODER(self), TRUE);
}

static void uke_joc_class_init(UkeJocClass *klass)
{
    GstElementClass *element = GST_ELEMENT_CLASS(klass);
    gst_element_class_set_static_metadata(element, "Uke E-AC-3 JOC stereo decoder",
        "Codec/Decoder/Audio", "Render framed 48 kHz JOC audio to stereo", "Uke Linux");
    gst_element_class_add_static_pad_template(element, &input);
    gst_element_class_add_static_pad_template(element, &output);
    klass->getcaps = get_caps;
    klass->set_format = set_format;
    klass->stop = stop;
    klass->flush = flush;
    klass->handle_frame = handle_frame;
}

static gboolean register_decoder(GstPlugin *plugin)
{
    // Keep full E-AC-3 decoders ahead of this narrower fallback.
    return gst_element_register(plugin, "ukejocdec", GST_RANK_MARGINAL, uke_joc_get_type());
}

#define PACKAGE "uke-control"
GST_PLUGIN_DEFINE(GST_VERSION_MAJOR, GST_VERSION_MINOR, ukejoc,
    "Uke automatic JOC stereo playback", register_decoder,
    UKE_VERSION, "MIT/X11", PACKAGE, "https://github.com/MCC45TR/uke-linux")
