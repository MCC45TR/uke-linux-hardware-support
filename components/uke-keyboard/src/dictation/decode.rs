use std::fs;
use std::path::Path;

use candle_core::{Device, IndexOp, Tensor};
use candle_transformers::models::whisper::{self, Config, quantized_model::Whisper};
use candle_transformers::quantized_var_builder::VarBuilder;
use tokenizers::Tokenizer;

use crate::mel;

pub(crate) const SAMPLE_RATE: usize = whisper::SAMPLE_RATE;
pub(crate) const MAX_SAMPLES: usize = SAMPLE_RATE * 20;
pub(crate) type Error = Box<dyn std::error::Error + Send + Sync>;

pub(crate) fn transcribe(
    directory: &Path,
    language: &str,
    samples: &[i16],
) -> Result<Option<String>, Error> {
    if samples.len() > MAX_SAMPLES {
        return Err("dictation recording is too long".into());
    }
    let Some(gain) = mel::speech_gain(samples) else {
        return Ok(None);
    };
    let device = Device::Cpu;
    let config: Config = serde_json::from_reader(fs::File::open(directory.join("config.json"))?)?;
    if config.num_mel_bins != 80 || config.max_source_positions != 1500 {
        return Err("unexpected dictation model configuration".into());
    }
    let tokenizer = Tokenizer::from_file(directory.join("tokenizer.json"))?;
    let model = match language.split(['_', '-', '@']).next() {
        Some("tr") => "model-tr.gguf",
        _ => "model.gguf",
    };
    let weights = VarBuilder::from_gguf(directory.join(model), &device)?;
    let mut model = Whisper::load(&weights, config.clone())?;
    let filter_bytes = fs::read(directory.join("melfilters.bytes"))?;
    if filter_bytes.len() != config.num_mel_bins * mel::BINS * 4 {
        return Err("unexpected dictation mel filters".into());
    }
    let filters: Vec<f32> = filter_bytes
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes(bytes.try_into().expect("complete filter coefficient")))
        .collect();
    // Keep 1.2 seconds of trailing context and a window of at least 6.5 seconds.
    let frames = (samples.len().div_ceil(whisper::HOP_LENGTH) + 120)
        .max(650)
        .min(config.max_source_positions * 2);
    let features = mel::log_spectrogram(samples, gain, &filters, frames);
    let mel = Tensor::from_vec(features, (1, config.num_mel_bins, frames), &device)?;
    let encoded = model.encoder.forward(&mel, true)?;
    decode(
        &mut model,
        &tokenizer,
        &config,
        &encoded,
        language,
        samples.len(),
    )
}

fn decode(
    model: &mut Whisper,
    tokenizer: &Tokenizer,
    config: &Config,
    encoded: &Tensor,
    language: &str,
    samples: usize,
) -> Result<Option<String>, Error> {
    let token = |name: &str| {
        tokenizer
            .token_to_id(name)
            .ok_or("dictation tokenizer token missing")
    };
    let start = token(whisper::SOT_TOKEN)?;
    let end = token(whisper::EOT_TOKEN)?;
    let raw_language = language.split(['_', '-', '@']).next().unwrap_or_default();
    let language = match tokenizer.token_to_id(&format!("<|{raw_language}|>")) {
        Some(id) if language_code(raw_language) => id,
        _ => detect_language(model, tokenizer, encoded, start)?,
    };
    let mut tokens = vec![
        start,
        language,
        token(whisper::TRANSCRIBE_TOKEN)?,
        token(whisper::NO_TIMESTAMPS_TOKEN)?,
    ];
    let prompt_len = tokens.len();
    let mut allowed = vec![true; end as usize + 1];
    for &id in &config.suppress_tokens {
        if let Some(choice) = allowed.get_mut(id as usize) {
            *choice = false;
        }
    }
    allowed[end as usize] = true;
    let no_speech = whisper::NO_SPEECH_TOKENS
        .iter()
        .find_map(|name| tokenizer.token_to_id(name));
    let limit = (samples.div_ceil(SAMPLE_RATE) * 9 + 16)
        .min(config.max_target_positions.saturating_sub(prompt_len))
        .min(160);
    let mut silence_probability = 0.0;
    let mut sum_log_probability = 0.0;
    for step in 0..limit {
        let ids = Tensor::new(tokens.as_slice(), encoded.device())?.unsqueeze(0)?;
        let state = model.decoder.forward(&ids, encoded, step == 0)?;
        if step == 0
            && let Some(no_speech) = no_speech
        {
            let first = model
                .decoder
                .final_linear(&state.i((.., ..1))?)?
                .i((0, 0))?;
            let values = first.broadcast_sub(&first.max_keepdim(0)?)?.exp()?;
            let probabilities = values.broadcast_div(&values.sum_keepdim(0)?)?;
            silence_probability = probabilities.i(no_speech as usize)?.to_scalar::<f32>()?;
        }
        let last = model
            .decoder
            .final_linear(&state.i((.., tokens.len() - 1..))?)?
            .i((0, 0))?;
        let logits = last.to_vec1::<f32>()?;
        let (id, value) = logits
            .iter()
            .copied()
            .zip(allowed.iter().copied())
            .enumerate()
            .filter(|(_, (value, enabled))| *enabled && value.is_finite())
            .map(|(id, (value, _))| (id, value))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .ok_or("no valid dictation token")?;
        if id as u32 == end {
            break;
        }
        let mass: f32 = logits
            .iter()
            .zip(&allowed)
            .filter(|(logit, enabled)| **enabled && logit.is_finite())
            .map(|(logit, _)| (logit - value).exp())
            .sum();
        sum_log_probability -= mass.ln();
        tokens.push(id as u32);
        if let Some(repeated) = repeated_tail(&tokens[prompt_len..]) {
            tokens.truncate(tokens.len() - repeated * 2);
            break;
        }
    }
    let spoken = &tokens[prompt_len..];
    if spoken.is_empty()
        || (silence_probability > 0.6 && sum_log_probability / (spoken.len() as f32) < -1.0)
    {
        return Ok(None);
    }
    let text = tokenizer.decode(spoken, true)?;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok((!text.is_empty() && text.len() <= 4096).then_some(text))
}

fn language_code(code: &str) -> bool {
    (2..=3).contains(&code.len()) && code.bytes().all(|c| c.is_ascii_lowercase())
}

fn detect_language(
    model: &mut Whisper,
    tokenizer: &Tokenizer,
    encoded: &Tensor,
    start: u32,
) -> Result<u32, Error> {
    let input = Tensor::new(&[start], encoded.device())?.unsqueeze(0)?;
    let decoded = model.decoder.forward(&input, encoded, true)?;
    let logits = model
        .decoder
        .final_linear(&decoded)?
        .i((0, 0))?
        .to_vec1::<f32>()?;
    tokenizer
        .get_vocab(true)
        .into_iter()
        .filter(|(name, _)| {
            name.strip_prefix("<|")
                .and_then(|name| name.strip_suffix("|>"))
                .is_some_and(language_code)
        })
        .filter_map(|(_, id)| logits.get(id as usize).map(|&score| (id, score)))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
        .ok_or_else(|| "no language token found".into())
}

fn repeated_tail(tokens: &[u32]) -> Option<usize> {
    let end = tokens.len();
    (4..=(end / 3).min(48)).find(|&size| {
        let last = &tokens[end - size..];
        last == &tokens[end - size * 2..end - size]
            && last == &tokens[end - size * 3..end - size * 2]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_tail_preserves_the_first_phrase_and_ordinary_repetitions() {
        assert_eq!(repeated_tail(&[1, 2, 1, 2]), None);
        assert_eq!(repeated_tail(&[1, 2, 3, 4, 1, 2, 3, 4]), None);
        assert_eq!(
            repeated_tail(&[8, 9, 1, 2, 3, 4, 1, 2, 3, 4, 1, 2, 3, 4]),
            Some(4)
        );
    }
}
