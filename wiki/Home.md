# SigmaOS-jq

jq-compatible JSON processor subset — zero-dep parser, path queries, pipes

**Status:** Beta · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `sigmaos-jq`, `json_query_subset`
- **Depends on:** none declared
- **Test evidence:** `24 tests (11 unit + 13 CLI integration); byte-identical output vs upstream jq on sampled queries; clippy -D warnings clean`
- **Next milestone:** Builtins (length/keys/map/select), arithmetic operators, --arg variables

## Overview

A zero-dependency JSON processor for SigmaOS — a `jq(1)`-compatible
subset written in pure Rust with no external crates.

## Features

- Full RFC 8259 JSON parser: strings with all escapes including
  surrogate pairs, numbers, literals; byte-offset error reporting
- Ordered object model (`Value`) preserving key order
- Compact + pretty serializers
- Query language subset:
  - `.` identity, `.foo` / `.foo.bar` field access
  - `.["key"]` bracket key access
  - `.[0]`, `.[-1]` array index (negative = from end)
  - `.[1:3]`, `.[:2]` array slices
  - `.[]` iteration over array elements / object values
  - `expr | expr` pipes, literals (`42`, `"str"`, `true`, `false`, `null`)
- jq-compatible missing-key semantics: `.missing` → `null`
- Stream input: concatenated JSON documents, one result set per doc
- CLI: `sigmaos-jq [OPTIONS] FILTER [FILE...]`
  - `-r/--raw-output`, `-n/--null-input`, `--pretty/--compact`, `-h`

## Usage

```sh
echo '{"user":{"name":"alice","tags":["x","y","z"]}}' | sigmaos-jq '.user.tags[-1]'
# "z"

cat data.json | sigmaos-jq '.[] | .name'
sigmaos-jq -n '[1,2,3]'
sigmaos-jq --pretty '.config' app.json
```

## Known limitations

This is a deliberate **subset**, not full jq:

- No arithmetic, comparison, or boolean operators
- No builtins (`length`, `keys`, `map`, `select`, …)
- No recursive descent (`..`), object construction, or assignment
- No regex, `@base64`, `//` alternative operator, or `?//` error
  suppression
- Numbers are `f64` — no arbitrary-precision integer mode
- Errors abort the whole run (exit 2); jq's per-output error recovery
  is not implemented

For the full jq language, use upstream `jq`.

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

MSRV: Rust 1.75. `#![forbid(unsafe_code)]`.

## See Also

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-jq)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)
