// SPDX-License-Identifier: MIT
// Little CMS bindings for the retained O82 relative-colorimetric transform.

use std::ffi::{c_char, c_int, c_void};
use std::ptr::{NonNull, null, null_mut};

use super::profile::{Profile as Factory, Rgb};

type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy)]
pub(super) enum Primaries {
    Srgb,
    DisplayP3,
}

#[repr(C)]
struct XyY {
    x: f64,
    y: f64,
    luminance: f64,
}

impl XyY {
    const fn chromaticity(x: f64, y: f64) -> Self {
        Self { x, y, luminance: 1.0 }
    }
}

#[repr(C)]
struct RgbXyY {
    red: XyY,
    green: XyY,
    blue: XyY,
}

impl RgbXyY {
    const fn new(red: (f64, f64), green: (f64, f64), blue: (f64, f64)) -> Self {
        Self {
            red: XyY::chromaticity(red.0, red.1),
            green: XyY::chromaticity(green.0, green.1),
            blue: XyY::chromaticity(blue.0, blue.1),
        }
    }
}

const WHITE: XyY = XyY::chromaticity(0.3127, 0.3290);
const BT2020: RgbXyY = RgbXyY::new((0.708, 0.292), (0.170, 0.797), (0.131, 0.046));
const DISPLAY_P3: RgbXyY = RgbXyY::new((0.68, 0.32), (0.265, 0.69), (0.15, 0.06));
const SRGB: RgbXyY = RgbXyY::new((0.64, 0.33), (0.30, 0.60), (0.15, 0.06));
const RGB_DOUBLE: u32 = (1 << 22) | (4 << 16) | (3 << 3);
const RELATIVE_COLORIMETRIC: u32 = 1;
const NO_OPTIMIZE_OR_CACHE: u32 = 0x0100 | 0x0040;

#[link(name = "lcms2")]
unsafe extern "C" {
    fn cmsBuildGamma(context: *mut c_void, gamma: f64) -> *mut c_void;
    fn cmsFreeToneCurve(curve: *mut c_void);
    fn cmsCreateRGBProfile(white: *const XyY, primaries: *const RgbXyY,
        curves: *const *mut c_void) -> *mut c_void;
    fn cmsCloseProfile(profile: *mut c_void) -> c_int;
    fn cmsCreateTransform(source: *mut c_void, source_format: u32, target: *mut c_void,
        target_format: u32, intent: u32, flags: u32) -> *mut c_void;
    fn cmsDeleteTransform(transform: *mut c_void);
    fn cmsDoTransform(transform: *mut c_void, input: *const c_void, output: *mut c_void, size: u32);
    fn cmsBuildParametricToneCurve(context: *mut c_void, kind: c_int, parameters: *const f64) -> *mut c_void;
    fn cmsReverseToneCurveEx(entries: u32, curve: *const c_void) -> *mut c_void;
    fn cmsCreateProfilePlaceholder(context: *mut c_void) -> *mut c_void;
    fn cmsSetProfileVersion(profile: *mut c_void, version: f64);
    fn cmsSetDeviceClass(profile: *mut c_void, class: u32);
    fn cmsSetColorSpace(profile: *mut c_void, color_space: u32);
    fn cmsSetPCS(profile: *mut c_void, color_space: u32);
    fn cmsSetHeaderRenderingIntent(profile: *mut c_void, intent: u32);
    fn cmsReadTag(profile: *mut c_void, tag: u32) -> *const c_void;
    fn cmsWriteTag(profile: *mut c_void, tag: u32, data: *const c_void) -> c_int;
    fn cmsReadRawTag(profile: *mut c_void, tag: u32, buffer: *mut c_void, size: u32) -> u32;
    fn cmsPipelineAlloc(context: *mut c_void, inputs: u32, outputs: u32) -> *mut c_void;
    fn cmsPipelineFree(pipeline: *mut c_void);
    fn cmsPipelineInsertStage(pipeline: *mut c_void, position: c_int, stage: *mut c_void) -> c_int;
    fn cmsPipelineStageCount(pipeline: *const c_void) -> u32;
    fn cmsPipelineGetPtrToFirstStage(pipeline: *const c_void) -> *const c_void;
    fn cmsStageNext(stage: *const c_void) -> *const c_void;
    fn cmsStageType(stage: *const c_void) -> u32;
    fn cmsStageAllocMatrix(context: *mut c_void, rows: u32, columns: u32, matrix: *const f64,
        offset: *const f64) -> *mut c_void;
    fn cmsStageAllocToneCurves(context: *mut c_void, count: u32, curves: *const *mut c_void) -> *mut c_void;
    fn cmsStageAllocCLut16bit(context: *mut c_void, grid: u32, inputs: u32, outputs: u32,
        table: *const u16) -> *mut c_void;
    fn cmsStageSampleCLut16bit(stage: *mut c_void,
        sampler: unsafe extern "C" fn(*const u16, *mut u16, *mut c_void) -> c_int,
        context: *mut c_void, flags: u32) -> c_int;
    fn cmsStageFree(stage: *mut c_void);
    fn cmsMLUalloc(context: *mut c_void, items: u32) -> *mut c_void;
    fn cmsMLUfree(mlu: *mut c_void);
    fn cmsMLUsetASCII(mlu: *mut c_void, language: *const c_char, country: *const c_char,
        value: *const c_char) -> c_int;
    fn cmsSaveProfileToMem(profile: *mut c_void, output: *mut c_void, bytes: *mut u32) -> c_int;
    fn cmsOpenProfileFromMem(input: *const c_void, bytes: u32) -> *mut c_void;
}

struct ToneCurve(NonNull<c_void>);

impl Drop for ToneCurve {
    fn drop(&mut self) { unsafe { cmsFreeToneCurve(self.0.as_ptr()) }; }
}

struct Profile(NonNull<c_void>);

impl Profile {
    fn rgb(primaries: &RgbXyY, curve: &ToneCurve) -> Result<Self> {
        let curves = [curve.0.as_ptr(); 3];
        let profile = unsafe { cmsCreateRGBProfile(&WHITE, primaries, curves.as_ptr()) };
        NonNull::new(profile).map(Self).ok_or("Native gamut profile allocation failed")
    }
}

impl Drop for Profile {
    fn drop(&mut self) { unsafe { cmsCloseProfile(self.0.as_ptr()) }; }
}

pub(super) struct Bt2020Transform(NonNull<c_void>);

impl Bt2020Transform {
    pub(super) fn new(primaries: Primaries) -> Result<Self> {
        let curve = NonNull::new(unsafe { cmsBuildGamma(null_mut(), 1.0) })
            .map(ToneCurve).ok_or("Native linear curve allocation failed")?;
        let source = Profile::rgb(&BT2020, &curve)?;
        let target = Profile::rgb(match primaries {
            Primaries::Srgb => &SRGB,
            Primaries::DisplayP3 => &DISPLAY_P3,
        }, &curve)?;
        let transform = unsafe {
            cmsCreateTransform(source.0.as_ptr(), RGB_DOUBLE, target.0.as_ptr(),
                RGB_DOUBLE, RELATIVE_COLORIMETRIC, NO_OPTIMIZE_OR_CACHE)
        };
        NonNull::new(transform).map(Self).ok_or("Native gamut conversion allocation failed")
    }

    pub(super) fn convert(&self, input: Rgb) -> Rgb {
        let mut output: Rgb = [0.0; 3];
        // TYPE_RGB_DBL describes three doubles in each buffer for one pixel.
        unsafe { cmsDoTransform(self.0.as_ptr(), input.as_ptr().cast(), output.as_mut_ptr().cast(), 1) };
        output
    }
}

impl Drop for Bt2020Transform {
    fn drop(&mut self) { unsafe { cmsDeleteTransform(self.0.as_ptr()) }; }
}

const fn signature(tag: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*tag)
}

const BTOA0: u32 = signature(b"B2A0");
const BTOA1: u32 = signature(b"B2A1");
const RED_TRC: u32 = signature(b"rTRC");

struct Pipeline(NonNull<c_void>);
struct Stage(NonNull<c_void>);
struct Description(NonNull<c_void>);

impl Drop for Pipeline {
    fn drop(&mut self) { unsafe { cmsPipelineFree(self.0.as_ptr()) }; }
}

impl Drop for Stage {
    fn drop(&mut self) { unsafe { cmsStageFree(self.0.as_ptr()) }; }
}

impl Drop for Description {
    fn drop(&mut self) { unsafe { cmsMLUfree(self.0.as_ptr()) }; }
}

impl Pipeline {
    fn append(&mut self, stage: Stage) -> Result<()> {
        let pointer = stage.0.as_ptr();
        // cmsAT_END transfers a non-null stage to this pipeline before it validates the channels.
        std::mem::forget(stage);
        if unsafe { cmsPipelineInsertStage(self.0.as_ptr(), 1, pointer) } == 0 {
            return Err("ICC pipeline stage failed");
        }
        Ok(())
    }
}

fn stage(pointer: *mut c_void) -> Result<Stage> {
    NonNull::new(pointer).map(Stage).ok_or("ICC pipeline stage allocation failed")
}

fn tone_stage(curve: &ToneCurve) -> Result<Stage> {
    let curves = [curve.0.as_ptr(); 3];
    stage(unsafe { cmsStageAllocToneCurves(null_mut(), 3, curves.as_ptr()) })
}

fn input_matrix(reference: &Profile) -> Result<[f64; 9]> {
    let mut columns = [[0.0; 3]; 3];
    for (column, tag) in columns.iter_mut().zip([b"rXYZ", b"gXYZ", b"bXYZ"]) {
        let value = unsafe { cmsReadTag(reference.0.as_ptr(), signature(tag)) }.cast::<Rgb>();
        if value.is_null() {
            return Err("Missing P3 reference matrix");
        }
        // The rXYZ, gXYZ and bXYZ tags are each returned as a cmsCIEXYZ.
        *column = unsafe { *value };
    }
    let [[rx, ry, rz], [gx, gy, gz], [bx, by, bz]] = columns;
    let determinant = rx * (gy * bz - gz * by) - gx * (ry * bz - rz * by) + bx * (ry * gz - rz * gy);
    if determinant.abs() <= 1e-9 {
        return Err("Singular P3 matrix");
    }
    // KWin folds the XYZ normalization into the leading LUT16 matrix.
    let scale = (65_535.0 / 32_768.0) / determinant;
    Ok([
        gy * bz - gz * by, bx * gz - gx * bz, gx * by - bx * gy,
        by * rz - ry * bz, rx * bz - bx * rz, bx * ry - rx * by,
        ry * gz - gy * rz, gx * rz - rx * gz, rx * gy - ry * gx,
    ].map(|entry| entry * scale))
}

unsafe extern "C" fn sample(input: *const u16, output: *mut u16, factory: *mut c_void) -> c_int {
    // Little CMS supplies the three input/output channels declared for this CLUT.
    let input = unsafe { *input.cast::<[u16; 3]>() };
    let factory = unsafe { &*factory.cast::<Factory>() };
    let mapped = factory.map(input.map(|channel| f64::from(channel) / 65_535.0));
    let mapped = mapped.map(|channel| (channel.clamp(0.0, 1.0) * 65_535.0).round() as u16);
    unsafe { output.cast::<[u16; 3]>().write(mapped) };
    1
}

fn transform_pipeline(reference: &Profile, factory: &Factory) -> Result<Pipeline> {
    let matrix = input_matrix(reference)?;
    let mut pipeline = NonNull::new(unsafe { cmsPipelineAlloc(null_mut(), 3, 3) })
        .map(Pipeline).ok_or("ICC pipeline allocation failed")?;
    let linear = NonNull::new(unsafe { cmsBuildGamma(null_mut(), 1.0) })
        .map(ToneCurve).ok_or("ICC linear curve allocation failed")?;
    let trc = unsafe { cmsReadTag(reference.0.as_ptr(), RED_TRC) };
    if trc.is_null() {
        return Err("Missing P3 reference curve");
    }
    let inverse = NonNull::new(unsafe { cmsReverseToneCurveEx(4096, trc) })
        .map(ToneCurve).ok_or("ICC inverse curve allocation failed")?;
    pipeline.append(stage(unsafe { cmsStageAllocMatrix(null_mut(), 3, 3, matrix.as_ptr(), null()) })?)?;
    pipeline.append(tone_stage(&inverse)?)?;
    let clut = stage(unsafe { cmsStageAllocCLut16bit(null_mut(), 65, 3, 3, null()) })?;
    let context = std::ptr::from_ref(factory).cast_mut().cast();
    if unsafe { cmsStageSampleCLut16bit(clut.0.as_ptr(), sample, context, 0) } == 0 {
        return Err("ICC gamut sampling failed");
    }
    pipeline.append(clut)?;
    pipeline.append(tone_stage(&linear)?)?;
    Ok(pipeline)
}

fn verify_icc(contents: &[u8]) -> Result<()> {
    let reopened = NonNull::new(unsafe { cmsOpenProfileFromMem(contents.as_ptr().cast(), contents.len() as u32) })
        .map(Profile).ok_or("Serialized ICC cannot be reopened")?;
    let profile = reopened.0.as_ptr();
    let mut signature_bytes = [0u8; 4];
    if unsafe { cmsReadRawTag(profile, BTOA1, signature_bytes.as_mut_ptr().cast(), 4) } != 4
        || &signature_bytes != b"mft2"
    {
        return Err("ICC requires the original KWin LUT16 path");
    }
    let pipeline = unsafe { cmsReadTag(profile, BTOA1) };
    if pipeline.is_null() || unsafe { cmsPipelineStageCount(pipeline) } != 4 {
        return Err("ICC shader stage count mismatch");
    }
    let mut current = unsafe { cmsPipelineGetPtrToFirstStage(pipeline) };
    for kind in [b"matf", b"cvst", b"clut", b"cvst"] {
        if current.is_null() || unsafe { cmsStageType(current) } != signature(kind) {
            return Err("ICC shader stage order mismatch");
        }
        current = unsafe { cmsStageNext(current) };
    }
    Ok(())
}

pub(super) fn icc(factory: &Factory) -> Result<Vec<u8>> {
    let parameters = [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
    let curve = NonNull::new(unsafe { cmsBuildParametricToneCurve(null_mut(), 4, parameters.as_ptr()) })
        .map(ToneCurve).ok_or("P3 reference curve allocation failed")?;
    let reference = Profile::rgb(&DISPLAY_P3, &curve)?;
    let output = NonNull::new(unsafe { cmsCreateProfilePlaceholder(null_mut()) })
        .map(Profile).ok_or("ICC allocation failed")?;
    let profile = output.0.as_ptr();
    unsafe {
        cmsSetProfileVersion(profile, 2.4);
        cmsSetDeviceClass(profile, signature(b"mntr"));
        cmsSetColorSpace(profile, signature(b"RGB "));
        cmsSetPCS(profile, signature(b"XYZ "));
        cmsSetHeaderRenderingIntent(profile, RELATIVE_COLORIMETRIC);
    }
    for tag in [b"wtpt", b"chad", b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC"] {
        let tag = signature(tag);
        let contents = unsafe { cmsReadTag(reference.0.as_ptr(), tag) };
        if contents.is_null() || unsafe { cmsWriteTag(profile, tag, contents) } == 0 {
            return Err("ICC reference tag failed");
        }
    }
    let pipeline = transform_pipeline(&reference, factory)?;
    for tag in [BTOA1, BTOA0] {
        if unsafe { cmsWriteTag(profile, tag, pipeline.0.as_ptr()) } == 0 {
            return Err("ICC transform tag failed");
        }
    }
    let description = NonNull::new(unsafe { cmsMLUalloc(null_mut(), 1) })
        .map(Description).ok_or("ICC description allocation failed")?;
    let text = c"O82 OEM P3 mapping (nominal, not optically calibrated)";
    if unsafe { cmsMLUsetASCII(description.0.as_ptr(), c"en".as_ptr(), c"US".as_ptr(), text.as_ptr()) } == 0
        || unsafe { cmsWriteTag(profile, signature(b"desc"), description.0.as_ptr()) } == 0
    {
        return Err("ICC description failed");
    }
    let mut size = 0;
    if unsafe { cmsSaveProfileToMem(profile, null_mut(), &mut size) } == 0
        || size == 0 || size > 8 * 1024 * 1024
    {
        return Err("ICC serialization length failed");
    }
    let mut contents = vec![0u8; size as usize];
    if unsafe { cmsSaveProfileToMem(profile, contents.as_mut_ptr().cast(), &mut size) } == 0
        || size as usize != contents.len()
    {
        return Err("ICC serialization failed");
    }
    verify_icc(&contents)?;
    Ok(contents)
}
