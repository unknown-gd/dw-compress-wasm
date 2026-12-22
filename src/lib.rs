mod lz4;
mod lzma;
mod lzw;
use std::cell::RefCell;
use zlib_rs::{Deflate, DeflateConfig, DeflateFlush, Strategy};

// Default cap on decoded output (256 MiB), overridden by `set_limit`.
const DEFAULT_LIMIT: usize = 1 << 28;

struct Job {
    input: Vec<u8>,
    output: Vec<u8>,
    consumed: usize,
    limit: usize,
}

impl Default for Job {
    fn default() -> Self {
        Job {
            input: Vec::new(),
            output: Vec::new(),
            consumed: 0,
            limit: DEFAULT_LIMIT,
        }
    }
}

thread_local! { static JOB: RefCell<Job> = RefCell::default(); }

#[no_mangle]
pub extern "C" fn prepare(size: usize) -> *mut u8 {
    JOB.with_borrow_mut(|job| {
        job.input.resize(size, 0);
        job.input.as_mut_ptr()
    })
}

fn encode(input: &[u8], dictionary: &[u8], level: u32, strategy: u32) -> Result<Vec<u8>, String> {
    let strategy = match strategy {
        0 => Strategy::Default,
        1 => Strategy::Fixed,
        2 => Strategy::Filtered,
        3 => Strategy::HuffmanOnly,
        4 => Strategy::Rle,
        _ => return Err("invalid DEFLATE strategy".into()),
    };
    let config = DeflateConfig {
        level: level as i32,
        strategy,
        window_bits: -15,
        ..Default::default()
    };
    let mut encoder = Deflate::new_with_config(config);
    if !dictionary.is_empty() {
        encoder.set_dictionary(dictionary).map_err(|e| e.as_str())?;
    }
    let mut output = vec![0; zlib_rs::compress_bound(input.len())];
    let status = encoder
        .compress(input, &mut output, DeflateFlush::Finish)
        .map_err(|e| e.as_str())?;
    if status != zlib_rs::Status::StreamEnd {
        return Err("DEFLATE encoding failed".into());
    }
    output.truncate(encoder.total_out() as usize);
    Ok(output)
}

fn decode(
    input: &[u8],
    dictionary: &[u8],
    limit: usize,
    consumed: &mut usize,
) -> Result<Vec<u8>, String> {
    let mut decoder = zlib_rs::Inflate::new(false, 15);
    if !dictionary.is_empty() {
        decoder.set_dictionary(dictionary).map_err(|e| e.as_str())?;
    }
    let mut output = Vec::new();
    loop {
        let start = output.len();
        if start >= limit {
            return Err("decoded output exceeds the limit".into());
        }
        output.resize(start + 32768.min(limit - start), 0);
        let before = decoder.total_in() as usize;
        let status = decoder
            .decompress(
                &input[before..],
                &mut output[start..],
                zlib_rs::InflateFlush::NoFlush,
            )
            .map_err(|e| e.as_str())?;
        *consumed = decoder.total_in() as usize;
        output.truncate(decoder.total_out() as usize);
        if status == zlib_rs::Status::StreamEnd {
            return Ok(output);
        }
        if *consumed == before && output.len() == start {
            return Err("truncated DEFLATE stream".into());
        }
    }
}

// Sets the cap on decoded output for following jobs. Applies to inflate,
// LZ4, LZMA and LZW decoding; LZ4 decoding also takes `level` as its own cap.
#[no_mangle]
pub extern "C" fn set_limit(limit: usize) {
    JOB.with_borrow_mut(|job| job.limit = limit);
}

// Operations: 0 deflate, 1 inflate, 2 lz4 encode, 3 lz4 decode, 4 lzma encode,
// 5 lzma decode, 6 lzw encode, 7 lzw decode. `extra` is the bytes after
// `input_len` (dictionary or LZW format). `level` is the compression level,
// except for LZ4 decode where it is the output size limit; `strategy` is the
// DEFLATE strategy, or the LZMA dictionary size.
#[no_mangle]
pub extern "C" fn process(operation: u32, input_len: usize, level: u32, strategy: u32) -> i32 {
    JOB.with_borrow_mut(|job| {
        if input_len > job.input.len() {
            job.output = b"input length exceeds prepared buffer".to_vec();
            return -1;
        }
        let (input, extra) = job.input.split_at(input_len);
        let limit = job.limit;
        job.consumed = 0;
        let result = match operation {
            0 if level > 9 => Err("invalid DEFLATE level".into()),
            0 => encode(input, extra, level, strategy),
            1 => decode(input, extra, limit, &mut job.consumed),
            2 if input.is_empty() => Ok(vec![0]),
            2 => oxiarc_lz4::block::compress_block_with_accel(
                input,
                level.min(i32::MAX as u32) as i32,
            )
            .map_err(|e| e.to_string()),
            3 => lz4::decode(input, (level as usize).min(limit)),
            4 if level > 9 => Err("invalid LZMA level".into()),
            4 if !(4096..=0x30000000).contains(&strategy) => {
                Err("invalid LZMA dictionary size".into())
            }
            4 => lzma::encode(input, level, strategy).map_err(|e| e.to_string()),
            5 => lzma::decode(input, limit).map_err(|e| e.to_string()),
            6 => lzw::encode(input, extra),
            7 => lzw::decode(input, extra, limit),
            _ => Err("unknown compression operation".into()),
        };
        match result {
            Ok(output) => {
                job.output = output;
                0
            }
            Err(error) => {
                job.output = error.into_bytes();
                -1
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn output_ptr() -> *const u8 {
    JOB.with_borrow(|job| job.output.as_ptr())
}

#[no_mangle]
pub extern "C" fn output_len() -> usize {
    JOB.with_borrow(|job| job.output.len())
}

#[no_mangle]
pub extern "C" fn consumed() -> usize {
    JOB.with_borrow(|job| job.consumed)
}
