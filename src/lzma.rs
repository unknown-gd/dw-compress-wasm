use lzma_rust2::{LzmaOptions, LzmaReader, LzmaWriter};
use std::io::{self, Read, Write};

pub fn encode(input: &[u8], level: u32, dictionary_size: u32) -> io::Result<Vec<u8>> {
    let mut options = LzmaOptions::with_preset(level);
    // A dictionary larger than the input only costs memory.
    options.dict_size = dictionary_size.min((input.len() as u32).max(4096));
    let mut writer = LzmaWriter::new_use_header(Vec::new(), &options, Some(input.len() as u64))?;
    writer.write_all(input)?;
    writer.finish()
}

pub fn decode(input: &[u8], limit: usize) -> io::Result<Vec<u8>> {
    // The reader's memory limit is in KiB and bounds the header's dictionary size.
    let memory = (limit >> 10).clamp(64, u32::MAX as usize) as u32;
    let reader = LzmaReader::new_mem_limit(input, memory, None)?;
    let mut output = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut output)?;
    if output.len() > limit {
        return Err(io::Error::other("decoded output exceeds the limit"));
    }
    Ok(output)
}
