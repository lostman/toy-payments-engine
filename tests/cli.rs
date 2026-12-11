use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_INPUT: AtomicU64 = AtomicU64::new(0);

struct InputFile(PathBuf);

impl InputFile {
    fn new(contents: &[u8]) -> Self {
        let id = NEXT_INPUT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "toy-payment-engine-test-{}-{id}.csv",
            std::process::id()
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .unwrap();
        file.write_all(contents).unwrap();
        Self(path)
    }
}

impl Drop for InputFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn run(contents: &[u8]) -> Output {
    let input = InputFile::new(contents);
    Command::new(env!("CARGO_BIN_EXE_toy-payments-engine"))
        .arg(&input.0)
        .output()
        .unwrap()
}

fn assert_accounts(output: &Output, expected: &str) {
    assert!(
        output.status.success(),
        "exit status: {}; stderr: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::str::from_utf8(&output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        expected.replace("\r\n", "\n")
    );
}

#[test]
fn sample_matches_saved_balances() {
    let output = run(include_bytes!("../transactions.csv"));
    assert_accounts(&output, include_str!("../accounts.csv"));
}

#[test]
fn accepts_whitespace_precision_and_unordered_id_boundaries() {
    let output = run(b" type , client , tx , amount \n\
           deposit , 65535 , 4294967295 , 0.0001 \n\
           deposit , 0 , 0 , 12.34 \n\
           withdrawal , 0 , 4294967294 , 0.0001 \n");
    assert_accounts(
        &output,
        "client,available,held,total,locked\n\
         0,12.3399,0.0000,12.3399,false\n\
         65535,0.0001,0.0000,0.0001,false\n",
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn dispute_events_accept_missing_amounts_and_ignore_unneeded_values() {
    let output = run(b"type,client,tx,amount\n\
          deposit,1,1,5\n\
          dispute,1,1\n\
          resolve,1,1,unused\n\
          dispute,1,1,999\n\
          chargeback,1,1\n");
    assert_accounts(
        &output,
        "client,available,held,total,locked\n1,0.0000,0.0000,0.0000,true\n",
    );
    assert!(output.stderr.is_empty());
}

#[test]
fn invalid_amounts_types_and_rejected_transactions_do_not_stop_processing() {
    let output = run(b"type,client,tx,amount\n\
          deposit,1,1,2\n\
          deposit,1,2,bad\n\
          deposit,1,3\n\
          withdrawal,1,4,\n\
          mystery,1,5,1\n\
          withdrawal,1,6,3\n\
          deposit,1,7,0.0001\n");
    assert_accounts(
        &output,
        "client,available,held,total,locked\n1,2.0001,0.0000,2.0001,false\n",
    );
    let warnings = String::from_utf8_lossy(&output.stderr);
    assert!(
        warnings.contains("invalid input: invalid amount"),
        "{warnings}"
    );
    assert_eq!(warnings.matches("invalid input: missing amount").count(), 2);
    assert!(
        warnings.contains("invalid input: unknown transaction type"),
        "{warnings}"
    );
    assert!(
        warnings.contains("transaction rejected: InsufficientFunds"),
        "{warnings}"
    );
    assert_eq!(warnings.lines().count(), 5);
}

#[test]
fn malformed_rows_are_skipped_before_processing_later_valid_rows() {
    let output = run(b"type,client,tx,amount\n\
          deposit,1,1,2\n\
          deposit,not-a-client,2,5\n\
          deposit,1,3,3\n");
    assert_accounts(
        &output,
        "client,available,held,total,locked\n1,5.0000,0.0000,5.0000,false\n",
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid input:"));
}

#[test]
fn invalid_utf8_rows_are_skipped_before_processing_later_valid_rows() {
    let output = run(b"type,client,tx,amount\n\
          deposit,1,1,2\n\
          deposit,1,2,\xff\n\
          deposit,1,3,3\n");
    assert_accounts(
        &output,
        "client,available,held,total,locked\n1,5.0000,0.0000,5.0000,false\n",
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("invalid input:"));
}

#[test]
fn empty_inputs_write_only_the_output_header() {
    for input in [b"".as_slice(), b"type,client,tx,amount\n".as_slice()] {
        let output = run(input);
        assert_accounts(&output, "client,available,held,total,locked\n");
        assert!(output.stderr.is_empty());
    }
}

#[test]
fn usage_errors_exit_with_code_two() {
    for args in [&[][..], &["first.csv", "second.csv"][..]] {
        let output = Command::new(env!("CARGO_BIN_EXE_toy-payments-engine"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("usage:"));
    }
}

#[test]
fn missing_input_exits_with_code_one() {
    let input = InputFile::new(b"");
    let missing = input.0.with_extension("missing");
    assert!(!missing.exists());
    let output = Command::new(env!("CARGO_BIN_EXE_toy-payments-engine"))
        .arg(missing)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("cannot open"));
}

#[test]
fn warnings_identify_csv_rows_with_lf_and_crlf_input() {
    for line_ending in ["\n", "\r\n"] {
        let input = "type,client,tx,amount\n\
                     \n\
                     deposit,1,1,2\n\
                     dispute,1,1,\"unused\n\
                     amount\"\n\
                     \n\
                     resolve,1,1\n\
                     deposit,1,2,bad\n\
                     withdrawal,1,3,3\n\
                     deposit,1,4,3\n"
            .replace('\n', line_ending);
        let output = run(input.as_bytes());
        assert_accounts(
            &output,
            "client,available,held,total,locked\n1,5.0000,0.0000,5.0000,false\n",
        );
        let warnings = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            warnings.lines().collect::<Vec<_>>(),
            [
                "warning: row 5: invalid input: invalid amount",
                "warning: row 6: transaction rejected: InsufficientFunds",
            ],
            "line ending {line_ending:?}: {warnings}"
        );
    }
}
