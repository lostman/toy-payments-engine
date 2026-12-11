//! Usage: `toy-payments-engine transactions.csv > result.csv`
//!
//! Reads transactions one row at a time, applies them to client accounts, and
//! prints the final accounts as CSV. Rows that are invalid or rejected are
//! reported on stderr and skipped. Exit code: 0 ok, 1 I/O error, 2 bad usage.

use std::error::Error;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::Deserialize;

use toy_payments_engine::amount::Amount;
use toy_payments_engine::engine::{ClientId, Engine, Transaction, TxId, TxKind};

/// One row of input.
#[derive(Deserialize)]
struct Row<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    client: ClientId,
    tx: TxId,
    amount: Option<&'a str>,
}

impl Row<'_> {
    fn transaction(&self) -> Result<Transaction, &'static str> {
        // only deposits and withdrawals specify the amount
        let amount = || self.amount.ok_or("missing amount")?.parse::<Amount>();
        let kind = match self.kind {
            "deposit" => TxKind::Deposit(amount()?),
            "withdrawal" => TxKind::Withdrawal(amount()?),
            "dispute" => TxKind::Dispute,
            "resolve" => TxKind::Resolve,
            "chargeback" => TxKind::Chargeback,
            _ => return Err("unknown transaction type"),
        };
        Ok(Transaction {
            client: self.client,
            tx: self.tx,
            kind,
        })
    }
}

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [path] = args.as_slice() else {
        eprintln!("usage: toy-payments-engine <transactions.csv>");
        return ExitCode::from(2);
    };
    match run(path) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Reads and processes a transaction CSV, then writes final account balances to stdout.
fn run(path: &Path) -> Result<(), Box<dyn Error>> {
    let file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut reader = csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(file);
    let csv_headers = reader.byte_headers()?.clone();
    let mut csv_record = csv::ByteRecord::new();
    let mut engine = Engine::default();
    let mut warnings = BufWriter::new(io::stderr().lock());

    while reader.read_byte_record(&mut csv_record)? {
        let row_number = csv_record.position().map_or(0, |p| p.record() + 1);

        let transaction = match parse_transaction(&csv_record, &csv_headers) {
            Ok(transaction) => transaction,
            Err(reason) => {
                let _ = writeln!(
                    warnings,
                    "warning: row {row_number}: invalid input: {reason}"
                );
                continue;
            }
        };

        if let Err(reason) = engine.process(transaction) {
            let _ = writeln!(
                warnings,
                "warning: row {row_number}: transaction rejected: {reason:?}"
            );
        }
    }

    let mut output = csv::Writer::from_writer(io::stdout().lock());
    output.write_record(["client", "available", "held", "total", "locked"])?;
    for (client, account) in &engine.accounts {
        output.write_record([
            client.to_string(),
            account.available.to_string(),
            account.held.to_string(),
            account.total().to_string(),
            account.locked.to_string(),
        ])?;
    }
    output.flush()?;
    Ok(())
}

/// Parses one CSV record into a transaction.
fn parse_transaction(
    record: &csv::ByteRecord,
    headers: &csv::ByteRecord,
) -> Result<Transaction, Box<dyn Error>> {
    let row: Row<'_> = record.deserialize(Some(headers))?;
    Ok(row.transaction()?)
}
