// SPDX-License-Identifier: CC0-1.0

//! The BUDGET a budget association names, resolved against the records of the service that
//! owns budgets.
//!
//! A budget is not this service's record: `BudgetDetail` carries a name and nothing else, and
//! the budget that name identifies lives in AWS Budgets, keyed there by the account it belongs
//! to and that name. So a request that asks this service to record an association to a budget
//! names a resource of ANOTHER service, and the association is only a real reference if that
//! service holds the budget: a name no budget of the caller's account answers to is a dangling
//! reference, which is why the association is refused rather than stored.
//!
//! Those records are reached through the SAME shared engine this service's own store lives in,
//! so what is read here is the very record `budgets:CreateBudget` wrote and
//! `budgets:DescribeBudget` reports — including the deletion that service's own clock owes a
//! budget past its end date, which [`::service_com_amazonaws_budgets_awsbudgetservicegateway::state::store_at`]
//! materialises on every observation of that store. Nothing here keeps a second copy of a
//! budget, mints one, or decides on its own what a budget name resolves to.
//!
//! LOCK ORDER: the budgets store is taken on its own and its guard released before this
//! service's own store is locked, so no two stores are held at once — resolve the name BEFORE
//! locking this service's state.

use std::time::SystemTime;

use ::service_com_amazonaws_budgets_awsbudgetservicegateway::state as budgets_state;

/// Whether the caller's account holds a budget called `budget_name` in AWS Budgets, as that
/// service's own single-budget read resolves one at `now`.
///
/// `None` when this engine carries no budget records to resolve against at all — the same
/// condition [`crate::state::service_state`] answers `None` for, which is unreachable in the
/// assembled emulator and which a handler answers with the same modelled server error rather
/// than with an association nothing backs.
///
/// Every request this emulator serves is signed for the one account it answers for
/// ([`::engine::emulator_account_id`]), which is the account half of a budget's identity
/// there, so that is the account a named budget is resolved in.
pub fn account_holds_budget<Eng: Send + Sync + 'static>(
    engine: &Eng,
    budget_name: &str,
    now: SystemTime,
) -> Option<bool> {
    let budgets = budgets_state::service_state(engine)?;
    // The owning service's own door into its store: a budget whose deletion its clock has
    // already made due is gone here exactly as it is gone from `DescribeBudget`.
    let held = budgets_state::store_at(&budgets, now);
    let key = (
        ::engine::emulator_account_id().to_string(),
        budget_name.to_string(),
    );
    Some(held.budgets.contains_key(&key))
}

/// The sentence a request naming a budget AWS Budgets does not hold is refused with: the name
/// the request carried, and the one fact a caller needs — that no such budget exists.
///
/// Recorded wording, whose only variable part is the budget name copied verbatim from the
/// request; the error it is carried by is the modelled `ResourceNotFoundException` (HTTP 400).
pub fn budget_not_found_message(budget_name: &str) -> String {
    format!("Unable to get budget: {budget_name} - the budget doesn't exist.")
}
