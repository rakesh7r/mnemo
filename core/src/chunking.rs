use crate::types::{CoreError, Result};
use tokenizers::Tokenizer;

const TOKEN_LIMIT: usize = 384;
const OVERLAP: usize = 64;

#[derive(Debug)]
pub struct Chunk<'a> {
    pub start_offset: usize,
    pub end_offset: usize,
    pub text: &'a str,
}

pub fn tokenizer_chunks<'a>(text: &'a str, tokenizer: &Tokenizer) -> Result<Vec<Chunk<'a>>> {
    if text.trim().is_empty() {
        return Ok(Vec::new());
    }
    let encoding = tokenizer
        .encode(text, false)
        .map_err(|_| CoreError::InvalidInput)?;
    let offsets = encoding.get_offsets();
    if offsets.is_empty() {
        return Ok(vec![chunk(text, 0, text.len())]);
    }

    let mut chunks = Vec::new();
    let mut first = 0;
    let mut start = 0;
    let mut scalar_offset = 0;
    let mut previous_start = 0;
    while first < offsets.len() {
        let upper = (first + TOKEN_LIMIT).min(offsets.len());
        let mut last = paragraph_boundary(text, offsets, first, upper);
        let end = loop {
            let end = if last == offsets.len() {
                text.len()
            } else {
                offsets[last - 1].1
            };
            let slice = text.get(start..end).ok_or(CoreError::InvalidInput)?;
            if !slice.is_empty()
                && tokenizer
                    .encode(slice, false)
                    .map_err(|_| CoreError::InvalidInput)?
                    .len()
                    <= TOKEN_LIMIT
            {
                break end;
            }
            last -= 1;
            if last <= first {
                return Err(CoreError::InvalidInput);
            }
        };

        scalar_offset += text[previous_start..start].chars().count();
        chunks.push(Chunk {
            start_offset: scalar_offset,
            end_offset: scalar_offset + text[start..end].chars().count(),
            text: &text[start..end],
        });
        if last == offsets.len() {
            break;
        }
        previous_start = start;
        first = (first + 1).max(last.saturating_sub(OVERLAP));
        start = offsets[first].0;
        if !text.is_char_boundary(start) || start < previous_start {
            return Err(CoreError::InvalidInput);
        }
    }
    Ok(chunks)
}

fn paragraph_boundary(text: &str, offsets: &[(usize, usize)], first: usize, upper: usize) -> usize {
    if upper == offsets.len() {
        return upper;
    }
    let earliest = first + TOKEN_LIMIT * 3 / 4;
    (earliest..=upper)
        .rev()
        .find(|&index| {
            text.get(offsets[index - 1].1..offsets[index].0)
                .is_some_and(|gap| gap.contains("\n\n") || gap.contains("\r\n\r\n"))
        })
        .unwrap_or(upper)
}

fn chunk(text: &str, start: usize, end: usize) -> Chunk<'_> {
    Chunk {
        start_offset: text[..start].chars().count(),
        end_offset: text[..end].chars().count(),
        text: &text[start..end],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokenizers::{models::wordpiece::WordPiece, pre_tokenizers::bert::BertPreTokenizer};

    #[test]
    fn token_chunks_bound_long_unicode_and_code_and_resolve_offsets() {
        let mut tokenizer = Tokenizer::new(
            WordPiece::builder()
                .vocab([("[UNK]".to_owned(), 0)])
                .build()
                .unwrap(),
        );
        tokenizer.with_pre_tokenizer(Some(BertPreTokenizer));
        assert!(tokenizer_chunks(" \n", &tokenizer).unwrap().is_empty());
        let text = "résumé 🦀 fn main() { println!(\"世界\"); }\n\n".repeat(160);
        let chunks = tokenizer_chunks(&text, &tokenizer).unwrap();
        assert!(chunks.len() > 2);
        for part in &chunks {
            assert!(tokenizer.encode(part.text, false).unwrap().len() <= TOKEN_LIMIT);
            let original: String = text
                .chars()
                .skip(part.start_offset)
                .take(part.end_offset - part.start_offset)
                .collect();
            assert_eq!(part.text, original);
        }
        assert_eq!(chunks[0].start_offset, 0);
        assert_eq!(chunks.last().unwrap().end_offset, text.chars().count());
        assert!(chunks
            .windows(2)
            .all(|pair| pair[0].end_offset > pair[1].start_offset));
    }
}
