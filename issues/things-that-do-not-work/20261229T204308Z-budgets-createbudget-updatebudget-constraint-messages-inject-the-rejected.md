Issue-Source: trace-sweep-divergence
Issue-Trace: budgets-create-budget-tag-filter-match-option-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: budgets-create-budget-tag-filter-match-option-enum create-budget-filter-tag-key-grammar create-budget-notification-type-outside-enum-rejected create-budget-planned-limit-amount-bounds update-budget-health-status-reason-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Key: budgets|CreateBudget|4xx->4xx|$.message
Issue-Key: budgets|UpdateBudget|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Trace-Services: com.amazonaws.budgets#AWSBudgetServiceGateway
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# budgets: CreateBudget/UpdateBudget constraint messages inject the rejected value and index the list member path

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBudget

## Description
The budgets input-validation message formatter renders enum (and related) constraint violations in a shape AWS never produces: it fills the "Value ... at '<path>'" slot with the rejected value, and for a member inside a collection it points at an indexed element path instead of naming the collection member and wrapping the per-element rule. Both bundled causes are the same formatter; the HTTP status (400) and the error code (ValidationException) are correct in both, only the message text diverges. The count of causes in this issue is 2.

Cause 1 of 2 — CreateBudget, enum violation on a member of a list (fixture budgets-create-budget-tag-filter-match-option-enum, step task#1).
AWS: Smithy (com.amazonaws.budgets) — CreateBudget.Budget -> Budget.FilterExpression -> Expression.TagValue.MatchOptions is a list of the enum shape `MatchOption`, whose modeled values are [EQUALS, ABSENT, STARTS_WITH, ENDS_WITH, CONTAINS, GREATER_THAN_OR_EQUAL, CASE_SENSITIVE, CASE_INSENSITIVE]. The model does not state the refusal wording, so the message is recorded behavior only: AWS refuses a MatchOptions element outside the enum with HTTP 400, error code ValidationException, and the message
  1 validation error detected: Value at 'budget.filterExpression.tags.matchOptions' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, STARTS_WITH, ABSENT, CONTAINS, EQUALS]]
Fixed text of that template: "<N> validation error(s) detected: Value at '", "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [", "]]". Its variable parts are the error count, the lowerCamel input member path of the violating COLLECTION member, and the enum's value set as AWS renders it for that member. Three properties are requirements here: (a) for this constraint class AWS prints NO value between "Value" and "at" — the rejected element is not echoed in any form; (b) the path is the collection member itself ('budget.filterExpression.tags.matchOptions'), with no element index and no trailing '.member' segment; (c) when the violated rule applies to the collection's elements, the per-element rule is nested inside an outer "Member must satisfy constraint: [ ... ]" wrapper. The recorded enum ordering is not the model's declaration order; treat the rendered order as recorded behavior for this member rather than re-deriving it from the model.
Emulator: same status and code, but the message is
  1 validation error detected: Value 'MATCHES' at 'budget.filterExpression.tags.matchOptions.1.member' failed to satisfy constraint: Member must satisfy enum value set: [EQUALS, ABSENT, STARTS_WITH, ENDS_WITH, CONTAINS, GREATER_THAN_OR_EQUAL, CASE_SENSITIVE, CASE_INSENSITIVE]
i.e. it injects the quoted rejected element into the empty value slot, appends '.<index>.member' to the member path, drops the outer "Member must satisfy constraint: [...]" wrapper, and emits the enum values in model declaration order. ('MATCHES' and the index 1 are this recording's request values filling the template, not part of it.)

Cause 2 of 2 — UpdateBudget, enum violation on a scalar member (fixture update-budget-health-status-reason-outside-enum-rejected, step task#2).
AWS: Smithy (com.amazonaws.budgets) — UpdateBudget.NewBudget -> Budget.HealthStatus -> HealthStatus.StatusReason targets the enum shape `HealthStatusReason` with values [BILLING_VIEW_NO_ACCESS, BILLING_VIEW_UNHEALTHY, FILTER_INVALID, MULTI_YEAR_HISTORICAL_DATA_DISABLED, IDENTITY_CENTER_PREFERENCE_CHANGED]. Refusal wording is recorded behavior only: HTTP 400, error code ValidationException, message
  1 validation error detected: Value at 'newBudget.healthStatus.statusReason' failed to satisfy constraint: Member must satisfy enum value set: [BILLING_VIEW_NO_ACCESS, BILLING_VIEW_UNHEALTHY, FILTER_INVALID, MULTI_YEAR_HISTORICAL_DATA_DISABLED, IDENTITY_CENTER_PREFERENCE_CHANGED]
Fixed text: "<N> validation error(s) detected: Value at '", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]"; variables are the error count, the lowerCamel member path and the enum value set. For a scalar enum member there is no wrapper and no index — but, exactly as in cause 1, NO value is printed between "Value" and "at".
Emulator: same status, code, path and value set, but writes "Value 'NOT_A_REASON' at 'newBudget.healthStatus.statusReason'" — the rejected value is injected into the slot AWS leaves empty. ('NOT_A_REASON' is this recording's request value, not part of the template.)

Why: a client that asserts on, logs or surfaces the validation message — the common pattern of matching the documented "Value at '<member>' failed to satisfy constraint" text — sees a message AWS never emits. The injected value also leaks the caller's rejected input back into the error string, and the '.<index>.member' path suffix points at a member name no AWS input shape exposes, so anything parsing the member path out of the message to map the error onto a request field resolves to nothing.

Fix: the shared constraint-violation message formatter used by the budgets input-validation path (the one invoked from the CreateBudget and UpdateBudget handlers' validation of enum-typed members and of members nested inside list shapes). The value slot must be omitted for these constraint classes; a violation inside a collection must be reported against the collection member's path with the per-element rule nested in the "Member must satisfy constraint: [...]" wrapper. A sibling symptom of the same value-injection fault is already open as 20261229T133308Z-budgets-createbudgetaction-s-roles-length-constraint-message-injects.md (CreateBudgetAction Roles @length renders "'101 items'"); that issue does not cover these two — different operations, different constraint class and different expected wording — but a fixer should expect one formatter behind all three.

Traces: budgets-create-budget-tag-filter-match-option-enum#task#1 (cluster representative; the same divergence_key also covers create-budget-filter-tag-key-grammar#task#5, create-budget-notification-type-outside-enum-rejected#task#1 and create-budget-planned-limit-amount-bounds#task#1 and #task#2), update-budget-health-status-reason-outside-enum-rejected#task#2.

## Evidence
Replay of simparity-wire-aws-v1 (19 fixtures, 145 steps, 138 passed, 7 mismatched).

Cause 1 — fixture budgets-create-budget-tag-filter-match-option-enum, step task#1, service budgets, operation CreateBudget, verdict mismatch, expected_status 400 / actual_status 400, diverging key $.message:
  expected: "1 validation error detected: Value at 'budget.filterExpression.tags.matchOptions' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [CASE_INSENSITIVE, CASE_SENSITIVE, ENDS_WITH, GREATER_THAN_OR_EQUAL, STARTS_WITH, ABSENT, CONTAINS, EQUALS]]"
  actual:   "1 validation error detected: Value 'MATCHES' at 'budget.filterExpression.tags.matchOptions.1.member' failed to satisfy constraint: Member must satisfy enum value set: [EQUALS, ABSENT, STARTS_WITH, ENDS_WITH, CONTAINS, GREATER_THAN_OR_EQUAL, CASE_SENSITIVE, CASE_INSENSITIVE]"
  cluster (affected_count 5): budgets-create-budget-tag-filter-match-option-enum#task#1, create-budget-filter-tag-key-grammar#task#5, create-budget-notification-type-outside-enum-rejected#task#1, create-budget-planned-limit-amount-bounds#task#1, create-budget-planned-limit-amount-bounds#task#2

Cause 2 — fixture update-budget-health-status-reason-outside-enum-rejected, step task#2, service budgets, operation UpdateBudget, verdict mismatch, expected_status 400 / actual_status 400, diverging key $.message:
  expected: "1 validation error detected: Value at 'newBudget.healthStatus.statusReason' failed to satisfy constraint: Member must satisfy enum value set: [BILLING_VIEW_NO_ACCESS, BILLING_VIEW_UNHEALTHY, FILTER_INVALID, MULTI_YEAR_HISTORICAL_DATA_DISABLED, IDENTITY_CENTER_PREFERENCE_CHANGED]"
  actual:   "1 validation error detected: Value 'NOT_A_REASON' at 'newBudget.healthStatus.statusReason' failed to satisfy constraint: Member must satisfy enum value set: [BILLING_VIEW_NO_ACCESS, BILLING_VIEW_UNHEALTHY, FILTER_INVALID, MULTI_YEAR_HISTORICAL_DATA_DISABLED, IDENTITY_CENTER_PREFERENCE_CHANGED]"
  Only difference: the injected " 'NOT_A_REASON' " between "Value" and "at". Status, code, member path and enum set all agree.

Model evidence (smithy_query shape): com.amazonaws.budgets#MatchOption values [EQUALS, ABSENT, STARTS_WITH, ENDS_WITH, CONTAINS, GREATER_THAN_OR_EQUAL, CASE_SENSITIVE, CASE_INSENSITIVE]; com.amazonaws.budgets#HealthStatusReason values [BILLING_VIEW_NO_ACCESS, BILLING_VIEW_UNHEALTHY, FILTER_INVALID, MULTI_YEAR_HISTORICAL_DATA_DISABLED, IDENTITY_CENTER_PREFERENCE_CHANGED]; HealthStatus.StatusReason targets HealthStatusReason.

## Steps to Reproduce
Cause 1 (CreateBudget, list element outside the enum):
1. Call budgets.CreateBudget(AccountId=<account>, Budget={BudgetName=<name>, BudgetType=COST, TimeUnit=MONTHLY, BudgetLimit={Amount=<n>, Unit=USD}, FilterExpression={Tags={Key=<tag key>, Values=[<value>], MatchOptions=[<a valid MatchOption>, "MATCHES"]}}}) — the second element is not a member of the MatchOption enum.
2. Read the error response's HTTP status, Code and Message. Status 400 and ValidationException are correct; compare the Message with the expected text above. The emulator injects the rejected element, suffixes the member path with '.<index>.member', and drops the outer "Member must satisfy constraint: [...]" wrapper.

Cause 2 (UpdateBudget, scalar enum member outside the enum):
1. Create a budget as above (any valid CreateBudget call).
2. Call budgets.UpdateBudget(AccountId=<account>, NewBudget={<the same budget>, HealthStatus={StatusReason: "NOT_A_REASON"}}) — a value outside HealthStatusReason.
3. Read Code and Message. Expected "1 validation error detected: Value at 'newBudget.healthStatus.statusReason' failed to satisfy constraint: Member must satisfy enum value set: [...]"; the emulator inserts "'NOT_A_REASON'" after "Value".

Or replay the corpus: replay_wire_corpus() over simparity-wire-aws-v1 and inspect fixtures budgets-create-budget-tag-filter-match-option-enum (task#1) and update-budget-health-status-reason-outside-enum-rejected (task#2).
