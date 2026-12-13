use std::fs::OpenOptions;
use std::io::{BufWriter, Write};
use std::path::Path;

use candle_core::Device;
use candle_core::quantized::{GgmlDType, QTensor, gguf_file};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [input, output] = arguments.as_slice() else {
        return Err("expected INPUT_SAFETENSORS OUTPUT_GGUF".into());
    };
    let weights = candle_core::safetensors::load(Path::new(input), &Device::Cpu)?;
    let mut weights: Vec<_> = weights.into_iter().collect();
    weights.sort_by(|(left, _), (right, _)| left.cmp(right));
    let mut quantized = Vec::with_capacity(weights.len());
    for (name, tensor) in weights {
        let dtype = match tensor.dims() {
            [_, width] if width.is_multiple_of(32) => GgmlDType::Q8_0,
            _ => GgmlDType::F32,
        };
        quantized.push((name, QTensor::quantize(&tensor, dtype)?));
    }
    let tensors: Vec<_> = quantized
        .iter()
        .map(|(name, tensor)| (name.as_str(), tensor))
        .collect();
    let metadata = gguf_file::Value::String("whisper".into());
    let mut file = BufWriter::new(
        OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(output)?,
    );
    gguf_file::write(&mut file, &[("general.architecture", &metadata)], &tensors)?;
    file.flush()?;
    Ok(())
}
