#![forbid(unsafe_code)]

//! sigmaos-jq — JSON processor CLI (jq subset).

use std::io::Read;
use std::process::ExitCode;

use sigmaos_jq_lib as jq;

fn usage() -> &'static str {
    "sigmaos-jq — JSON processor (jq-compatible subset)\n\
     \n\
     USAGE:\n  \
       sigmaos-jq [OPTIONS] FILTER [FILE...]\n\
     \n\
     FILTER syntax (subset):\n  \
       .              identity\n  \
       .foo .foo.bar  object field access\n  \
       .[0] .[-1]     array index (negative = from end)\n  \
       .[1:3] .[:2]   array slice\n  \
       .[]            iterate array elements / object values\n  \
       [\"key\"]       object key (no leading dot needed)\n  \
       expr | expr     pipe\n  \
       42 \"str\" true false null   literals\n\
     OPTIONS:\n  \
       -r, --raw-output   print strings raw (no JSON quotes)\n  \
       -n, --null-input   use null as input (for literal queries)\n  \
           --pretty      pretty-print output (default: compact)\n  \
       -h, --help         this help\n\
     With no FILE, reads stdin. Concatenated JSON docs are supported.\n"
}

fn run() -> Result<ExitCode, String> {
    let mut filter: Option<String> = None;
    let mut files: Vec<String> = Vec::new();
    let mut raw = false;
    let mut null_input = false;
    let mut pretty = false;

    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{}", usage());
                return Ok(ExitCode::SUCCESS);
            }
            "-r" | "--raw-output" => raw = true,
            "-n" | "--null-input" => null_input = true,
            "--pretty" => pretty = true,
            "-c" | "--compact" => pretty = false,
            other if other.starts_with('-') && other != "-" => {
                return Err(format!("unknown option: {other}"));
            }
            other => {
                if filter.is_none() {
                    filter = Some(other.to_string());
                } else {
                    files.push(other.to_string());
                }
            }
        }
    }

    let Some(f) = filter else {
        return Err(format!("missing filter\n{}", usage()));
    };
    let query = jq::compile(&f).map_err(|e| format!("compile error: {e}"))?;

    // Gather input documents. `-n/--null-input` supplies a single null
    // doc and ignores files/stdin entirely (jq semantics).
    let mut inputs: Vec<jq::Value> = Vec::new();
    if null_input {
        inputs.push(jq::Value::Null);
    } else {
        if files.is_empty() {
            files.push("-".into());
        }
        for path in &files {
            let text = if path == "-" {
                let mut s = String::new();
                std::io::stdin()
                    .read_to_string(&mut s)
                    .map_err(|e| e.to_string())?;
                s
            } else {
                std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?
            };
            let docs = jq::parse_stream(&text).map_err(|e| format!("{path}: {e}"))?;
            inputs.extend(docs);
        }
    }

    if inputs.is_empty() {
        eprintln!("sigmaos-jq: no input");
        return Ok(ExitCode::from(1));
    }

    for doc in &inputs {
        for out in jq::eval(&query, doc) {
            if pretty {
                println!("{}", jq::to_json_pretty(&out));
            } else {
                println!("{}", jq::format_output(&out, raw));
            }
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(e) => {
            eprintln!("sigmaos-jq: {e}");
            ExitCode::from(2)
        }
    }
}
