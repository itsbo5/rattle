//! RFC 7541 HPACK test suite: Appendix C vectors, boundary/error cases, and
//! round-trip properties.

use crate::hpack::huffman::{self, CODES};
use crate::hpack::integer;
use crate::hpack::table::{DynamicTable, Entry, Lookup, ENTRY_OVERHEAD, STATIC_LEN, STATIC_TABLE};
use crate::hpack::{
    decode_string, encode_string, Decoder, DecoderLimits, Encoder, Error, HeaderField, HeaderSpec, Indexing,
};

fn hf(name: &[u8], value: &[u8]) -> HeaderField {
    HeaderField { name: name.to_vec(), value: value.to_vec(), sensitive: false }
}

fn unhex(hex: &str) -> Vec<u8> {
    let clean: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    assert_eq!(clean.len() % 2, 0);
    clean
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
fn integer_rfc7541_appendix_c1_examples_and_round_trips() {
    let mut buf = Vec::new();
    integer::encode(5, 0x00, 10, &mut buf).unwrap();
    assert_eq!(buf, [0x0a]);
    assert_eq!(integer::decode(5, &buf), Ok((10, 1)));

    buf.clear();
    integer::encode(5, 0xe0, 1337, &mut buf).unwrap();
    assert_eq!(buf, [0xff, 0x9a, 0x0a]);
    assert_eq!(integer::decode(5, &buf), Ok((1337, 3)));

    buf.clear();
    integer::encode(8, 0x00, 42, &mut buf).unwrap();
    assert_eq!(buf, [0x2a]);
    assert_eq!(integer::decode(8, &buf), Ok((42, 1)));

    // High prefix bits must be preserved by encode and ignored by decode.
    buf.clear();
    integer::encode(4, 0x10, 0, &mut buf).unwrap();
    assert_eq!(buf, [0x10]);
    assert_eq!(integer::decode(4, &buf), Ok((0, 1)));

    for prefix in 1u8..=8 {
        let max_inline = (1u64 << prefix) - 1;
        for &val in &[0, 1, max_inline.saturating_sub(1), max_inline, max_inline + 1, 127, 128, 16384, u64::MAX] {
            let mut enc = Vec::new();
            let high_mask = if prefix < 8 { 0xffu8 << prefix } else { 0 };
            integer::encode(prefix, high_mask, val, &mut enc).unwrap();
            assert_eq!(integer::decode(prefix, &enc), Ok((val, enc.len())), "prefix={prefix} val={val}");
        }
    }
}

#[test]
fn integer_invalid_prefix_truncated_and_overflow_are_refused() {
    let mut buf = Vec::new();
    assert_eq!(integer::encode(0, 0, 1, &mut buf), Err(Error::InvalidPrefix));
    assert_eq!(integer::encode(9, 0, 1, &mut buf), Err(Error::InvalidPrefix));
    assert_eq!(integer::decode(0, &[0]), Err(Error::InvalidPrefix));
    assert_eq!(integer::decode(9, &[0]), Err(Error::InvalidPrefix));

    assert_eq!(integer::decode(5, &[]), Err(Error::Truncated));
    assert_eq!(integer::decode(5, &[0x1f]), Err(Error::Truncated));
    assert_eq!(integer::decode(5, &[0x1f, 0x80]), Err(Error::Truncated));

    // Overlong / u64-overflowing continuation sequences must fail cleanly.
    let overflow = [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02];
    assert_eq!(integer::decode(8, &overflow), Err(Error::IntegerOverflow));
    let overlong_zeros = [0x1f, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x00];
    assert_eq!(integer::decode(5, &overlong_zeros), Err(Error::IntegerOverflow));
}

#[test]
fn huffman_kraft_sum_and_all_256_byte_values_round_trip() {
    let kraft: u64 = CODES.iter().map(|&(_, len)| 1u64 << (30 - len)).sum();
    assert_eq!(kraft, 1u64 << 30);

    // Every individual byte 0x00..=0xFF must round-trip cleanly.
    for b in 0u8..=255 {
        let mut enc = Vec::new();
        huffman::encode(&[b], &mut enc);
        assert_eq!(enc.len(), huffman::encoded_len(&[b]));
        assert_eq!(huffman::decode(&enc), Ok(vec![b]), "byte {b}");
    }

    let all_bytes: Vec<u8> = (0u8..=255).collect();
    let mut enc = Vec::new();
    huffman::encode(&all_bytes, &mut enc);
    assert_eq!(enc.len(), huffman::encoded_len(&all_bytes));
    assert_eq!(huffman::decode(&enc), Ok(all_bytes));

    assert_eq!(huffman::decode(&[]), Ok(Vec::new()));
    assert_eq!(huffman::encoded_len(&[]), 0);

    // RFC 7541 Appendix C.4.1 "www.example.com"
    let mut host = Vec::new();
    huffman::encode(b"www.example.com", &mut host);
    assert_eq!(host, unhex("f1e3 c2e5 f23a 6ba0 ab90 f4ff"));
    assert_eq!(huffman::decode(&host), Ok(b"www.example.com".to_vec()));
}

#[test]
fn huffman_invalid_padding_and_eos_symbol_are_refused() {
    // 'a' is 5 bits (00011); valid 3-bit padding is 111 -> 0x1f.
    assert_eq!(huffman::decode(&[0x1f]), Ok(b"a".to_vec()));
    // Any 0 bit inside the 3-bit padding must be refused.
    for bad_pad in 0u8..7 {
        let byte = (0x03 << 3) | bad_pad;
        assert_eq!(huffman::decode(&[byte]), Err(Error::InvalidHuffmanPadding), "byte={byte:#04x}");
    }

    // 8 bits of 1s is > 7 bits of padding without forming a symbol -> refused.
    assert_eq!(huffman::decode(&[0xff]), Err(Error::InvalidHuffmanPadding));
    // '0' (5 bits: 00000) + 11 bits of 1s (3 bits in byte 0, 8 bits in byte 1).
    assert_eq!(huffman::decode(&[0x07, 0xff]), Err(Error::InvalidHuffmanPadding));

    // Explicit 30-bit EOS symbol (0x3fffffff) followed by 2 padding 1s -> 0xff, 0xff, 0xff, 0xff.
    assert_eq!(huffman::decode(&[0xff, 0xff, 0xff, 0xff]), Err(Error::HuffmanEos));
    // 'a' (5 bits: 00011) + 30-bit EOS (111 | ffffffff | 111) + 5 pad 1s.
    assert_eq!(huffman::decode(&[0x1f, 0xff, 0xff, 0xff, 0xff]), Err(Error::HuffmanEos));
}

#[test]
fn static_and_dynamic_tables_index_lookup_and_evict_per_rfc7541() {
    assert_eq!(STATIC_LEN, 61);
    let mut table = DynamicTable::new(128);
    assert_eq!(table.get(0), None);
    assert_eq!(table.get(1), Some((&b":authority"[..], &b""[..])));
    assert_eq!(table.get(2), Some((&b":method"[..], &b"GET"[..])));
    assert_eq!(table.get(61), Some((&b"www-authenticate"[..], &b""[..])));
    assert_eq!(table.get(62), None);
    assert_eq!(STATIC_TABLE[60], (&b"www-authenticate"[..], &b""[..]));

    // Entry overhead is 32 octets: "a" (1) + "b" (1) + 32 = 34.
    table.insert(b"a".to_vec(), b"b".to_vec());
    assert_eq!(table.size(), 2 + ENTRY_OVERHEAD);
    assert_eq!(table.len(), 1);
    assert_eq!(table.get(62), Some((&b"a"[..], &b"b"[..])));

    // Newest inserted entry is always at index 62.
    table.insert(b"c".to_vec(), b"dd".to_vec());
    assert_eq!(table.get(62), Some((&b"c"[..], &b"dd"[..])));
    assert_eq!(table.get(63), Some((&b"a"[..], &b"b"[..])));
    assert_eq!(table.size(), 34 + 35);

    // Lookup prefers exact match across static and dynamic tables.
    assert_eq!(table.find(b":method", b"GET"), Lookup::Exact(2));
    assert_eq!(table.find(b":method", b"PUT"), Lookup::NameOnly(2));
    assert_eq!(table.find(b"c", b"dd"), Lookup::Exact(62));
    assert_eq!(table.find(b"c", b"other"), Lookup::NameOnly(62));
    assert_eq!(table.find(b"missing", b"x"), Lookup::None);

    // Reducing max_size evicts oldest entries first.
    table.set_max_size(40);
    assert_eq!(table.len(), 1);
    assert_eq!(table.get(62), Some((&b"c"[..], &b"dd"[..])));
    assert_eq!(table.get(63), None);

    // RFC 7541 §4.4: inserting an entry larger than max_size empties the table without error.
    table.insert(b"too-big".to_vec(), b"for-40-byte-table".to_vec());
    assert!(table.is_empty());
    assert_eq!(table.size(), 0);
}

#[test]
fn header_field_representations_rfc7541_appendix_c2() {
    // C.2.1: Literal Header Field with Indexing
    let c21 = unhex("400a 6375 7374 6f6d 2d6b 6579 0d63 7573 746f 6d2d 6865 6164 6572");
    let mut dec = Decoder::new(DecoderLimits::default());
    assert_eq!(dec.decode(&c21), Ok(vec![hf(b"custom-key", b"custom-header")]));
    assert_eq!(dec.dynamic_table().size(), 55);
    assert_eq!(dec.dynamic_table().get(62), Some((&b"custom-key"[..], &b"custom-header"[..])));

    let mut enc = Encoder::new(4096);
    assert_eq!(enc.encode(&[(b"custom-key", b"custom-header")], false), c21);

    // C.2.2: Literal Header Field without Indexing
    let c22 = unhex("040c 2f73 616d 706c 652f 7061 7468");
    let mut dec = Decoder::new(DecoderLimits::default());
    assert_eq!(dec.decode(&c22), Ok(vec![hf(b":path", b"/sample/path")]));
    assert!(dec.dynamic_table().is_empty());

    let mut enc = Encoder::new(4096);
    let fields = [HeaderSpec { name: b":path", value: b"/sample/path", indexing: Indexing::Without }];
    assert_eq!(enc.encode_fields(&fields, false), c22);

    // C.2.3: Literal Header Field Never Indexed
    let c23 = unhex("1008 7061 7373 776f 7264 0673 6563 7265 74");
    let mut dec = Decoder::new(DecoderLimits::default());
    assert_eq!(
        dec.decode(&c23),
        Ok(vec![HeaderField { name: b"password".to_vec(), value: b"secret".to_vec(), sensitive: true }])
    );
    assert!(dec.dynamic_table().is_empty());

    let mut enc = Encoder::new(4096);
    let fields = [HeaderSpec { name: b"password", value: b"secret", indexing: Indexing::Never }];
    assert_eq!(enc.encode_fields(&fields, false), c23);

    // C.2.4: Indexed Header Field
    let mut dec = Decoder::new(DecoderLimits::default());
    assert_eq!(dec.decode(&[0x82]), Ok(vec![hf(b":method", b"GET")]));
}

#[test]
fn request_sequences_rfc7541_appendix_c3_and_c4() {
    let req1 = [
        (&b":method"[..], &b"GET"[..]),
        (&b":scheme"[..], &b"http"[..]),
        (&b":path"[..], &b"/"[..]),
        (&b":authority"[..], &b"www.example.com"[..]),
    ];
    let req2 = [
        (&b":method"[..], &b"GET"[..]),
        (&b":scheme"[..], &b"http"[..]),
        (&b":path"[..], &b"/"[..]),
        (&b":authority"[..], &b"www.example.com"[..]),
        (&b"cache-control"[..], &b"no-cache"[..]),
    ];
    let req3 = [
        (&b":method"[..], &b"GET"[..]),
        (&b":scheme"[..], &b"https"[..]),
        (&b":path"[..], &b"/index.html"[..]),
        (&b":authority"[..], &b"www.example.com"[..]),
        (&b"custom-key"[..], &b"custom-value"[..]),
    ];

    // C.3: Without Huffman
    let c3_wires = [
        unhex("8286 8441 0f77 7777 2e65 7861 6d70 6c65 2e63 6f6d"),
        unhex("8286 84be 5808 6e6f 2d63 6163 6865"),
        unhex("8287 85bf 400a 6375 7374 6f6d 2d6b 6579 0c63 7573 746f 6d2d 7661 6c75 65"),
    ];
    // C.4: With Huffman
    let c4_wires = [
        unhex("8286 8441 8cf1 e3c2 e5f2 3a6b a0ab 90f4 ff"),
        unhex("8286 84be 5886 a8eb 1064 9cbf"),
        unhex("8287 85bf 4088 25a8 49e9 5ba9 7d7f 8925 a849 e95b b8e8 b4bf"),
    ];

    for (huffman, wires) in [(false, c3_wires), (true, c4_wires)] {
        let mut enc = Encoder::new(4096);
        let mut dec = Decoder::new(DecoderLimits::default());
        for (headers, expected_wire) in [&req1[..], &req2[..], &req3[..]].into_iter().zip(wires) {
            let wire = enc.encode(headers, huffman);
            assert_eq!(wire, expected_wire);
            let decoded = dec.decode(&wire).unwrap();
            let expected: Vec<HeaderField> = headers.iter().map(|&(n, v)| hf(n, v)).collect();
            assert_eq!(decoded, expected);
        }
        assert_eq!(dec.dynamic_table().size(), 164);
        assert_eq!(
            dec.dynamic_table().iter().cloned().collect::<Vec<_>>(),
            vec![
                Entry { name: b"custom-key".to_vec(), value: b"custom-value".to_vec() },
                Entry { name: b"cache-control".to_vec(), value: b"no-cache".to_vec() },
                Entry { name: b":authority".to_vec(), value: b"www.example.com".to_vec() },
            ]
        );
    }
}

#[test]
fn response_sequences_with_eviction_rfc7541_appendix_c5_and_c6() {
    let resp1 = [
        (&b":status"[..], &b"302"[..]),
        (&b"cache-control"[..], &b"private"[..]),
        (&b"date"[..], &b"Mon, 21 Oct 2013 20:13:21 GMT"[..]),
        (&b"location"[..], &b"https://www.example.com"[..]),
    ];
    let resp2 = [
        (&b":status"[..], &b"307"[..]),
        (&b"cache-control"[..], &b"private"[..]),
        (&b"date"[..], &b"Mon, 21 Oct 2013 20:13:21 GMT"[..]),
        (&b"location"[..], &b"https://www.example.com"[..]),
    ];
    let resp3 = [
        (&b":status"[..], &b"200"[..]),
        (&b"cache-control"[..], &b"private"[..]),
        (&b"date"[..], &b"Mon, 21 Oct 2013 20:13:22 GMT"[..]),
        (&b"location"[..], &b"https://www.example.com"[..]),
        (&b"content-encoding"[..], &b"gzip"[..]),
        (&b"set-cookie"[..], &b"foo=ASDJKHQKBZXOQWEOPIUAXQWEOIU; max-age=3600; version=1"[..]),
    ];

    let c5_wires = [
        unhex(
            "4803 3330 3258 0770 7269 7661 7465 611d 4d6f 6e2c 2032 3120 4f63 7420 3230 3133 \
             2032 303a 3133 3a32 3120 474d 546e 1768 7474 7073 3a2f 2f77 7777 2e65 7861 6d70 \
             6c65 2e63 6f6d",
        ),
        unhex("4803 3330 37c1 c0bf"),
        unhex(
            "88c1 611d 4d6f 6e2c 2032 3120 4f63 7420 3230 3133 2032 303a 3133 3a32 3220 474d \
             54c0 5a04 677a 6970 7738 666f 6f3d 4153 444a 4b48 514b 425a 584f 5157 454f 5049 \
             5541 5851 5745 4f49 553b 206d 6178 2d61 6765 3d33 3630 303b 2076 6572 7369 6f6e \
             3d31",
        ),
    ];
    let c6_wires = [
        unhex(
            "4882 6402 5885 aec3 771a 4b61 96d0 7abe 9410 54d4 44a8 2005 9504 0b81 66e0 82a6 \
             2d1b ff6e 919d 29ad 1718 63c7 8f0b 97c8 e9ae 82ae 43d3",
        ),
        unhex("4883 640e ffc1 c0bf"),
        unhex(
            "88c1 6196 d07a be94 1054 d444 a820 0595 040b 8166 e084 a62d 1bff c05a 839b d9ab \
             77ad 94e7 821d d7f2 e6c7 b335 dfdf cd5b 3960 d5af 2708 7f36 72c1 ab27 0fb5 291f \
             9587 3160 65c0 03ed 4ee5 b106 3d50 07",
        ),
    ];

    let limits = DecoderLimits { max_table_size: 256, ..DecoderLimits::default() };
    for (huffman, wires) in [(false, c5_wires), (true, c6_wires)] {
        let mut enc = Encoder::new(256);
        let mut dec = Decoder::new(limits);
        for (headers, expected_wire) in [&resp1[..], &resp2[..], &resp3[..]].into_iter().zip(wires) {
            let wire = enc.encode(headers, huffman);
            assert_eq!(wire, expected_wire);
            let decoded = dec.decode(&wire).unwrap();
            let expected: Vec<HeaderField> = headers.iter().map(|&(n, v)| hf(n, v)).collect();
            assert_eq!(decoded, expected);
        }
        assert_eq!(dec.dynamic_table().size(), 215);
        assert_eq!(
            dec.dynamic_table().iter().cloned().collect::<Vec<_>>(),
            vec![
                Entry {
                    name: b"set-cookie".to_vec(),
                    value: b"foo=ASDJKHQKBZXOQWEOPIUAXQWEOIU; max-age=3600; version=1".to_vec(),
                },
                Entry { name: b"content-encoding".to_vec(), value: b"gzip".to_vec() },
                Entry { name: b"date".to_vec(), value: b"Mon, 21 Oct 2013 20:13:22 GMT".to_vec() },
            ]
        );
    }
}

#[test]
fn dynamic_table_size_updates_and_protocol_limits_are_enforced() {
    // Encoder emits minimum intermediate size first, then final size (RFC 7541 §4.2).
    let mut enc = Encoder::new(4096);
    enc.set_max_table_size(128);
    enc.set_max_table_size(64);
    enc.set_max_table_size(256);
    let wire = enc.encode(&[(b":method", b"GET")], false);
    assert_eq!(wire, [0x3f, 0x21, 0x3f, 0xe1, 0x01, 0x82]);

    let mut dec = Decoder::new(DecoderLimits::default());
    assert_eq!(dec.decode(&wire), Ok(vec![hf(b":method", b"GET")]));
    assert_eq!(dec.dynamic_table().max_size(), 256);

    // Dynamic table size update after a header field must be refused (§4.2).
    assert_eq!(dec.decode(&[0x82, 0x20]), Err(Error::InvalidTableSizeUpdate));

    // Dynamic table size update above protocol limit must be refused (§6.3).
    let mut small_dec = Decoder::new(DecoderLimits { max_table_size: 128, ..DecoderLimits::default() });
    let mut bad_update = Vec::new();
    integer::encode(5, 0x20, 129, &mut bad_update).unwrap();
    assert_eq!(small_dec.decode(&bad_update), Err(Error::TableSizeExceeded));

    // Protocol ceiling reduction clamps existing entries.
    small_dec.decode(&unhex("4003 666f 6f03 6261 72")).unwrap();
    assert_eq!(small_dec.dynamic_table().size(), 38);
    small_dec.set_protocol_max_table_size(16);
    assert!(small_dec.dynamic_table().is_empty());
}

#[test]
fn malformed_blocks_and_decoder_limits_are_refused() {
    let mut dec = Decoder::new(DecoderLimits {
        max_table_size: 4096,
        max_header_list_size: 128,
        max_header_count: 2,
    });

    // Index 0 in indexed header field or missing dynamic index -> InvalidIndex.
    assert_eq!(dec.decode(&[0x80]), Err(Error::InvalidIndex));
    assert_eq!(dec.decode(&[0xbe]), Err(Error::InvalidIndex));
    assert_eq!(dec.decode(&[0x7f, 0x01]), Err(Error::InvalidIndex));

    // Truncated string literal.
    assert_eq!(dec.decode(&[0x40, 0x05, b'a', b'b']), Err(Error::Truncated));

    // Exceeding header count limit.
    let three_headers = [0x82, 0x84, 0x86];
    assert_eq!(dec.decode(&three_headers), Err(Error::TooManyHeaders));

    // Exceeding header list byte limit (including 32-byte per-entry overhead).
    let mut enc = Encoder::new(4096);
    let oversized = enc.encode(&[(b"x-big", &[b'a'; 100])], false);
    assert_eq!(dec.decode(&oversized), Err(Error::HeaderTooLarge));

    // String helper round-trip & length cap.
    let mut s = Vec::new();
    encode_string(b"hello", true, &mut s);
    assert_eq!(decode_string(&s, 64), Ok((b"hello".to_vec(), s.len())));
    assert_eq!(decode_string(&s, 2), Err(Error::HeaderTooLarge));
}
