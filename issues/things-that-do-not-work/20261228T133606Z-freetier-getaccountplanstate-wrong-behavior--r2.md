Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: d53f3956d4868669761d9c18f6140b4c252eaec1

# state.rs's module header contradicts the store it documents: a reporting operation does write, the store holds four collections, and the service has four other operations

_Filed: 2026-12-28T13:36:05Z_
_Operation: GetAccountPlanState | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d53f3956d4868669761d9c18f6140b4c252eaec1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The header of `src/state.rs` is this crate's description of the one store every handler reads, and three of its statements are contradicted by the code and the docs in the same file:

1. It says only `UpgradeAccountPlan` mutates the store, and closes with "a reporting operation serves a read without writing anything". But `GetAccountPlanState`'s handler calls `settled_plan`, which takes `&mut self` and calls `AccountPlan::settle`, writing `plan_status` — and `settle`'s own doc in the same file says the opposite of the header: "This is the only write a reporting operation performs". So the header denies the one reporting write the rest of the file documents and the handler performs; a reader of the header concludes `GetAccountPlanState` never touches the store.
2. It says the store "holds three collections keyed by account id" and then enumerates FOUR bullets (`plans`, `activities`, `usages`, `vetted_payment_instruments`), which is the same four fields the struct declares and `Default` constructs.
3. The `vetted_payment_instruments` field doc says "none of its three other operations reads this", while this service binds FIVE operations (the five wired in `service.rs`), so `UpgradeAccountPlan` has FOUR other operations, not three.

Nothing on the wire changes, but the header is the census the next change to this store is made against: it already miscounts both the store's own collections and the service's own surface, and it denies the write that `GetAccountPlanState` performs — which is exactly the invariant ("a read never changes what a later caller sees") a future change would be checked against.

## Evidence

Header claim that only the plan-writing operation mutates, services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:5-8:
  "//! Free Tier has no \"create\" API: everything it reports is account-scoped data\n//! the account already has, so this store holds three collections keyed by\n//! account id and every handler reads (or, for `UpgradeAccountPlan`, mutates)\n//! them:"
and state.rs:36-38: "//! `activities` and `usages` are part of the store's initial value\n//! ([`Default`]), so a reporting operation serves a read without writing\n//! anything."

The same file's own contradicting doc, state.rs:268-269 (on `AccountPlan::settle`):
  "/// This is the only write a reporting operation performs, and it is owed at\n/// the same instant regardless of the call that observes it."
and the write itself, state.rs:618-621:
  "pub fn settled_plan(&mut self, account_id: &str, now: DateTime) -> Option<AccountPlan> {\n        let plan = self.plans.get_mut(account_id)?;\n        plan.settle(now);"
reached from the reporting handler, src/ops/get_account_plan_state.rs:186-190:
  "let mut store = state.lock();\n            // The account's own record, with the expiry the clock already made\n            // due materialised. ...\n            match store.settled_plan(account_id, crate::state::now()) {"

Four collections, not three — state.rs:10,16,20,22 enumerate `plans`, `activities`, `usages`, `vetted_payment_instruments`, and the struct declares all four, state.rs:559-576:
  "pub plans: HashMap<String, AccountPlan>," / "pub activities: HashMap<String, Vec<Activity>>," / "pub usages: HashMap<String, Vec<UsageRecord>>," / "pub vetted_payment_instruments: HashSet<String>,"

Four other operations, not three — state.rs:568-570:
  "/// A payment instrument is established outside this service — Free Tier\n    /// models no operation that adds one, and none of its three other\n    /// operations reads this"
against the five operations this service wires, src/service.rs:209-213:
  "get_account_activity::GetAccountActivity,\n            get_account_plan_state::GetAccountPlanState,\n            get_free_tier_usage::GetFreeTierUsage,\n            list_account_activities::ListAccountActivities,\n            upgrade_account_plan::UpgradeAccountPlan,"

Test coverage: `tests/all/account_plan_window.rs` drives the settle-on-read behaviour over the wire (`the_free_window_is_entered_only_while_it_is_open`, which asserts the expiry a read materialises), and `src/service.rs`'s own test re-derives the five-operation surface from the model — so both facts the header miscounts are already pinned elsewhere in the crate, only the header disagrees.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/state.rs:5-8 and :36-38 — the header says the store holds three collections and that only `UpgradeAccountPlan` mutates, a reporting operation "serves a read without writing anything".
2. Count the bullets that follow at state.rs:10, :16, :20, :22 and the struct fields at state.rs:559-576 — four collections, not three.
3. Read state.rs:618-621 (`settled_plan` takes `&mut self` and calls `plan.settle(now)`) and state.rs:268 ("This is the only write a reporting operation performs"), then src/ops/get_account_plan_state.rs:186-190, where the reporting handler calls it — the reporting path does write.
4. Read state.rs:568-570 ("none of its three other operations reads this") against src/service.rs:209-213, which wires five operations — `UpgradeAccountPlan` has four other operations.
