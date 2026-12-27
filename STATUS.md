# STATUS — SigmaOS-jq

**Maturity:** Beta (subset implementation)
**License:** GPL-3.0-or-later
**Language:** Rust (zero external dependencies — `thiserror` only for
error derives; parser/evaluator/serializer are hand-rolled)

## Implemented

- `parse_json` — complete RFC 8259 parser: escapes, `\uXXXX` incl.
  surrogate pairs, UTF-8 validation, byte-offset errors
- `parse_stream` — concatenated JSON document stream
- `to_json` / `to_json_pretty` — compact and 2-space-indent output,
  key order preserved
- Query compiler (`compile`) → `Query` AST → `eval` producing jq-style
  0..n outputs per stage
- Supported filter syntax: `.`, `.field`, `["key"]`, `.[N]`, `.[-N]`,
  `.[a:b]` slices, `.[]` iteration, `|` pipes, literals
- jq-compatible null semantics for missing keys/indices/null input
- CLI `sigmaos-jq`: filter + files/stdin, `-r`, `-n`, `--pretty`,
  `-c`; exit 0 ok / 1 no input / 2 usage-or-parse error
- 24 tests (11 unit + 13 integration), clippy `-D warnings` clean,
  fmt clean
- Verified byte-identical output vs upstream `jq` on sampled queries
  (`.user.tags[-1]`, `.a[1:3]`, `.[] | .x`)

## Known limitations

- Subset only — no arithmetic/comparison/builtins/assignment/
  recursive descent (see README)
- `f64` numbers only; large integers lose precision
- Whole-run abort on error; no `try/catch` or `?` suppression
- No streaming/`--stream` mode; input read fully into memory
- Object iteration order = insertion order (jq sorts keys in some
  outputs; ours preserves document order — arguably nicer, documented)

## Test evidence

`cargo test` — 24 passed. Integration tests cover identity, nested
fields, negative index, iterate+pipe, slice, null-on-missing, raw
output, null-input, multi-doc stream, pretty print, and error exit
codes.

## Next milestones

- Builtins: `length`, `keys`, `type`, `has`, `map`, `select`
- Arithmetic/comparison operators
- `--arg`/`--argjson` variables
- Streaming JSON parser for large inputs
