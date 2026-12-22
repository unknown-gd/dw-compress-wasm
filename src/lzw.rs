use std::collections::HashMap;

struct Format<'a> {
    literals: usize,
    clear: Option<usize>,
    end: Option<usize>,
    first: usize,
    width: usize,
    max_width: usize,
    early: usize,
    reset: bool,
    msb: bool,
    alphabet: &'a [u8],
    symbol_bits: usize,
    pad: Option<u8>,
}

impl<'a> Format<'a> {
    fn parse(extra: &'a [u8]) -> Result<Self, String> {
        let [literal_bits, max_width, flags, pad, alphabet @ ..] = extra else {
            return Err("missing LZW options".into());
        };

        if !(1..=8).contains(literal_bits) || !(2..=16).contains(max_width) {
            return Err("invalid LZW code width".into());
        }

        if !alphabet.is_empty()
            && (!(2..=256).contains(&alphabet.len()) || !alphabet.len().is_power_of_two())
        {
            return Err("invalid LZW alphabet".into());
        }

        let literals = 1 << literal_bits;
        let clear = (flags & 1 != 0).then_some(literals);
        let end = (flags & 2 != 0).then_some(literals + usize::from(clear.is_some()));
        let first = literals + usize::from(clear.is_some()) + usize::from(end.is_some());
        let early = usize::from(flags & 4 != 0);
        let width = ((first + early).ilog2() + 1).max(*literal_bits as u32 + 1) as usize;

        if width > *max_width as usize {
            return Err("invalid maximum LZW width".into());
        }

        let symbol_bits = if alphabet.is_empty() {
            8
        } else {
            alphabet.len().ilog2() as usize
        };

        Ok(Self {
            literals,
            clear,
            end,
            first,
            width,
            max_width: *max_width as usize,
            early,
            reset: flags & 8 != 0,
            msb: flags & 16 != 0,
            alphabet,
            symbol_bits,
            pad: (flags & 32 != 0).then_some(*pad),
        })
    }

    fn emit(
        &self,
        out: &mut Vec<u8>,
        buffer: &mut u32,
        bits: &mut usize,
        code: usize,
        width: usize,
    ) {
        if self.msb {
            *buffer = (*buffer << width) | code as u32;
        } else {
            *buffer |= (code as u32) << *bits;
        }
        *bits += width;
        let mask = (1 << self.symbol_bits) - 1;
        while *bits >= self.symbol_bits {
            *bits -= self.symbol_bits;
            let symbol = if self.msb {
                *buffer >> *bits
            } else {
                let s = *buffer;
                *buffer >>= self.symbol_bits;
                s
            };
            let value = (symbol & mask) as u8;
            out.push(if self.alphabet.is_empty() {
                value
            } else {
                self.alphabet[value as usize]
            });
        }
    }
}

pub fn encode(input: &[u8], extra: &[u8]) -> Result<Vec<u8>, String> {
    let f = Format::parse(extra)?;
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0, 0);
    let mut width = f.width;
    let mut dict = HashMap::new();
    let mut next = f.first;
    let limit = (1 << f.max_width) - usize::from(f.reset && f.clear.is_some());
    let mut pending_reset = false;
    if let Some(clear) = f.clear {
        f.emit(&mut out, &mut buffer, &mut bits, clear, width);
    }
    let mut prefix = None;
    for &byte in input {
        if byte as usize >= f.literals {
            return Err("byte does not fit into options.literal_bits".into());
        }
        if let Some(code) = prefix {
            if let Some(&entry) = dict.get(&(code, byte)) {
                prefix = Some(entry);
                continue;
            }
            f.emit(&mut out, &mut buffer, &mut bits, code, width);
            if pending_reset {
                width = f.width;
                pending_reset = false;
            }
            if next < limit {
                dict.insert((code, byte), next);
                next += 1;
                if width < f.max_width && next - 1 + f.early >= 1 << width {
                    width += 1;
                }
                if next == limit && f.reset {
                    dict.clear();
                    next = f.first;
                    if let Some(clear) = f.clear {
                        f.emit(&mut out, &mut buffer, &mut bits, clear, width);
                        width = f.width;
                    } else {
                        pending_reset = true;
                    }
                }
            }
        }
        prefix = Some(byte as usize);
    }
    if let Some(code) = prefix {
        f.emit(&mut out, &mut buffer, &mut bits, code, width);
        if pending_reset {
            width = f.width;
        }
        if width < f.max_width && next + f.early >= 1 << width {
            width += 1;
        }
    }
    if let Some(end) = f.end {
        f.emit(&mut out, &mut buffer, &mut bits, end, width);
    }
    if bits != 0 {
        let padding = f.symbol_bits - bits;
        f.emit(&mut out, &mut buffer, &mut bits, 0, padding);
    }
    if let Some(pad) = f.pad {
        while out.len() * f.symbol_bits % 8 != 0 {
            out.push(pad);
        }
    }
    Ok(out)
}

// Without an end code the stream's trailing padding bits can decode as extra
// codes when the code width is not wider than a symbol, so narrow formats
// need `flags & 2`.
pub fn decode(mut input: &[u8], extra: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    let f = Format::parse(extra)?;
    if let Some(pad) = f.pad {
        while input.last() == Some(&pad) {
            input = &input[..input.len() - 1];
        }
    }
    let mut reverse = [None; 256];
    for (i, &symbol) in f.alphabet.iter().enumerate() {
        reverse[symbol as usize] = Some(i as u8);
    }
    let mut out = Vec::new();
    let mut entries: Vec<(usize, usize)> = Vec::new();
    let mut previous: Option<(usize, usize)> = None;
    let (mut width, mut bits, mut buffer) = (f.width, 0, 0u32);
    let mut input = input.iter();
    loop {
        while bits < width {
            let Some(&symbol) = input.next() else {
                return Ok(out);
            };
            let value = if f.alphabet.is_empty() {
                symbol
            } else {
                reverse[symbol as usize].ok_or("invalid LZW character")?
            };
            if f.msb {
                buffer = (buffer << f.symbol_bits) | value as u32;
            } else {
                buffer |= (value as u32) << bits;
            }
            bits += f.symbol_bits;
        }
        bits -= width;
        let word = if f.msb {
            buffer >> bits
        } else {
            let w = buffer;
            buffer >>= width;
            w
        };
        let code = word as usize & ((1 << width) - 1);
        if Some(code) == f.end {
            return Ok(out);
        }
        if Some(code) == f.clear {
            entries.clear();
            previous = None;
            width = f.width;
            continue;
        }

        let start = out.len();
        let limit = 1 << f.max_width;
        if max_output - start < 1 {
            return Err("decoded output exceeds the limit".into());
        }
        if code < f.literals {
            out.push(code as u8);
        } else {
            let next = f.first + entries.len();
            let (offset, length) = if code == next && next < limit {
                previous
                    .map(|(o, l)| (o, l + 1))
                    .ok_or("invalid LZW code")?
            } else {
                *entries
                    .get(code.checked_sub(f.first).ok_or("invalid LZW code")?)
                    .ok_or("unknown LZW code")?
            };
            if length > max_output - start {
                return Err("decoded output exceeds the limit".into());
            }
            for i in offset..offset + length {
                out.push(out[i]);
            }
        }
        if let Some((offset, length)) = previous {
            if f.first + entries.len() < limit {
                entries.push((offset, length + 1));
                let next = f.first + entries.len();
                if next == limit && f.reset && f.clear.is_none() {
                    entries.clear();
                    width = f.width;
                } else if width < f.max_width && next + f.early >= 1 << width {
                    width += 1;
                }
            }
        }
        previous = Some((start, out.len() - start));
    }
}
