Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: f71388ceef4c1429a2f7fd1482620b1f51a9df30

# plan_mut reads its own clock and documents the record it creates as "the plan an account is on before it has ever been upgraded", a state the store says no account holds

_Filed: 2026-12-31T07:05:53Z_
_Operation: UpgradeAccountPlan | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f71388ceef4c1429a2f7fd1482620b1f51a9df30`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpgradeAccountPlan` is the one operation that establishes an account's plan record, and it does so through `ComAmazonawsFreetierAwsfreetierserviceState::plan_mut`. Two statements of this crate contradict the code around that creation.

1. **The instant.** The handler captures ONE instant for the whole call (`let now = crate::state::now();`) and threads it into `plan.settle(now)` and `plan.upgrade_to(target, now)`, with the comment "The plan the clock already moved is what this call starts from." But `plan_mut` takes no instant: it calls `AccountPlan::free(account_id, now())`, a SECOND reading of the clock. So on the one call that both CREATES and settles a plan, the `accountPlanExpirationDate` the record is given (`now.secs() + FREE_PLAN_WINDOW_DAYS * DAY`) is anchored to a different instant from the one the same response's `accountPlanStatus` was settled and reported against. The store's sibling accessor on the same field does it the other way round — `settled_plan(&mut self, account_id: &str, now: DateTime)` is handed the caller's instant — so the two plan accessors of one struct disagree about where the instant comes from, and the convention the rest of the file follows is broken in the one place that mints the window.

2. **What the created record is documented to BE.** `AccountPlan::free`'s doc calls it "The plan an account is on before it has ever been upgraded: the free plan, active, with its credit balance and the instant it expires." The store's `Default` doc, in the same file, says the opposite of the same account: it holds "NO account-plan record", and "until then `GetAccountPlanState` reports the modelled not-found error rather than a plan nothing stored." So the crate documents a FREE/ACTIVE plan as the plan an un-upgraded account is on, while the only reader of plan state answers that same account `ResourceNotFoundException` and never reports it. One of the two sentences describes a state the code never has.

Nothing on the wire changes for a caller that upgrades first, which is why this is LOW; but these are the two sentences the next change to the plan record is made against — the one that says where the call's instant comes from, and the one that says what an un-upgraded account holds.

## Evidence

The handler's single instant, services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/upgrade_account_plan.rs:208-210:
```
        let account_id = crate::state::caller_account_id();
        let now = crate::state::now();
        let mut store = state.lock();
```
and upgrade_account_plan.rs:226-231, where the creation happens WITHOUT it:
```
        // The plan this call writes, established on the free plan when the
        // account holds none: moving an account onto a plan is the mutation the
        // caller asked for, and this is the one operation allowed to make it.
        let plan = store.plan_mut(account_id);
        // The plan the clock already moved is what this call starts from.
        plan.settle(now);
```

The second clock read, src/state.rs:630-634:
```
    pub fn plan_mut(&mut self, account_id: &str) -> &mut AccountPlan {
        self.plans
            .entry(account_id.to_string())
            .or_insert_with(|| AccountPlan::free(account_id, now()))
    }
```
against the sibling accessor that IS handed the caller's instant, state.rs:618-622:
```
    pub fn settled_plan(&mut self, account_id: &str, now: DateTime) -> Option<AccountPlan> {
        let plan = self.plans.get_mut(account_id)?;
        plan.settle(now);
        Some(plan.clone())
    }
```
and the window that instant fixes, state.rs:247-261:
```
    /// The plan an account is on before it has ever been upgraded: the free
    /// plan, active, with its credit balance and the instant it expires.
    pub fn free(account_id: &str, now: DateTime) -> Self {
...
            expiration_date: Some(DateTime::from_secs(
                now.secs() + FREE_PLAN_WINDOW_DAYS * DAY,
            )),
```

The contradicting statement about the same account, state.rs:580-586:
```
    /// The store's initial value: the activity catalog and the usage records the
    /// account can report, and NO account-plan record.
    ///
    /// An account holds account-plan data only once
    /// [`crate::ops::upgrade_account_plan`] — the service's one plan-writing
    /// operation — has established it; until then `GetAccountPlanState` reports
    /// the modelled not-found error rather than a plan nothing stored.
```
and the reader that implements it, src/ops/get_account_plan_state.rs:190-193:
```
            match store.settled_plan(account_id, crate::state::now()) {
                Some(plan) => plan,
                None => return Err(missing_plan_data(account_id)),
            }
```

Test coverage that must stay unchanged: `tests/all/wire_contract.rs::an_account_with_no_plan_data_is_told_so_and_stays_that_way` and `::an_established_plan_is_reported_by_the_same_read_that_was_refused` pin the not-found answer and the post-upgrade read; `tests/all/account_plan_window.rs::the_free_window_is_entered_only_while_it_is_open` pins that an accepted upgrade's expiry is the one the store already held (`expires_at.map(|instant| instant.secs())`) — i.e. it only exercises rows whose record already exists, so the newly-minted window's instant is pinned by nothing.

## Steps to Reproduce

1. Open services/service-com-amazonaws-freetier-awsfreetierservice/src/ops/upgrade_account_plan.rs and read lines 208-210: the handler captures one instant, `now`, for the whole call.
2. Read lines 226-231 of the same file: `store.plan_mut(account_id)` is called without that instant, immediately above the comment "The plan the clock already moved is what this call starts from."
3. Open src/state.rs:630-634: `plan_mut` takes no `now` and calls `AccountPlan::free(account_id, now())` — a second clock read — while the sibling accessor `settled_plan` (state.rs:618-622) takes `now: DateTime` from its caller.
4. Conclude that on a first-ever `UpgradeAccountPlan` call the `accountPlanExpirationDate` stored (state.rs:258-260) is computed from a different instant than the `accountPlanStatus` the same response reports (settled at line 231 / 244 with the handler's `now`).
5. Read AccountPlan::free's doc, state.rs:247-248 ("The plan an account is on before it has ever been upgraded"), against the store's Default doc, state.rs:580-586 ("NO account-plan record" ... "until then `GetAccountPlanState` reports the modelled not-found error") and the handler at get_account_plan_state.rs:190-193 — the plan the crate says an un-upgraded account is on is never reported for such an account.
