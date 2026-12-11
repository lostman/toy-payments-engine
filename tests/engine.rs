use toy_payments_engine::amount::Amount;
use toy_payments_engine::engine::TxKind::{Chargeback, Deposit, Dispute, Resolve, Withdrawal};
use toy_payments_engine::engine::{ClientId, Engine, Transaction, TxError, TxId, TxKind};

fn amount(value: &str) -> Amount {
    value.parse().unwrap()
}

fn tx(client: u16, id: u32, kind: TxKind) -> Transaction {
    Transaction {
        client: ClientId(client),
        tx: TxId(id),
        kind,
    }
}

fn assert_account(
    engine: &Engine,
    client: u16,
    available: &str,
    held: &str,
    total: &str,
    locked: bool,
) {
    let account = &engine.accounts[&ClientId(client)];
    assert_eq!(
        (
            account.available,
            account.held,
            account.total(),
            account.locked
        ),
        (amount(available), amount(held), amount(total), locked),
        "client {client}"
    );
}

#[test]
fn deposits_and_withdrawals_are_isolated_by_client() {
    let mut engine = Engine::default();
    engine.process(tx(2, 90, Deposit(amount("7.5")))).unwrap();
    engine.process(tx(1, 4, Deposit(amount("2")))).unwrap();
    engine.process(tx(2, 2, Deposit(amount("0.0001")))).unwrap();
    engine
        .process(tx(1, 8, Withdrawal(amount("1.25"))))
        .unwrap();

    assert_account(&engine, 1, "0.75", "0", "0.75", false);
    assert_account(&engine, 2, "7.5001", "0", "7.5001", false);
}

#[test]
fn withdrawals_require_available_funds_and_cannot_spend_held_funds() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("8")))).unwrap();
    engine.process(tx(1, 2, Deposit(amount("2")))).unwrap();
    engine.process(tx(1, 1, Dispute)).unwrap();

    assert_eq!(
        engine.process(tx(1, 3, Withdrawal(amount("3")))),
        Err(TxError::InsufficientFunds)
    );
    assert_account(&engine, 1, "2", "8", "10", false);

    engine.process(tx(1, 4, Withdrawal(amount("2")))).unwrap();
    assert_eq!(
        engine.process(tx(1, 5, Withdrawal(amount("0.0001")))),
        Err(TxError::InsufficientFunds)
    );
    assert_account(&engine, 1, "0", "8", "8", false);

    assert_eq!(
        engine.process(tx(2, 6, Withdrawal(amount("1")))),
        Err(TxError::InsufficientFunds)
    );
    assert_account(&engine, 2, "0", "0", "0", false);
}

#[test]
fn nonpositive_amounts_leave_balances_unchanged() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("5")))).unwrap();
    let mut id = 2;

    for units in [0, -1, i64::MIN] {
        for kind in [Deposit(Amount(units)), Withdrawal(Amount(units))] {
            assert_eq!(
                engine.process(tx(1, id, kind)),
                Err(TxError::NonPositiveAmount)
            );
            assert_account(&engine, 1, "5", "0", "5", false);
            id += 1;
        }
    }
}

#[test]
fn disputes_can_be_resolved_and_opened_again() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();

    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "10", "10", false);
    engine.process(tx(1, 1, Resolve)).unwrap();
    assert_account(&engine, 1, "10", "0", "10", false);
    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "10", "10", false);
}

#[test]
fn spent_deposit_can_be_disputed_resolved_and_charged_back() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();
    engine.process(tx(1, 2, Withdrawal(amount("8")))).unwrap();

    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "-8", "10", "2", false);
    engine.process(tx(1, 1, Resolve)).unwrap();
    assert_account(&engine, 1, "2", "0", "2", false);
    engine.process(tx(1, 1, Dispute)).unwrap();
    engine.process(tx(1, 1, Chargeback)).unwrap();
    assert_account(&engine, 1, "-8", "0", "-8", true);
}

#[test]
fn chargeback_removes_only_disputed_funds() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();
    engine.process(tx(1, 2, Deposit(amount("5")))).unwrap();
    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "5", "10", "15", false);

    engine.process(tx(1, 1, Chargeback)).unwrap();
    assert_account(&engine, 1, "5", "0", "5", true);
}

#[test]
fn locked_accounts_reject_every_kind_of_event() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();
    engine.process(tx(1, 2, Deposit(amount("5")))).unwrap();
    engine.process(tx(1, 1, Dispute)).unwrap();
    engine.process(tx(1, 2, Dispute)).unwrap();
    engine.process(tx(1, 1, Chargeback)).unwrap();

    for (id, kind) in [
        (3, Deposit(amount("1"))),
        (4, Withdrawal(amount("1"))),
        (2, Dispute),
        (2, Resolve),
        (2, Chargeback),
    ] {
        assert_eq!(engine.process(tx(1, id, kind)), Err(TxError::Locked));
        assert_account(&engine, 1, "0", "5", "5", true);
    }
}

#[test]
fn unknown_deposit_references_are_rejected() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("5")))).unwrap();

    for kind in [Dispute, Resolve, Chargeback] {
        assert_eq!(
            engine.process(tx(1, 999, kind)),
            Err(TxError::UnknownDeposit)
        );
        assert_account(&engine, 1, "5", "0", "5", false);
    }
}

#[test]
fn another_clients_deposit_cannot_be_modified() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();

    for kind in [Dispute, Resolve, Chargeback] {
        assert_eq!(engine.process(tx(2, 1, kind)), Err(TxError::WrongClient));
        assert_account(&engine, 1, "10", "0", "10", false);
        assert_account(&engine, 2, "0", "0", "0", false);
    }

    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "10", "10", false);
}

#[test]
fn invalid_dispute_transitions_leave_state_unchanged() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();

    for kind in [Resolve, Chargeback] {
        assert_eq!(
            engine.process(tx(1, 1, kind)),
            Err(TxError::WrongDisputeState)
        );
        assert_account(&engine, 1, "10", "0", "10", false);
    }

    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_eq!(
        engine.process(tx(1, 1, Dispute)),
        Err(TxError::WrongDisputeState)
    );
    assert_account(&engine, 1, "0", "10", "10", false);

    engine.process(tx(1, 1, Resolve)).unwrap();
    assert_eq!(
        engine.process(tx(1, 1, Resolve)),
        Err(TxError::WrongDisputeState)
    );
    assert_account(&engine, 1, "10", "0", "10", false);
    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "10", "10", false);
}

#[test]
fn concurrent_disputes_use_the_referenced_deposits_amount() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();
    engine.process(tx(1, 2, Deposit(amount("5")))).unwrap();
    engine.process(tx(1, 1, Dispute)).unwrap();
    engine.process(tx(1, 2, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "15", "15", false);

    engine.process(tx(1, 1, Resolve)).unwrap();
    assert_account(&engine, 1, "10", "5", "15", false);
    engine.process(tx(1, 2, Chargeback)).unwrap();
    assert_account(&engine, 1, "10", "0", "10", true);
}

#[test]
fn deposit_id_collisions_do_not_overwrite_the_original() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("5")))).unwrap();

    for kind in [Deposit(amount("50")), Withdrawal(amount("1"))] {
        assert_eq!(engine.process(tx(1, 1, kind)), Err(TxError::DuplicateTx));
    }
    assert_eq!(
        engine.process(tx(2, 1, Deposit(amount("50")))),
        Err(TxError::DuplicateTx)
    );
    assert_account(&engine, 2, "0", "0", "0", false);

    engine.process(tx(1, 1, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "5", "5", false);
}

#[test]
fn deposit_overflow_does_not_change_balances_or_record_the_deposit() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(Amount(i64::MAX)))).unwrap();

    assert_eq!(
        engine.process(tx(1, 2, Deposit(amount("0.0001")))),
        Err(TxError::Overflow)
    );
    assert_account(
        &engine,
        1,
        "922337203685477.5807",
        "0",
        "922337203685477.5807",
        false,
    );
    assert_eq!(
        engine.process(tx(1, 2, Dispute)),
        Err(TxError::UnknownDeposit)
    );

    engine
        .process(tx(1, 3, Withdrawal(amount("0.0001"))))
        .unwrap();
    engine.process(tx(1, 2, Deposit(amount("0.0001")))).unwrap();
    assert_account(
        &engine,
        1,
        "922337203685477.5807",
        "0",
        "922337203685477.5807",
        false,
    );
}

#[test]
fn deposit_checks_total_overflow_when_available_balance_would_fit() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(Amount(i64::MAX)))).unwrap();
    engine.process(tx(1, 1, Dispute)).unwrap();

    assert_eq!(
        engine.process(tx(1, 2, Deposit(amount("0.0001")))),
        Err(TxError::Overflow)
    );
    assert_account(
        &engine,
        1,
        "0",
        "922337203685477.5807",
        "922337203685477.5807",
        false,
    );
    engine.process(tx(1, 1, Resolve)).unwrap();
    assert_eq!(
        engine.process(tx(1, 2, Dispute)),
        Err(TxError::UnknownDeposit)
    );
    assert_account(
        &engine,
        1,
        "922337203685477.5807",
        "0",
        "922337203685477.5807",
        false,
    );
}

#[test]
fn held_overflow_does_not_advance_the_dispute_state() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(Amount(i64::MAX)))).unwrap();
    engine
        .process(tx(1, 2, Withdrawal(Amount(i64::MAX))))
        .unwrap();
    engine.process(tx(1, 1, Dispute)).unwrap();
    engine.process(tx(1, 3, Deposit(amount("0.0001")))).unwrap();

    assert_eq!(engine.process(tx(1, 3, Dispute)), Err(TxError::Overflow));
    assert_account(
        &engine,
        1,
        "-922337203685477.5806",
        "922337203685477.5807",
        "0.0001",
        false,
    );

    engine.process(tx(1, 1, Resolve)).unwrap();
    engine.process(tx(1, 3, Dispute)).unwrap();
    assert_account(&engine, 1, "0", "0.0001", "0.0001", false);
}

#[test]
fn withdrawals_are_not_disputable() {
    let mut engine = Engine::default();
    engine.process(tx(1, 1, Deposit(amount("10")))).unwrap();
    engine.process(tx(1, 2, Withdrawal(amount("2")))).unwrap();

    for kind in [Dispute, Resolve, Chargeback] {
        assert_eq!(engine.process(tx(1, 2, kind)), Err(TxError::UnknownDeposit));
        assert_account(&engine, 1, "8", "0", "8", false);
    }
}
