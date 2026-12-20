//! HPACK header compression (RFC 7541): integer prefix coding, Huffman
//! coding, static and dynamic tables, and header block encoding/decoding.

pub mod huffman;
pub mod integer;
pub mod table;

pub use table::{DynamicTable, Entry, Lookup, ENTRY_OVERHEAD, STATIC_LEN, STATIC_TABLE};

/// Errors returned when encoding or decoding HPACK data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Prefix bit width was not in `1..=8`.
    InvalidPrefix,
    /// Input ended before an integer, string, or header field completed.
    Truncated,
    /// Decoded integer exceeded `u64` or continuation-byte limits.
    IntegerOverflow,
    /// Huffman string had invalid or overlong (`> 7` bits) padding.
    InvalidHuffmanPadding,
    /// Huffman string contained an explicit `EOS` symbol.
    HuffmanEos,
    /// Indexed or name-indexed reference was `0` or out of table bounds.
    InvalidIndex,
    /// Dynamic table size update appeared after a header field in a block.
    InvalidTableSizeUpdate,
    /// Dynamic table size update exceeded the protocol's max table size.
    TableSizeExceeded,
    /// Decoded header block exceeded `DecoderLimits::max_header_count`.
    TooManyHeaders,
    /// Decoded header block exceeded `DecoderLimits::max_header_list_size`.
    HeaderTooLarge,
}

/// How an encoded header field interacts with the dynamic table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indexing {
    /// Allow indexing into the dynamic table (and referencing as indexed).
    Incremental,
    /// Encode literally without adding to the dynamic table.
    Without,
    /// Never index this field (for sensitive values such as secrets/cookies).
    Never,
}

/// Input specification for encoding one header field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeaderSpec<'a> {
    pub name: &'a [u8],
    pub value: &'a [u8],
    pub indexing: Indexing,
}

/// A decoded HTTP/2 header field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderField {
    pub name: Vec<u8>,
    pub value: Vec<u8>,
    /// True when the field was encoded as Never Indexed (RFC 7541 section 6.2.3).
    pub sensitive: bool,
}

/// Bounds enforced by `Decoder` to prevent memory-exhaustion attacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecoderLimits {
    /// Maximum allowed dynamic table size (`SETTINGS_HEADER_TABLE_SIZE`).
    pub max_table_size: usize,
    /// Maximum decoded header list size (`sum(name.len() + value.len() + 32)`).
    pub max_header_list_size: usize,
    /// Maximum number of header fields in one header block.
    pub max_header_count: usize,
}

impl Default for DecoderLimits {
    fn default() -> Self {
        Self {
            max_table_size: 4096,
            max_header_list_size: 64 * 1024,
            max_header_count: 100,
        }
    }
}

/// Stateful HPACK header block encoder (RFC 7541 section 6).
#[derive(Clone, Debug)]
pub struct Encoder {
    table: DynamicTable,
    pending_min: Option<usize>,
    pending_final: Option<usize>,
}

impl Encoder {
    /// Creates an encoder with the given initial dynamic table size limit.
    pub fn new(max_table_size: usize) -> Self {
        Self { table: DynamicTable::new(max_table_size), pending_min: None, pending_final: None }
    }

    pub fn dynamic_table(&self) -> &DynamicTable {
        &self.table
    }

    /// Updates the encoder's dynamic table max size and queues RFC 7541 section 4.2
    /// size-update instructions for the start of the next header block.
    pub fn set_max_table_size(&mut self, max_size: usize) {
        self.table.set_max_size(max_size);
        self.pending_min = Some(self.pending_min.map_or(max_size, |m| m.min(max_size)));
        self.pending_final = Some(max_size);
    }

    /// Encodes `(name, value)` pairs using incremental indexing.
    pub fn encode(&mut self, headers: &[(&[u8], &[u8])], huffman: bool) -> Vec<u8> {
        let mut out = Vec::new();
        self.emit_pending_size_updates(&mut out);
        for &(name, value) in headers {
            self.encode_one(name, value, Indexing::Incremental, huffman, &mut out);
        }
        out
    }

    /// Encodes header specifications with explicit per-field `Indexing` policies.
    pub fn encode_fields(&mut self, fields: &[HeaderSpec<'_>], huffman: bool) -> Vec<u8> {
        let mut out = Vec::new();
        self.emit_pending_size_updates(&mut out);
        for field in fields {
            self.encode_one(field.name, field.value, field.indexing, huffman, &mut out);
        }
        out
    }

    fn emit_pending_size_updates(&mut self, out: &mut Vec<u8>) {
        let (Some(min_size), Some(final_size)) = (self.pending_min.take(), self.pending_final.take()) else {
            return;
        };
        let _ = integer::encode(5, 0x20, min_size as u64, out);
        if final_size != min_size {
            let _ = integer::encode(5, 0x20, final_size as u64, out);
        }
    }

    fn encode_one(
        &mut self,
        name: &[u8],
        value: &[u8],
        indexing: Indexing,
        huffman: bool,
        out: &mut Vec<u8>,
    ) {
        match indexing {
            Indexing::Incremental => match self.table.find(name, value) {
                Lookup::Exact(idx) => {
                    let _ = integer::encode(7, 0x80, idx as u64, out);
                }
                Lookup::NameOnly(idx) => {
                    let _ = integer::encode(6, 0x40, idx as u64, out);
                    encode_string(value, huffman, out);
                    self.table.insert(name.to_vec(), value.to_vec());
                }
                Lookup::None => {
                    out.push(0x40);
                    encode_string(name, huffman, out);
                    encode_string(value, huffman, out);
                    self.table.insert(name.to_vec(), value.to_vec());
                }
            },
            Indexing::Without | Indexing::Never => {
                let mask = if indexing == Indexing::Never { 0x10 } else { 0x00 };
                let name_idx = match self.table.find(name, value) {
                    Lookup::Exact(idx) | Lookup::NameOnly(idx) => idx,
                    Lookup::None => 0,
                };
                let _ = integer::encode(4, mask, name_idx as u64, out);
                if name_idx == 0 {
                    encode_string(name, huffman, out);
                }
                encode_string(value, huffman, out);
            }
        }
    }
}

/// Stateful HPACK header block decoder (RFC 7541 section 6).
#[derive(Clone, Debug)]
pub struct Decoder {
    table: DynamicTable,
    limits: DecoderLimits,
}

impl Decoder {
    /// Creates a decoder enforcing `limits` and starting at `limits.max_table_size`.
    pub fn new(limits: DecoderLimits) -> Self {
        Self { table: DynamicTable::new(limits.max_table_size), limits }
    }

    pub fn dynamic_table(&self) -> &DynamicTable {
        &self.table
    }

    pub fn limits(&self) -> DecoderLimits {
        self.limits
    }

    /// Updates the protocol ceiling (`SETTINGS_HEADER_TABLE_SIZE`), clamping the
    /// active dynamic table size if it exceeds the new limit.
    pub fn set_protocol_max_table_size(&mut self, max_size: usize) {
        self.limits.max_table_size = max_size;
        if self.table.max_size() > max_size {
            self.table.set_max_size(max_size);
        }
    }

    /// Decodes a complete HPACK header block, updating the dynamic table.
    pub fn decode(&mut self, input: &[u8]) -> Result<Vec<HeaderField>, Error> {
        let mut headers = Vec::new();
        let mut total_size: usize = 0;
        let mut pos: usize = 0;
        let mut saw_header = false;

        while pos < input.len() {
            let first = input[pos];
            if (first & 0x80) != 0 {
                saw_header = true;
                let (index, used) = integer::decode(7, &input[pos..])?;
                pos += used;
                let index = usize::try_from(index).map_err(|_| Error::InvalidIndex)?;
                let (name, value) = self.table.get(index).ok_or(Error::InvalidIndex)?;
                push_header(&mut headers, &mut total_size, self.limits, name.to_vec(), value.to_vec(), false)?;
            } else if (first & 0xc0) == 0x40 {
                saw_header = true;
                let (name, value, used) = self.decode_literal(6, &input[pos..])?;
                pos += used;
                push_header(&mut headers, &mut total_size, self.limits, name.clone(), value.clone(), false)?;
                self.table.insert(name, value);
            } else if (first & 0xe0) == 0x20 {
                if saw_header {
                    return Err(Error::InvalidTableSizeUpdate);
                }
                let (new_size, used) = integer::decode(5, &input[pos..])?;
                pos += used;
                let new_size = usize::try_from(new_size).map_err(|_| Error::TableSizeExceeded)?;
                if new_size > self.limits.max_table_size {
                    return Err(Error::TableSizeExceeded);
                }
                self.table.set_max_size(new_size);
            } else {
                saw_header = true;
                let sensitive = (first & 0xf0) == 0x10;
                let (name, value, used) = self.decode_literal(4, &input[pos..])?;
                pos += used;
                push_header(&mut headers, &mut total_size, self.limits, name, value, sensitive)?;
            }
        }

        Ok(headers)
    }

    fn decode_literal(&self, prefix_bits: u8, input: &[u8]) -> Result<(Vec<u8>, Vec<u8>, usize), Error> {
        let (name_idx, mut pos) = integer::decode(prefix_bits, input)?;
        let name = if name_idx == 0 {
            let (bytes, used) = decode_string(&input[pos..], self.limits.max_header_list_size)?;
            pos += used;
            bytes
        } else {
            let idx = usize::try_from(name_idx).map_err(|_| Error::InvalidIndex)?;
            let (stored_name, _) = self.table.get(idx).ok_or(Error::InvalidIndex)?;
            stored_name.to_vec()
        };
        let (value, used) = decode_string(&input[pos..], self.limits.max_header_list_size)?;
        pos += used;
        Ok((name, value, pos))
    }
}

fn push_header(
    headers: &mut Vec<HeaderField>,
    total_size: &mut usize,
    limits: DecoderLimits,
    name: Vec<u8>,
    value: Vec<u8>,
    sensitive: bool,
) -> Result<(), Error> {
    if headers.len() >= limits.max_header_count {
        return Err(Error::TooManyHeaders);
    }
    let field_size = name
        .len()
        .checked_add(value.len())
        .and_then(|s| s.checked_add(ENTRY_OVERHEAD))
        .ok_or(Error::HeaderTooLarge)?;
    let next_total = total_size.checked_add(field_size).ok_or(Error::HeaderTooLarge)?;
    if next_total > limits.max_header_list_size {
        return Err(Error::HeaderTooLarge);
    }
    *total_size = next_total;
    headers.push(HeaderField { name, value, sensitive });
    Ok(())
}

/// Encodes an HPACK string literal (RFC 7541 section 5.2).
pub fn encode_string(bytes: &[u8], huffman: bool, out: &mut Vec<u8>) {
    if huffman {
        let len = huffman::encoded_len(bytes);
        let _ = integer::encode(7, 0x80, len as u64, out);
        huffman::encode(bytes, out);
    } else {
        let _ = integer::encode(7, 0x00, bytes.len() as u64, out);
        out.extend_from_slice(bytes);
    }
}

/// Decodes an HPACK string literal (RFC 7541 section 5.2), capping wire length
/// at `max_bytes` before allocation.
pub fn decode_string(input: &[u8], max_bytes: usize) -> Result<(Vec<u8>, usize), Error> {
    let &first = input.first().ok_or(Error::Truncated)?;
    let is_huffman = (first & 0x80) != 0;
    let (len, pos) = integer::decode(7, input)?;
    let len = usize::try_from(len).map_err(|_| Error::HeaderTooLarge)?;
    if len > max_bytes {
        return Err(Error::HeaderTooLarge);
    }
    let end = pos.checked_add(len).ok_or(Error::Truncated)?;
    let raw = input.get(pos..end).ok_or(Error::Truncated)?;
    let decoded = if is_huffman { huffman::decode(raw)? } else { raw.to_vec() };
    Ok((decoded, end))
}
