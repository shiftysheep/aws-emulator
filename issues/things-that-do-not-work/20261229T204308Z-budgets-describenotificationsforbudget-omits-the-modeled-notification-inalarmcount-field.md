Issue-Source: trace-sweep-divergence
Issue-Trace: create-budget-notification-type-outside-enum-rejected
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-budget-notification-type-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets|DescribeNotificationsForBudget|2xx->2xx|$.Notifications[*].InAlarmCount
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# budgets: DescribeNotificationsForBudget omits the modeled Notification.InAlarmCount field

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeNotificationsForBudget

## Description
Cause 1 of 1: DescribeNotificationsForBudget serializes each notification without the Notification.InAlarmCount member, so a field AWS returns is absent from the response body.

AWS: Smithy (com.amazonaws.budgets) — DescribeNotificationsForBudget returns DescribeNotificationsForBudgetResponse.Notifications, a list of the structure `Notification`, which has the member InAlarmCount targeting the integer shape `InAlarmCount` with @range(min 0). Its documentation: "The number of budget limits that are at or above the notification threshold in the current period. Amazon Web Services Budgets returns this field only for a budget that has BudgetLimitDimensions set and uses the PublicOnDemandCost or EstimatedContractedCost metric. Amazon Web Services Budgets ignores this field in a request." The recording shows AWS emitting the member with the value 0 for a notification read back after CreateBudget, i.e. the field is present in the serialized notification; the value is the count of limits at or above the threshold in the current period (0 when none are), which for a freshly created budget with no breached limit is 0. Status 200.

Emulator: status 200 and every other member of the notification matches, but the response object has no InAlarmCount key at all — the replay reports $.Notifications[0].InAlarmCount as missing (expected 0, got None).

Why: a client reading notification alarm state gets no field where AWS gives one. A typed SDK deserializes InAlarmCount as null/None instead of an integer, so arithmetic or comparisons against it ("is any limit at or above the threshold?") either throw or silently treat the notification as having no count, and any consumer that requires the member to be present — schema validation, a round-trip of the described notification — rejects the emulator's body.

Fix: the DescribeNotificationsForBudget response serializer for the budgets service (the code that builds each element of Notifications), together with whatever notification state it reads from — the per-notification in-alarm count must be tracked and emitted, defaulting to 0 when no budget limit is at or above the threshold in the current period, rather than being left out of the payload.

Traces: create-budget-notification-type-outside-enum-rejected#task#4.

## Evidence
Replay of simparity-wire-aws-v1 (19 fixtures, 145 steps, 138 passed, 7 mismatched).

Fixture create-budget-notification-type-outside-enum-rejected, step task#4, service budgets, operation DescribeNotificationsForBudget, verdict mismatch, expected_status 200 / actual_status 200, affected_count 1.
Diverging key: $.Notifications[0].InAlarmCount — missing (expected 0, got None). No other key in the response diverged, and the earlier steps of the fixture passed.

Model evidence (smithy_query shape Notification): member "InAlarmCount" -> target InAlarmCount, type integer, range {min: 0}, documented as "The number of budget limits that are at or above the notification threshold in the current period... Amazon Web Services Budgets ignores this field in a request."

## Steps to Reproduce
1. Call budgets.CreateBudget(AccountId=<account>, Budget={BudgetName=<name>, BudgetType=COST, TimeUnit=MONTHLY, BudgetLimit={Amount=<n>, Unit=USD}}, NotificationsWithSubscribers=[{Notification={NotificationType=ACTUAL, ComparisonOperator=GREATER_THAN, Threshold=<pct>, ThresholdType=PERCENTAGE}, Subscribers=[{SubscriptionType=EMAIL, Address=<address>}]}]).
2. Call budgets.DescribeNotificationsForBudget(AccountId=<account>, BudgetName=<name>).
3. Inspect Notifications[0] in the 200 response body. AWS includes an InAlarmCount member (0 when no budget limit is at or above the threshold in the current period); the emulator omits the key entirely.

Or replay the corpus: replay_wire_corpus() over simparity-wire-aws-v1 and inspect fixture create-budget-notification-type-outside-enum-rejected, step task#4.
