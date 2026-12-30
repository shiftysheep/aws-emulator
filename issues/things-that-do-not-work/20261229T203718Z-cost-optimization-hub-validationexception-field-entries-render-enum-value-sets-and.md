Issue-Source: trace-sweep-divergence
Issue-Trace: cost-optimization-hub-efficiency-metrics-max-results-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-optimization-hub-efficiency-metrics-max-results-bounds cost-optimization-hub-efficiency-metrics-order-validation-errors cost-optimization-hub-preferences-commitment-enum-validation-errors cost-optimization-hub-recommendation-summaries-filter-validation
Issue-Shape-Id: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Key: cost-optimization-hub|ListEfficiencyMetrics|4xx->4xx|$.fields[*]
Issue-Key: cost-optimization-hub|ListEfficiencyMetrics|4xx->4xx|$.fields[*].message
Issue-Key: cost-optimization-hub|UpdatePreferences|4xx->4xx|$.fields[*].message
Issue-Key: cost-optimization-hub|ListRecommendationSummaries|4xx->4xx|$.fields[*]
Issue-Key: cost-optimization-hub|UpdatePreferences|4xx->4xx|$.fields[*]
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Trace-Services: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: 1c1c9d0721c2b0b1e1629cb76d20c6683c756531

# ValidationException field entries render enum value sets and field order in model declaration order

> _Note: this issue was identified against the code base at commit `1c1c9d0721c2b0b1e1629cb76d20c6683c756531`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEfficiencyMetrics

## Description
Cost Optimization Hub answers a request that violates a modelled enum constraint with HTTP 400 `ValidationException`, `reason` = `FieldValidationFailed`, and one `fields` entry per invalid member whose `message` ends in a bracketed list of the accepted values. The emulator gets the status, the error code, the reason, the attributed `fieldName` and the fixed text of every one of those messages right. What it gets wrong is the ORDER of the values inside that bracketed list, and the order of the `fields` entries themselves: it emits both in the order the Smithy model declares them, while AWS emits a different, service-determined order. Five causes, all one root cause in the two places this service renders a field list.

The fixed text of these messages is `Member must satisfy enum value set: [<values>]` (wrapped as `Member must satisfy constraint: [<...>]` when the violation was found on a LIST element), and the variable part is the accepted value set for the member named in `fieldName`. The value set is the requirement; the recorded ORDER of that set is AWS's and is stable per member, and it is NOT the model's declaration order and NOT alphabetical. Nothing in the model states the ordering rule, so for the ordering itself this is recorded behavior only.

Cause 1 of 5: `ListEfficiencyMetrics` `granularity` (fixture cost-optimization-hub-efficiency-metrics-max-results-bounds, step task#3; same cluster also covers task#4).
  AWS: Smithy: ListEfficiencyMetrics.granularity is @required and targets GranularityType, whose values are declared ["Daily", "Monthly"]; error ValidationException @httpError 400. Recorded response: 400, fields[0] = {"fieldName": "granularity", "message": "Member must satisfy enum value set: [Monthly, Daily]"}.
  Emulator: 400 with fields[0] = {"fieldName": "granularity", "message": "Member must satisfy enum value set: [Daily, Monthly]"} — the model's declaration order.
  Why: a client that asserts on, logs, or snapshot-compares the refusal message for an unknown granularity sees text AWS never sends; a client that parses the bracketed list to offer the caller the valid choices presents them in an order AWS does not use.
  Fix: the shared field-list renderer in this service's front door — the `ViolationKind::EnumValue` arm of `requirement`, which joins the violation's accepted-value vector as the constraint walk handed it over, plus the same joining done by the handler-side `not_in_enum` helper. The accepted set must be emitted in AWS's order for the member, not in schema order.
  Traces: cost-optimization-hub-efficiency-metrics-max-results-bounds#task#3, #task#4.

Cause 2 of 5: `ListEfficiencyMetrics` `orderBy.order` (fixture cost-optimization-hub-efficiency-metrics-order-validation-errors, step task#1).
  AWS: Smithy: ListEfficiencyMetrics.orderBy targets OrderBy, whose `order` member targets the Order enum, declared ["Asc", "Desc"]. Recorded response: 400, fields[0].message = "Member must satisfy enum value set: [Desc, Asc]".
  Emulator: 400, fields[0].message = "Member must satisfy enum value set: [Asc, Desc]".
  Why: same as cause 1 — the refusal for an unsortable `order` value does not read as AWS words it.
  Fix: same renderer as cause 1.
  Traces: cost-optimization-hub-efficiency-metrics-order-validation-errors#task#1.

Cause 3 of 5: `UpdatePreferences` `preferredCommitment.paymentOption` (fixture cost-optimization-hub-preferences-commitment-enum-validation-errors, step task#2).
  AWS: Smithy: UpdatePreferences.preferredCommitment targets PreferredCommitment{term: Term, paymentOption: PaymentOption}; PaymentOption values are declared ["AllUpfront", "PartialUpfront", "NoUpfront"]. Recorded response: 400, fields[0].message = "Member must satisfy enum value set: [NoUpfront, PartialUpfront, AllUpfront]".
  Emulator: 400, fields[0].message = "Member must satisfy enum value set: [AllUpfront, PartialUpfront, NoUpfront]" — declaration order, which here is AWS's order reversed.
  Why: same as cause 1, on a write operation.
  Fix: same renderer as cause 1.
  Traces: cost-optimization-hub-preferences-commitment-enum-validation-errors#task#2.

Cause 4 of 5: `ListRecommendationSummaries` `filter.implementationEfforts` (fixture cost-optimization-hub-recommendation-summaries-filter-validation, step task#1).
  AWS: Smithy: Filter.implementationEfforts targets ImplementationEffortList (@length 1..100) of ImplementationEffort, declared ["VeryLow", "Low", "Medium", "High", "VeryHigh"]. Recorded response: 400, fields[0] = {"fieldName": "implementationEfforts", "message": "Member must satisfy constraint: [Member must satisfy enum value set: [High, Low, Medium, VeryHigh, VeryLow]]"}.
  Emulator: 400, same fieldName and same `Member must satisfy constraint: [...]` wrapper, but the inner set reads [VeryLow, Low, Medium, High, VeryHigh] — declaration order.
  Why: same as cause 1; this is the nested-in-a-list wording, so it confirms the wrapper is correct and only the ordering diverges.
  Fix: same renderer as cause 1 (the wrapper built when the violation is on a collection element is already right).
  Traces: cost-optimization-hub-recommendation-summaries-filter-validation#task#1.

Cause 5 of 5: the ORDER of the `fields` entries when one request violates two members (fixture cost-optimization-hub-preferences-commitment-enum-validation-errors, step task#3).
  AWS: recorded behavior only — the model declares no ordering for ValidationException.fields. Recorded response: 400 with fields = [{"fieldName": "paymentOption", ...}, {"fieldName": "term", ...}], i.e. paymentOption first, term second, while PreferredCommitment declares term first.
  Emulator: 400 with the same two entries in the opposite order — term first, paymentOption second — because the field list is built in the order the constraint walk first reached each member, which is schema order. (The `term` entry's own text, "Member must satisfy enum value set: [OneYear, ThreeYears]", matches AWS exactly; the paymentOption entry additionally carries the cause-3 ordering defect.)
  Why: a client that reports `fields[0]` as "the" problem, or that diffs the field list positionally, blames a different member than AWS blames for the same request.
  Fix: the field-list assembler in this service's front door (`field_details`, which pushes one `InvalidField` per member in walk order) must emit entries in AWS's order rather than in the order the walk reached them.
  Traces: cost-optimization-hub-preferences-commitment-enum-validation-errors#task#3.

No open issue covers these: the five open cost-optimization-hub issues concern organization-view permission gating, savingsPercentage, a maxResults comment on ListEnrollmentStatuses, the UpdatePreferences discount-mode rule and a state.rs census, none of which touches how a field list is ordered or how an enum value set is rendered.

## Evidence
Replay of trace set simparity-wire-aws-v1 (16 fixtures, 80 steps, 71 passed, 9 mismatched). All five clusters are verdict=mismatch with expected_status 400 and actual_status 400 — only the ValidationException body diverges.

1) cost-optimization-hub-efficiency-metrics-max-results-bounds#task#3 (affects task#4), ListEfficiencyMetrics:
   expected $.fields[0] = {'fieldName': 'granularity', 'message': 'Member must satisfy enum value set: [Monthly, Daily]'}
   actual   $.fields[0] = {'fieldName': 'granularity', 'message': 'Member must satisfy enum value set: [Daily, Monthly]'}

2) cost-optimization-hub-efficiency-metrics-order-validation-errors#task#1, ListEfficiencyMetrics:
   $.fields[0].message value_mismatch — expected 'Member must satisfy enum value set: [Desc, Asc]', got 'Member must satisfy enum value set: [Asc, Desc]'

3) cost-optimization-hub-preferences-commitment-enum-validation-errors#task#2, UpdatePreferences:
   $.fields[0].message value_mismatch — expected 'Member must satisfy enum value set: [NoUpfront, PartialUpfront, AllUpfront]', got 'Member must satisfy enum value set: [AllUpfront, PartialUpfront, NoUpfront]'

4) cost-optimization-hub-recommendation-summaries-filter-validation#task#1, ListRecommendationSummaries:
   expected $.fields[0] = {'fieldName': 'implementationEfforts', 'message': 'Member must satisfy constraint: [Member must satisfy enum value set: [High, Low, Medium, VeryHigh, VeryLow]]'}
   actual   $.fields[0] = {'fieldName': 'implementationEfforts', 'message': 'Member must satisfy constraint: [Member must satisfy enum value set: [VeryLow, Low, Medium, High, VeryHigh]]'}

5) cost-optimization-hub-preferences-commitment-enum-validation-errors#task#3, UpdatePreferences:
   expected $.fields = [{'fieldName': 'paymentOption', 'message': 'Member must satisfy enum value set: [NoUpfront, PartialUpfront, AllUpfront]'}, {'fieldName': 'term', 'message': 'Member must satisfy enum value set: [OneYear, ThreeYears]'}]
   actual   $.fields = [{'fieldName': 'term', 'message': 'Member must satisfy enum value set: [OneYear, ThreeYears]'}, {'fieldName': 'paymentOption', 'message': 'Member must satisfy enum value set: [AllUpfront, PartialUpfront, NoUpfront]'}]

Model evidence (smithy_query on services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/smithy-model/com-amazonaws-costoptimizationhub-costoptimizationhubservice.json): GranularityType values [Daily, Monthly]; Order values [Asc, Desc]; PaymentOption values [AllUpfront, PartialUpfront, NoUpfront]; Term values [OneYear, ThreeYears]; ImplementationEffort values [VeryLow, Low, Medium, High, VeryHigh]; PreferredCommitment members declared term then paymentOption. In every cause the emulator's rendered order is exactly that declaration order.

Code sites: services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/service.rs:699-701 (`requirement`, `ViolationKind::EnumValue` arm, `allowed.join(", ")` in walk order); src/service.rs:580-606 (`field_details`, documented as emitting entries "in the order the walk first reached each member"); src/service.rs:499-520 (`not_in_enum`, the handler-side path, joins `accepted` in the slice's order).

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from it.
2. ListEfficiencyMetrics with granularity set to a value outside the enum (and a valid required timePeriod) -> 400 ValidationException; read fields[0].message and compare the bracketed set to AWS's [Monthly, Daily].
3. ListEfficiencyMetrics with a valid granularity and orderBy.order set to an unknown value -> 400; compare fields[0].message to AWS's [Desc, Asc].
4. UpdatePreferences with preferredCommitment.paymentOption set to an unknown value -> 400; compare fields[0].message to AWS's [NoUpfront, PartialUpfront, AllUpfront].
5. UpdatePreferences with BOTH preferredCommitment.term and preferredCommitment.paymentOption set to unknown values -> 400; AWS returns fields = [paymentOption, term], the emulator returns [term, paymentOption].
6. ListRecommendationSummaries with groupBy set and filter.implementationEfforts containing an unknown effort -> 400; compare the inner set of fields[0].message to AWS's [High, Low, Medium, VeryHigh, VeryLow].
7. Or simply re-run replay_wire_corpus() and inspect fixtures cost-optimization-hub-efficiency-metrics-max-results-bounds (task#3, task#4), cost-optimization-hub-efficiency-metrics-order-validation-errors (task#1), cost-optimization-hub-preferences-commitment-enum-validation-errors (task#2, task#3) and cost-optimization-hub-recommendation-summaries-filter-validation (task#1).
