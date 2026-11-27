use crate::types::{CoreError, Result};
use crate::vectors::DIMENSIONS;
use ort::{session::Session, value::Tensor};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use tokenizers::Tokenizer;

pub const MODEL_ID: &str = "bge-small-en-v1.5@5c38ec7c405ec4b44b94cc5a9bb96e735b38267a";
const MODEL_SHA256: &str = "828e1496d7fabb79cfa4dcd84fa38625c0d3d21da474a00f08db0f559940cf35";
const TOKENIZER_BLOB: &str = "688882a79f44442ddc1f60d70334a7ff5df0fb47";
const QUERY_PREFIX: &str = "Represent this sentence for searching relevant passages: ";
const MAX_BATCH: usize = 16;

pub struct EmbeddingModel {
    session: Session,
    pub tokenizer: Tokenizer,
}

impl EmbeddingModel {
    pub fn open(directory: &Path, runtime: &Path) -> Result<Self> {
        let model = checked_file(&directory.join("model.onnx"), 133_093_490)?;
        if format!("{:x}", Sha256::digest(&model)) != MODEL_SHA256 {
            return Err(CoreError::ModelIntegrity);
        }
        let tokenizer_json = checked_file(&directory.join("tokenizer.json"), 711_396)?;
        let mut digest = Sha1::new();
        digest.update(format!("blob {}\0", tokenizer_json.len()));
        digest.update(&tokenizer_json);
        if format!("{:x}", digest.finalize()) != TOKENIZER_BLOB {
            return Err(CoreError::ModelIntegrity);
        }
        let mut tokenizer =
            Tokenizer::from_bytes(tokenizer_json).map_err(|_| CoreError::ModelIntegrity)?;
        tokenizer.with_padding(None);
        tokenizer
            .with_truncation(None)
            .map_err(|_| CoreError::ModelIntegrity)?;
        if !runtime.is_absolute() || !runtime.is_file() {
            return Err(CoreError::ModelUnavailable);
        }
        let session = std::panic::catch_unwind(|| {
            ort::init_from(runtime.display()).commit()?;
            Session::builder()?
                .with_intra_threads(2)?
                .commit_from_memory(&model)
        })
        .map_err(|_| CoreError::ModelUnavailable)?
        .map_err(|_| CoreError::ModelUnavailable)?;
        if !session
            .outputs
            .iter()
            .any(|output| output.name == "last_hidden_state")
            || session.inputs.len() != 3
            || !["input_ids", "attention_mask", "token_type_ids"]
                .iter()
                .all(|name| session.inputs.iter().any(|input| input.name == *name))
        {
            return Err(CoreError::ModelIntegrity);
        }
        Ok(Self { session, tokenizer })
    }

    pub fn embed_query(&self, text: &str) -> Result<Vec<f32>> {
        let query = format!("{QUERY_PREFIX}{text}");
        self.embed(&[&query])?
            .pop()
            .ok_or(CoreError::ModelUnavailable)
    }

    pub fn embed(&self, texts: &[&str]) -> Result<Vec<Vec<f32>>> {
        if texts.is_empty() || texts.len() > MAX_BATCH {
            return Err(CoreError::InvalidInput);
        }
        let encodings = texts
            .iter()
            .map(|text| self.tokenizer.encode(*text, true))
            .collect::<tokenizers::Result<Vec<_>>>()
            .map_err(|_| CoreError::InvalidInput)?;
        let length = encodings.iter().map(|row| row.len()).max().unwrap_or(0);
        if !(1..=512).contains(&length) {
            return Err(CoreError::InvalidInput);
        }
        let mut ids = vec![0i64; texts.len() * length];
        let mut masks = ids.clone();
        let mut types = ids.clone();
        for (batch, row) in encodings.iter().enumerate() {
            for (position, id) in row.get_ids().iter().enumerate() {
                let index = batch * length + position;
                ids[index] = i64::from(*id);
                masks[index] = i64::from(row.get_attention_mask()[position]);
                types[index] = i64::from(row.get_type_ids()[position]);
            }
        }
        let shape = [texts.len(), length];
        let run = || -> ort::Result<Vec<Vec<f32>>> {
            let outputs = self.session.run(ort::inputs![
                "input_ids" => Tensor::from_array((shape, ids.into_boxed_slice()))?,
                "attention_mask" => Tensor::from_array((shape, masks.into_boxed_slice()))?,
                "token_type_ids" => Tensor::from_array((shape, types.into_boxed_slice()))?,
            ]?)?;
            let (dimensions, values) =
                outputs["last_hidden_state"].try_extract_raw_tensor::<f32>()?;
            if dimensions != [texts.len() as i64, length as i64, DIMENSIONS as i64] {
                return Err(ort::Error::new("Unexpected model output dimensions"));
            }
            Ok(values
                .chunks_exact(length * DIMENSIONS)
                .map(|row| row[..DIMENSIONS].to_vec())
                .collect())
        };
        let mut vectors = run().map_err(|_| CoreError::ModelUnavailable)?;
        for vector in &mut vectors {
            normalize_vector(vector)?;
        }
        Ok(vectors)
    }
}

fn normalize_vector(values: &mut [f32]) -> Result<()> {
    let norm = values
        .iter()
        .map(|value| f64::from(*value).powi(2))
        .sum::<f64>()
        .sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return Err(CoreError::ModelIntegrity);
    }
    for value in values {
        *value = (f64::from(*value) / norm) as f32;
    }
    Ok(())
}

fn checked_file(path: &Path, expected_size: u64) -> Result<Vec<u8>> {
    let file = File::open(path).map_err(|_| CoreError::ModelUnavailable)?;
    let metadata = file.metadata().map_err(|_| CoreError::ModelUnavailable)?;
    if !metadata.is_file() || metadata.len() != expected_size {
        return Err(CoreError::ModelIntegrity);
    }
    let mut bytes = Vec::with_capacity(expected_size as usize);
    file.take(expected_size + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| CoreError::ModelUnavailable)?;
    if bytes.len() as u64 != expected_size {
        return Err(CoreError::ModelIntegrity);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_bad_model_assets_fail_safely() {
        let root = std::env::temp_dir().join(format!("mnemo-model-{}", uuid::Uuid::new_v4()));
        let runtime = root.join("libonnxruntime.dylib");
        assert!(matches!(
            EmbeddingModel::open(&root, &runtime),
            Err(CoreError::ModelUnavailable)
        ));
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("model.onnx"), b"invalid model").unwrap();
        let result = EmbeddingModel::open(&root, &runtime);
        std::fs::remove_dir_all(root).unwrap();
        assert!(matches!(result, Err(CoreError::ModelIntegrity)));
        let mut vector = vec![0.0; DIMENSIONS];
        vector[0] = 3.0;
        vector[1] = 4.0;
        normalize_vector(&mut vector).unwrap();
        assert_eq!(&vector[..2], &[0.6, 0.8]);
    }
}
