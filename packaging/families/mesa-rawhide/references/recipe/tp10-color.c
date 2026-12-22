#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdio.h>
#include "util/u_ycbcr.h"

typedef struct { float rgb[3]; } coefficients;
typedef struct { unsigned yuv_native_unorm_external; } tex_options;

static coefficients nir_fmul_imm(void *builder, coefficients column, float scale)
{
    (void)builder;
    for (unsigned i = 0; i < 3; ++i)
        column.rgb[i] *= scale;
    return column;
}

static void convert(float rgb[3], const unsigned codes[3], unsigned bpc,
                    bool full_range, bool native, const float coeffs[3])
{
    const unsigned texture_index = 31;
    tex_options config = { .yuv_native_unorm_external = native ? 1u << texture_index : 0 };
    const tex_options *options = &config;
    void *b = NULL;
    coefficients m0, m1, m2;
    unsigned depths[] = { bpc, bpc, bpc };
    float range[3][2], matrix[3][4];
    if (full_range)
        util_get_full_range_coeffs(range, depths);
    else
        util_get_narrow_range_coeffs(range, depths);
    util_get_ycbcr_to_rgb_matrix(matrix, coeffs);
    util_ycbcr_adjust_from_range(matrix, range);
    for (unsigned i = 0; i < 3; ++i) {
        m0.rgb[i] = matrix[i][0];
        m1.rgb[i] = matrix[i][1];
        m2.rgb[i] = matrix[i][2];
    }
   if (bpc != 8 && !(options->yuv_native_unorm_external & (1u << texture_index))) {
      float scale = 65535.0f / ((1u << bpc) - 1u);
      m0 = nir_fmul_imm(b, m0, scale);
      m1 = nir_fmul_imm(b, m1, scale);
      m2 = nir_fmul_imm(b, m2, scale);
   }
    const float max_code = native || bpc == 8 ? (1u << bpc) - 1u : 65535;
    for (unsigned i = 0; i < 3; ++i)
        rgb[i] = (codes[0] * m0.rgb[i] + codes[1] * m1.rgb[i] +
                  codes[2] * m2.rgb[i]) / max_code + matrix[i][3];
}

static void expected(double rgb[3], const unsigned codes[3], unsigned bpc,
                     bool full, const float coeffs[3])
{
    double maximum = (1u << bpc) - 1;
    double multiplier = 1u << (bpc - 8);
    double y = full ? codes[0] / maximum : (codes[0] / multiplier - 16.) / 219.;
    double u = full ? (codes[1] - 128. * multiplier) / maximum :
                      (codes[1] / multiplier - 128.) / 224.;
    double v = full ? (codes[2] - 128. * multiplier) / maximum :
                      (codes[2] / multiplier - 128.) / 224.;
    rgb[0] = y + 2. * (1. - coeffs[0]) * v;
    rgb[2] = y + 2. * (1. - coeffs[2]) * u;
    rgb[1] = (y - coeffs[0] * rgb[0] - coeffs[2] * rgb[2]) / coeffs[1];
}

int main(void)
{
    const float *matrix[] = { util_ycbcr_bt601_coeffs, util_ycbcr_bt709_coeffs,
                              util_ycbcr_bt2020_coeffs };
    const unsigned vectors[][3] = {
        { 0, 128, 128 }, { 16, 128, 128 }, { 235, 128, 128 }, { 255, 128, 128 },
        { 112, 60, 201 }, { 146, 222, 48 }, { 173, 239, 239 }, { 107, 16, 16 },
    };
    for (unsigned depth = 8; depth <= 12; depth += 2) {
        for (unsigned space = 0; space < 3; ++space) {
            for (unsigned full = 0; full < 2; ++full) {
                for (unsigned n = 0; n < sizeof(vectors) / sizeof(vectors[0]); ++n) {
                    const unsigned codes[] = { vectors[n][0] << (depth - 8),
                                               vectors[n][1] << (depth - 8),
                                               vectors[n][2] << (depth - 8) };
                    float native[3], legacy[3];
                    double reference[3];
                    convert(native, codes, depth, full, true, matrix[space]);
                    convert(legacy, codes, depth, full, false, matrix[space]);
                    expected(reference, codes, depth, full, matrix[space]);
                    for (unsigned i = 0; i < 3; ++i) {
                        assert(fabs(native[i] - reference[i]) < 0.000002);
                        assert(fabs(legacy[i] - reference[i]) < 0.000002);
                    }
                }
            }
        }
        printf("%u-bit normalized and existing sources match BT.601, BT.709 and BT.2020 in both ranges\n", depth);
    }
}
