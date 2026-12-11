# Toy payments engine

Reads transactions from a CSV file and writes final account balances to stdout.

## Run

```sh
cargo run -- transactions.csv > result.csv
```

## Design decisions

- The binary handles CSV parsing, warnings, and output. The library handles money
  and transaction rules.
- Money is stored as an `i64` number of 0.0001 units to avoid floating-point
  rounding. Output always has four decimal places.
- Balance changes use checked arithmetic. The total is calculated from available
  and held funds rather than stored separately.
- CSV records are processed one at a time, in file order. Accounts and deposits
  remain in memory so later events can reference earlier deposits.
- Accounts use a `BTreeMap` for stable output order. Deposits use a `HashMap` for
  lookup by transaction ID.
- Client and transaction IDs have separate types to avoid mixing them up.
- Deposits track an explicit dispute state. Balance changes must succeed before
  that state is updated.

## Assumptions and behavior

- New transaction IDs are assumed to be globally unique.
- Deposits and withdrawals must have positive amounts.
- Only deposits can be disputed. References must belong to the same client and
  have the required dispute state.
- A spent deposit can still be disputed, so negative balances are allowed.
- A successful chargeback permanently freezes the account. Every subsequent
  event for that account is rejected, including dispute settlement.
- A client's account is created when a parsed transaction first references it,
  even if the transaction is rejected.

## Error handling

Invalid rows and rejected transactions produce warnings on stderr and are
skipped. Input/output failures stop the program with a nonzero exit code.
Diagnostic numbers count CSV rows, including the header, rather than physical
text lines.

## Tests

```sh
cargo test --all-targets
```

Tests cover money parsing, dispute transitions, locking, overflow, and the CSV
interface. The included `transactions.csv` and `accounts.csv` form a regression
test.
