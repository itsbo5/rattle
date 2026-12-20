# http2

HTTP/2 for the Rattle back end, starting with HPACK header compression (RFC 7541). Tracking: [#272](https://github.com/openrattleorg/rattle/issues/272).

All code here is pure (no sockets, no clocks, no threads, no `unsafe`, standard library only) so it can be verified in AnTT when moved from `.rs` to `.rt`.

## Current scope (PR 1: HPACK)

| Module | What it does |
|---|---|
| `hpack::integer` | Prefix-coded integers for 1–8 bit prefixes (RFC 7541 section 5.1) |
| `hpack::huffman` | Canonical Huffman encoder and strict decoder for all 256 byte values + EOS rejection (RFC 7541 section 5.2 and Appendix B) |
| `hpack::table` | The 61-entry static table (Appendix A) and FIFO dynamic table with size accounting (`name.len() + value.len() + 32`), eviction, and max-size updates |
| `hpack` | `Encoder` and `Decoder` for full HPACK header blocks (indexed, literal with/without/never indexing, dynamic table size updates) with decoded size/count limits |

HTTP/2 binary framing, stream multiplexing, and `server` integration are left for follow-up PRs.

## Tests

```sh
stack/test.sh http2
```

They check RFC 7541 Appendix C.1–C.6 vectors byte-for-byte, all 256 byte values through Huffman encode/decode, invalid Huffman padding and explicit EOS rejection, static/dynamic table indexing and eviction rules, mid-block table size update rejection, and decoder DoS limits.
