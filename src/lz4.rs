use lz4_flex::block::{decompress_into, DecompressError};

// Raw blocks have no output length. Grow only when the decoder reports the
// size of an actual sequence, including for blocks with a HolyLib size prefix.
pub fn decode(input: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if input.is_empty() {
        return Ok(Vec::new());
    }
    let mut buffer = vec![0; input.len().min(limit)];
    loop {
        match decompress_into(input, &mut buffer) {
            Ok(size) => {
                buffer.truncate(size);
                return Ok(buffer);
            }
            Err(DecompressError::OutputTooSmall { expected, .. }) if expected <= limit => {
                buffer.resize(expected.max(buffer.len().saturating_mul(2)).min(limit), 0);
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}
