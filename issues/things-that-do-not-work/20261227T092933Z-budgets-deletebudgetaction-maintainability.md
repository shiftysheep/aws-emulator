Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: 76ff8406b0469f2304631dabb9d126a811c54a13

# DeleteBudgetAction re-implements the "resolve an action by id, then materialise its owed settle" pair that find_action_mut already is

_Filed: 2026-12-27T09:29:33Z_
_Operation: DeleteBudgetAction | Class: maintainability_

> _Note: this issue was identified against the code base at commit `76ff8406b0469f2304631dabb9d126a811c54a13`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::find_action_mut` is the crate's single home for resolving a budget action by `ActionId` and materialising the settle the clock had already made due before the caller reads its status — every other action handler goes through it (`describe_budget_action.rs:219`, `describe_budget_action_histories.rs:238`, `update_budget_action.rs:290`, `execute_budget_action.rs:234`). `DeleteBudgetAction` writes the same two steps out again inline, because it needs the POSITION in order to remove the entry and `find_action_mut` hands back only a `&mut StoredAction`.

Its own comment names the helper it is restating, so the duplication is acknowledged rather than accidental. The two copies can drift: a condition added to the shared lookup (or to the order of lookup vs. settle) would be picked up by the four handlers that call it and silently missed by the delete path, which is the one path that then decides the `ResourceLockedException` and removes the record.

A fix is confined to the crate's own state module (an index-returning sibling of `find_action_mut`, used by the delete path) and changes no response and no existing test.

## Evidence

The shared home — services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/state.rs:524-535:
  "/// The action of `stored` that `action_id` names, with any settle the clock has already
   /// made due materialised ([`StoredAction::settle_due`]), or `None` when the budget
   /// holds no such action ..."
  `pub fn find_action_mut<'a>(stored: &'a mut StoredBudget, action_id: &str, now: SystemTime) -> Option<&'a mut StoredAction> {`
  `    let found = find_action_unsettled_mut(stored, action_id)?;`
  `    found.settle_due(now);`
  `    Some(found)`
  `}`
with src/state.rs:550-553: `stored.actions.iter_mut().find(|held| held.action.action_id == action_id)`

The second copy — src/ops/delete_budget_action.rs:216-231:
  `let index = stored`
  `    .actions`
  `    .iter()`
  `    .position(|held| held.action.action_id == input.action_id)`
  `    .ok_or_else(|| { ... })?;`
  `// Materialise a settle the clock had already made due, so the status this call`
  `// decides from is the one the action already carried — the same lookup rule the`
  `// read paths follow through [`crate::state::find_action_mut`].`
  `stored.actions[index].settle_due(now);`

Call sites of the shared helper, for contrast: src/ops/describe_budget_action.rs:219, src/ops/describe_budget_action_histories.rs:238, src/ops/update_budget_action.rs:290, src/ops/execute_budget_action.rs:234.

Existing tests that cover both sides and must keep passing unchanged: tests/all/budget_action_lifecycle.rs (the `DeleteBudgetAction` suite, call at :140, 200-assert at :251), tests/all/budget_action_lock.rs:261-290 (the `ResourceLockedException` the delete path decides from the settled status), tests/all/budget_action_settle_history.rs and tests/all/budget_action_read_purity.rs (the settle the read paths materialise through `find_action_mut`).

## Steps to Reproduce

1. Open services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/state.rs and read `find_action_mut` (lines 524-535): the lookup by `action_id` followed by `settle_due(now)`.
2. Open services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/ops/delete_budget_action.rs lines 216-231: the same lookup by `action_id` written with `position(..)` followed by `stored.actions[index].settle_due(now)`, with a comment pointing at the helper it restates.
3. Confirm every other action handler uses the helper instead: grep `find_action_mut` under src/ops/ — describe_budget_action.rs:219, describe_budget_action_histories.rs:238, update_budget_action.rs:290, execute_budget_action.rs:234.
4. Note that a change to the shared lookup or to the lookup/settle ordering would reach those four handlers and not the delete path.
