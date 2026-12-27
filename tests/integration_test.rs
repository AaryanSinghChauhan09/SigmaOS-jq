//! Integration tests for sigmaos-jq CLI.

use std::io::Write;
use std::process::{Command, Stdio};

fn jq(args: &[&str], stdin: &str) -> (bool, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sigmaos-jq"));
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn identity_compact() {
    let (ok, out, _) = jq(&["."], r#"{"a":1,"b":[2,3]}"#);
    assert!(ok);
    assert_eq!(out.trim(), r#"{"a":1,"b":[2,3]}"#);
}

#[test]
fn field_access_nested() {
    let (ok, out, _) = jq(&[".user.name"], r#"{"user":{"name":"alice","age":30}}"#);
    assert!(ok);
    assert_eq!(out.trim(), r#""alice""#);
}

#[test]
fn index_and_negative() {
    let (ok, out, _) = jq(&[".[-1]"], "[10,20,30]");
    assert!(ok);
    assert_eq!(out.trim(), "30");
}

#[test]
fn iterate_and_pipe() {
    let (ok, out, _) = jq(&[".[] | .x"], r#"[{"x":1},{"x":2},{"x":3}]"#);
    assert!(ok);
    assert_eq!(out.lines().collect::<Vec<_>>(), vec!["1", "2", "3"]);
}

#[test]
fn slice() {
    let (ok, out, _) = jq(&[".a[1:3]"], r#"{"a":[1,2,3,4]}"#);
    assert!(ok);
    assert_eq!(out.trim(), "[2,3]");
}

#[test]
fn missing_key_is_null() {
    let (ok, out, _) = jq(&[".nope"], "{}");
    assert!(ok);
    assert_eq!(out.trim(), "null");
}

#[test]
fn raw_output() {
    let (ok, out, _) = jq(&["-r", ".name"], r#"{"name":"bob"}"#);
    assert!(ok);
    assert_eq!(out.trim(), "bob");
}

#[test]
fn null_input_literal() {
    let (ok, out, _) = jq(&["-n", "42"], "");
    assert!(ok);
    assert_eq!(out.trim(), "42");
}

#[test]
fn multiple_docs_stream() {
    let (ok, out, _) = jq(&[".v"], "{\"v\":1}\n{\"v\":2}");
    assert!(ok);
    assert_eq!(out.lines().collect::<Vec<_>>(), vec!["1", "2"]);
}

#[test]
fn pretty_output() {
    let (ok, out, _) = jq(&["--pretty", "."], r#"{"a":{"b":1}}"#);
    assert!(ok);
    assert!(out.contains('\n'));
    assert!(out.contains("\"a\""));
}

#[test]
fn bad_filter_exit_2() {
    let (ok, _, err) = jq(&[".."], "{}");
    assert!(!ok);
    assert!(err.contains("compile error") || err.contains("query error"));
}

#[test]
fn bad_json_exit_2() {
    let (ok, _, err) = jq(&["."], "{bad");
    assert!(!ok);
    assert!(err.contains("parse error"));
}

#[test]
fn no_filter_usage() {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_sigmaos-jq"));
    let out = cmd.output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("missing filter"));
}
