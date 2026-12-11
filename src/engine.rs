use crate::amount::Amount;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Identifies a client, who has exactly one asset account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ClientId(pub u16);

impl std::fmt::Display for ClientId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// Identifies a transaction. Ids are globally unique, but not ordered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TxId(pub u32);

impl std::fmt::Display for TxId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// A client transaction or dispute event to process.
pub struct Transaction {
    pub client: ClientId,
    pub tx: TxId,
    pub kind: TxKind,
}

/// The operation to perform, with an amount for deposits and withdrawals.
pub enum TxKind {
    Deposit(Amount),
    Withdrawal(Amount),
    Dispute,
    Resolve,
    Chargeback,
}

/// Why a transaction was rejected. A rejected transaction changes no balance.
#[derive(Debug, PartialEq, Eq)]
pub enum TxError {
    NonPositiveAmount,
    Locked,
    DuplicateTx,
    InsufficientFunds,
    UnknownDeposit,
    WrongClient,
    WrongDisputeState,
    Overflow,
}

/// A client's available funds, held funds, and lock status.
#[derive(Default)]
pub struct Account {
    pub available: Amount,
    pub held: Amount,
    pub locked: bool,
}

impl Account {
    /// Available and held funds together.
    pub fn total(&self) -> Amount {
        Amount(self.available.0 + self.held.0)
    }

    /// Adds the changes to available and held funds, unless a balance or the
    /// total would overflow.
    fn apply(&mut self, available: i64, held: i64) -> Result<(), TxError> {
        let available = self.available.0.checked_add(available);
        let held = self.held.0.checked_add(held);
        let (Some(available), Some(held)) = (available, held) else {
            return Err(TxError::Overflow);
        };
        available.checked_add(held).ok_or(TxError::Overflow)?;
        self.available = Amount(available);
        self.held = Amount(held);
        Ok(())
    }
}

/// The current dispute status of a deposit.
#[derive(PartialEq, Eq)]
enum DepositState {
    Undisputed,
    Disputed,
    ChargedBack,
}

/// A successful deposit retained for later dispute handling.
struct Deposit {
    client: ClientId,
    amount: Amount,
    state: DepositState,
}

/// Applies transactions and tracks client accounts and deposits.
#[derive(Default)]
pub struct Engine {
    /// Sorted by client id, so the output order is stable.
    pub accounts: BTreeMap<ClientId, Account>,
    /// Only deposits are kept, because only deposits can be disputed.
    deposits: HashMap<TxId, Deposit>,
}

impl Engine {
    pub fn process(&mut self, t: Transaction) -> Result<(), TxError> {
        // Any well-formed transaction creates its client's account, even if rejected.
        let account = self.accounts.entry(t.client).or_default();

        // Locked accounts reject all further transactions; full freeze.
        if account.locked {
            return Err(TxError::Locked);
        }

        if let TxKind::Deposit(amount) | TxKind::Withdrawal(amount) = t.kind {
            if amount.0 <= 0 {
                return Err(TxError::NonPositiveAmount);
            }

            // Withdrawal ids aren't stored, so only clashes with deposits are caught.
            if self.deposits.contains_key(&t.tx) {
                return Err(TxError::DuplicateTx);
            }
        }

        match t.kind {
            TxKind::Deposit(amount) => {
                account.apply(amount.0, 0)?;
                let deposit = Deposit {
                    client: t.client,
                    amount,
                    state: DepositState::Undisputed,
                };
                self.deposits.insert(t.tx, deposit);
            }
            TxKind::Withdrawal(amount) => {
                if account.available < amount {
                    return Err(TxError::InsufficientFunds);
                }
                account.apply(-amount.0, 0)?;
            }
            // A dispute may push available funds below zero, if the client
            // already withdrew the deposit.
            TxKind::Dispute => {
                let deposit =
                    find_deposit_in_state(&mut self.deposits, &t, DepositState::Undisputed)?;
                account.apply(-deposit.amount.0, deposit.amount.0)?;
                deposit.state = DepositState::Disputed;
            }
            TxKind::Resolve => {
                let deposit =
                    find_deposit_in_state(&mut self.deposits, &t, DepositState::Disputed)?;
                account.apply(deposit.amount.0, -deposit.amount.0)?;
                deposit.state = DepositState::Undisputed;
            }
            TxKind::Chargeback => {
                let deposit =
                    find_deposit_in_state(&mut self.deposits, &t, DepositState::Disputed)?;
                account.apply(0, -deposit.amount.0)?;
                account.locked = true;
                deposit.state = DepositState::ChargedBack;
            }
        }
        Ok(())
    }
}

fn find_deposit_in_state<'a>(
    deposits: &'a mut HashMap<TxId, Deposit>,
    t: &Transaction,
    expected_state: DepositState,
) -> Result<&'a mut Deposit, TxError> {
    let deposit = deposits.get_mut(&t.tx).ok_or(TxError::UnknownDeposit)?;
    if deposit.client != t.client {
        return Err(TxError::WrongClient);
    }
    if deposit.state != expected_state {
        return Err(TxError::WrongDisputeState);
    }
    Ok(deposit)
}
