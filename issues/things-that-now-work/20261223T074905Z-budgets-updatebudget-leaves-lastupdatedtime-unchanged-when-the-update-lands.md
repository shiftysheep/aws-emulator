Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: budgets.update-budget-persists-new-limit
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets.update-budget-persists-new-limit|run#14|AssertionError|assert after_updated > before_updated, (
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: ba61211a0ccf120e4e7038659216aacfcf28aff4

# UpdateBudget leaves LastUpdatedTime unchanged when the update lands in the same clock second as the previous write (whole-second timestamp truncation)

> _Note: this issue was identified against the code base at commit `ba61211a0ccf120e4e7038659216aacfcf28aff4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateBudget

## Description
Cause 1 of 1: a budget's LastUpdatedTime never advances for an UpdateBudget that happens within the same wall-clock second as the write before it, so a client cannot tell that the budget was updated. Failing check: budgets.update-budget-persists-new-limit.

AWS: Smithy: Budget$LastUpdatedTime -> GenericTimestamp, documented as "The last time that you updated this budget"; UpdateBudget takes NewBudget (required) and "Updates a budget. You can change every part of a budget except for the budgetName and the calculatedSpend." Every write of a budget therefore moves LastUpdatedTime to the instant of THAT write, and a later write is reported with a strictly greater timestamp than an earlier one. On the awsJson1.1 wire a GenericTimestamp is epoch-seconds with a fractional part, so two writes milliseconds apart are distinguishable instants; recorded behavior only for the exact precision, but the recording shows that after a CreateBudget immediately followed by an UpdateBudget, DescribeBudget reports a LastUpdatedTime strictly later than the one reported before the update — the value AWS reports is the instant of the latest write, never a re-used earlier one.

Emulator: DescribeBudget reports the SAME LastUpdatedTime before and after UpdateBudget: the replay records the before value and the after value as the identical instant (one whole second, no fractional part), and the check's bounded 10 s re-read loop never sees it move — "expected LastUpdatedTime to advance past <before> within 10s of UpdateBudget, still <same value>". The budget's new BudgetLimit.Amount IS persisted, so the write itself lands; only the stamp does not change. The write path does stamp the member, but it stamps it through a reading of the clock truncated to a whole number of seconds, so an update that lands in the same second as the create is stamped with the value already stored and is indistinguishable from it. There is no sub-second component in any timestamp this service reports, so no later write inside the same second can ever be observed.

Why: a client that polls DescribeBudget to confirm its UpdateBudget took effect — the standard read-after-write check, and what change-detection, caching and reconciliation loops key on — sees an unchanged LastUpdatedTime and concludes the update was lost, even though the limit was stored. Ordering two writes by their reported stamps is also impossible inside a one-second window, so any consumer that compares budget versions by LastUpdatedTime (drift detection, last-writer-wins merges) silently treats the newer budget as not newer.

Fix: the timestamp stamped on a budget record by the UpdateBudget handler's write path — the shared instant-stamping helper the handler calls through state (stamp_service_owned -> stamped_instant), which drops the sub-second part of the clock reading. The stamp a write records must preserve the precision AWS reports, so that a write strictly after another is reported strictly later; HealthStatus$LastUpdatedTime and CreatedAt are stamped through the same helper and change with it.

Traces: failing check budgets.update-budget-persists-new-limit (assertion: LastUpdatedTime did not advance within 10 s of UpdateBudget while BudgetLimit.Amount 250.0 was stored correctly). Code sites: services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/ops/update_budget.rs:199 (now = SystemTime::now()) and :228 (stamp_service_owned); services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/state.rs:748-750 (stamped_instant: DateTime::from_secs(unix_secs(at))) and :1094-1096 (budget.last_updated_time assignment); the read side is services/service-com-amazonaws-budgets-awsbudgetservicegateway/src/ops/describe_budget.rs:211 (project_budget), which faithfully reports the stored value. No open issue covers this; the closest filed ones are budgets' DescribeBudgetPerformanceHistory amount-formatting issue (20261223T054037Z-budgets-describebudgetperformancehistory-re-spells-budgetedamount-into-decimal-form.md), which is about Amount spelling and not timestamps, and the resolved customer-profiles issue 20261201T232949Z-customer-profiles-updatedomain-leaves-lastupdatedat-unchanged-when-the-update-lands.md, which is the same defect pattern in a different service.

## Evidence
Expected (AWS): DescribeBudget after UpdateBudget reports Budget.LastUpdatedTime strictly greater than the value reported before the update (the instant of the latest write), with the new BudgetLimit.
Actual (emulator): before = after = the same whole-second instant (replay: datetime.datetime(2026, 12, 23, 7, 46, 32, tzinfo=tzlocal()) both times); the check re-reads DescribeBudget for 10 s and the value never advances, raising AssertionError: "expected LastUpdatedTime to advance past datetime.datetime(2026, 12, 23, 7, 46, 32, tzinfo=tzlocal()) within 10s of UpdateBudget, still datetime.datetime(2026, 12, 23, 7, 46, 32, tzinfo=tzlocal())". The timestamp values themselves are per-run; the requirement is the relation (later write => strictly later stamp), not the recorded instant. BudgetLimit.Amount did become 250.0, so only the stamp diverges.

## Steps to Reproduce
1. CreateBudget(AccountId=<caller account>, Budget={BudgetName=<name>, BudgetLimit={Amount: "100.0", Unit: "USD"}, TimeUnit: MONTHLY, BudgetType: COST}).
2. DescribeBudget(AccountId, BudgetName=<name>) and record Budget.LastUpdatedTime as `before`.
3. Immediately (same wall-clock second) UpdateBudget(AccountId, NewBudget={same budget with BudgetLimit={Amount: "250.0", Unit: "USD"}}).
4. DescribeBudget(AccountId, BudgetName=<name>) and compare Budget.LastUpdatedTime to `before`.
Observed: the two timestamps are equal and stay equal on repeated reads; BudgetLimit.Amount is 250.0. Expected: the second read's LastUpdatedTime is strictly later than `before`.
