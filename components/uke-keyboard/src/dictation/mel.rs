use std::array;
use std::f32::consts::TAU;

use candle_transformers::models::whisper::{HOP_LENGTH, N_FFT, SAMPLE_RATE};
use rustfft::{FftPlanner, num_complex::Complex};

pub(super) const BINS: usize = N_FFT / 2 + 1;

pub(super) fn speech_gain(samples: &[i16]) -> Option<f32> {
    const FRAME: usize = SAMPLE_RATE / 50;
    const MIN_POWER: f64 = 35.0 * 35.0;
    let mut speech_frames = 0;
    let mut peak_power = 0.0_f64;
    for frame in samples.chunks_exact(FRAME) {
        let (sum, squares) = frame.iter().fold((0.0, 0.0), |(sum, squares), &sample| {
            let value = f64::from(sample);
            (sum + value, squares + value * value)
        });
        let power = squares / FRAME as f64 - (sum / FRAME as f64).powi(2);
        if power >= MIN_POWER {
            speech_frames += 1;
            peak_power = peak_power.max(power);
        }
    }
    if speech_frames < 6 {
        return None;
    }
    // Raise the level of quiet speech by at most 24 dB.
    let gain = (4096.0 / peak_power.sqrt()).clamp(1.0, 16.0);
    Some(gain as f32 / 32768.0)
}

pub(super) fn log_spectrogram(
    samples: &[i16],
    gain: f32,
    filters: &[f32],
    frames: usize,
) -> Vec<f32> {
    let fft = FftPlanner::new().plan_fft_forward(N_FFT);
    let mut scratch = vec![Complex::default(); fft.get_inplace_scratch_len()];
    let mut fft_input = [Complex::default(); N_FFT];
    let hann: [f32; N_FFT] =
        array::from_fn(|index| 0.5 - 0.5 * (TAU * index as f32 / N_FFT as f32).cos());
    let mut power = [0.0; BINS];
    let mut features = vec![-10.0; (filters.len() / BINS) * frames];
    for frame in 0..frames {
        let center = frame * HOP_LENGTH;
        if center >= samples.len() + N_FFT / 2 {
            break;
        }
        for (index, (sample, window)) in fft_input.iter_mut().zip(hann.iter()).enumerate() {
            // The centered transform reflects the leading samples and sees silence after the recording.
            let offset = (center + index).abs_diff(N_FFT / 2);
            let value = samples.get(offset).copied().unwrap_or(0);
            *sample = Complex::new((f32::from(value) * gain).clamp(-1.0, 1.0) * window, 0.0);
        }
        fft.process_with_scratch(&mut fft_input, &mut scratch);
        for (magnitude, bin) in power.iter_mut().zip(fft_input.iter()) {
            *magnitude = bin.norm_sqr();
        }
        for (mel, weights) in features
            .chunks_exact_mut(frames)
            .zip(filters.chunks_exact(BINS))
        {
            let energy: f32 = weights.iter().zip(power.iter()).map(|(&w, &p)| w * p).sum();
            mel[frame] = energy.max(1e-10).log10();
        }
    }
    let floor = features.iter().copied().fold(-10.0_f32, f32::max) - 8.0;
    features.iter_mut().for_each(|value| {
        *value = (value.max(floor) + 4.0) / 4.0;
    });
    features
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn admits_quiet_audio_and_rejects_silence_and_constant_offsets() {
        assert_eq!(speech_gain(&[0; SAMPLE_RATE]), None);
        assert_eq!(speech_gain(&[250; SAMPLE_RATE]), None);
        let samples: [i16; SAMPLE_RATE] = array::from_fn(|index| {
            (TAU * 440.0 * index as f32 / SAMPLE_RATE as f32)
                .sin()
                .mul_add(80.0, 150.0) as i16
        });
        assert_eq!(speech_gain(&samples), Some(16.0 / 32768.0));
        assert_eq!(speech_gain(&samples[..100]), None);
    }

    #[test]
    fn symmetric_real_signal_uses_only_the_positive_frequency_energy() {
        let samples: [i16; N_FFT] = array::from_fn(|index| {
            (TAU * 10.0 * index as f32 / N_FFT as f32)
                .cos()
                .mul_add(16384.0, 0.0) as i16
        });
        let mut weights = [0.0; BINS];
        weights[10] = 1.0;
        let features = log_spectrogram(&samples, 1.0 / 32768.0, &weights, 6);
        let expected = (2500.0_f32.log10() + 4.0) / 4.0;
        assert!((features[0] - expected).abs() < 1e-4);
        assert!((features[5] - (expected - 2.0)).abs() < 1e-4);
    }
}
