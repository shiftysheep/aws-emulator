Issue-Source: trace-sweep-divergence
Issue-Trace: bcm-pricing-calculator-commitment-modification-client-token-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bcm-pricing-calculator-commitment-modification-client-token-length-bounds bcm-pricing-calculator-commitment-modification-update-id-length bcm-pricing-calculator-input-usage-modification-filter-match-option bcm-pricing-calculator-usage-modification-filter-name-enum bcm-pricing-calculator-usage-lines-amount-and-rate-type
Issue-Shape-Id: com.amazonaws.bcmpricingcalculator#AWSBCMPricingCalculator
Issue-Key: bcm-pricing-calculator|BatchCreateBillScenarioCommitmentModification|4xx->4xx|$.message
Issue-Key: bcm-pricing-calculator|BatchUpdateBillScenarioCommitmentModification|4xx->4xx|$.fieldList[*].message
Issue-Key: bcm-pricing-calculator|BatchUpdateBillScenarioCommitmentModification|4xx->4xx|$.message
Issue-Key: bcm-pricing-calculator|ListBillEstimateInputUsageModifications|4xx->4xx|$.fieldList[*].message
Issue-Key: bcm-pricing-calculator|ListBillEstimateInputUsageModifications|4xx->4xx|$.message
Issue-Key: bcm-pricing-calculator|GetUsageLinesEstimatedCost|4xx->4xx|$.fieldList
Issue-Key: bcm-pricing-calculator|GetUsageLinesEstimatedCost|4xx->4xx|$.message
Issue-Key: bcm-pricing-calculator|GetUsageLinesEstimatedCost|4xx->4xx|$.reason
Issue-Key: bcm-pricing-calculator|GetUsageLinesEstimatedCost|2xx->2xx|$headers.content-type
Issue-Finder-Service: com.amazonaws.bcmpricingcalculator#AWSBCMPricingCalculator
Issue-Trace-Services: com.amazonaws.bcmpricingcalculator#AWSBCMPricingCalculator
Issue-Commit: 1e18cfedaabbf3317b8255b8856a4d6925d0f165

# bcm-pricing-calculator: five ValidationException and response-serialization fidelity defects

> _Note: this issue was identified against the code base at commit `1e18cfedaabbf3317b8255b8856a4d6925d0f165`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCreateBillScenarioCommitmentModification, BatchUpdateBillScenarioCommitmentModification, ListBillEstimateInputUsageModifications, GetUsageLinesEstimatedCost

## Description
Five distinct root causes in the bcm-pricing-calculator emulator, all grounded in replayed wire fixture steps of the simparity-wire-aws-v1 corpus. Every one of them must be closed before this issue is submitted. All five are in the emulator's request-validation / response-serialization layers, not in any single operation's business logic.

Neither open bcm-pricing-calculator issue covers any of them: 20261029T234207Z-bcm-pricing-calculator-tagresource-s-reserved-aws-prefix-validationexception-carries-an.md is about TagResource's reserved-prefix message, and 20261229T133938Z-bcm-pricing-calculator-four-fidelity-defects-client-token.md is a behavioral bundle about client-token conflicts, duplicate names, per-line pricing errors and BatchDelete.

=== Cause 1 of 5: when one member violates BOTH a pattern and a length constraint, the emulator emits the two sub-messages in the wrong order ===
AWS: the AWS validation framework renders a multi-constraint failure for a single member as one ValidationException (HTTP 400, error code ValidationException) whose `message` is "<N> validation error(s) detected: " followed by the per-violation clauses joined by "; ", and whose `fieldList` carries one entry per violation clause in the SAME order as the message. For a member that fails both @pattern and @length, the PATTERN clause comes FIRST and the LENGTH clause second. Smithy (com.amazonaws.bcmpricingcalculator): BatchCreateBillScenarioCommitmentModification.clientToken -> ClientToken, @length min 1 max 64, @pattern ^[\u0021-\u007E]+$; BatchUpdateBillScenarioCommitmentModification.commitmentModifications[].id -> ResourceId, @length min 36 max 36, @pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$; ValidationException (errorKind client, httpError 400) with required `message`, `reason` and `fieldList`. Fixed text of each clause: "Value at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" and "Value at '<memberPath>' failed to satisfy constraint: Member must have length greater than or equal to <min>"; the variable parts are the member path (from the request's shape/index position, e.g. clientToken, commitmentModifications.1.member.id), the pattern source and the numeric bound (from the model), never a value from one recording.
Emulator: returns the right status (400), the right error code and the right clause texts, but emits them LENGTH-FIRST. Observed message: "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0021-\u007E]+" where AWS emits the pattern clause first. The same inversion appears in `fieldList`: fieldList[0].message carries the length clause and fieldList[1].message the pattern clause, where AWS has pattern at index 0 and length at index 1 (seen on commitmentModifications.1.member.id). So the defect is the ordering rule itself, applied to every member that fails both constraints, not one member or one operation.
Why: the message and the fieldList ordering are part of the contract. A client that parses the first clause of `message`, or reads fieldList[0] to decide which constraint to report to a user, is told the value is too short when AWS says it is malformed (and vice versa) — the two call for different corrective action. Tests and log-matchers pinned to AWS's text do not match at all.
Fix: the shared constraint-validation layer that collects a member's violations and formats the ValidationException — order the collected violations pattern-before-length (per member) and build both `message` and `fieldList` from that one ordered list so the two can never disagree.
Traces: bcm-pricing-calculator-commitment-modification-client-token-length-bounds#task#4 (clientToken, BatchCreateBillScenarioCommitmentModification); bcm-pricing-calculator-commitment-modification-update-id-length#task#1 (and #task#2, #task#3) (commitmentModifications.1.member.id, BatchUpdateBillScenarioCommitmentModification).

=== Cause 2 of 5: the enum-constraint message lists the enum's value set in the wrong order ===
AWS: for a member whose value is outside a modelled enum, the clause is "Value at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]". For MatchOption, AWS renders that set as [STARTS_WITH, CONTAINS, EQUALS]. The bracketed list is fixed text for the shape (the member path is the only request-derived part), so the order is a property of the shape and identical on every request. Smithy: ListBillEstimateInputUsageModifications.filters -> ListUsageFilters of ListUsageFilter, whose `matchOption` targets enum MatchOption with values EQUALS, STARTS_WITH, CONTAINS; operation models ValidationException (400). Recorded behavior supplies the rendering order, which the model's declaration order does not.
Emulator: emits [EQUALS, STARTS_WITH, CONTAINS] — the model's declaration order — in both `message` and `fieldList[0].message`: "1 validation error detected: Value at 'filters.1.member.matchOption' failed to satisfy constraint: Member must satisfy enum value set: [EQUALS, STARTS_WITH, CONTAINS]". Status 400 and the error code are correct; only the bracketed set order diverges.
Why: a client or test asserting on the documented message text never matches, and a UI that surfaces the allowed-value list to a user presents it in an order AWS never returns. Because the divergence is purely in the rendered set, it is invisible until something compares the string.
Fix: the enum-constraint formatter in that same validation layer — render an enum's value set in the service's wire order for the shape rather than iterating the generated enum's declaration order.
Traces: bcm-pricing-calculator-input-usage-modification-filter-match-option#task#2; bcm-pricing-calculator-usage-modification-filter-name-enum#task#1, #task#2, #task#3.

=== Cause 3 of 5: GetUsageLinesEstimatedCost's ValidationException omits `reason` and `fieldList` entirely ===
AWS: ValidationException is one shape for the whole service and always carries the structured detail alongside the message: `reason` (enum ValidationExceptionReason: unknownOperation | cannotParse | fieldValidationFailed | invalidRequestFromMember | disallowedRate | other) and `fieldList` (list of ValidationExceptionField, each with required `name` and `message`). For a member-constraint failure AWS sets reason = "fieldValidationFailed" and populates fieldList with one entry per violation, name = the member path (e.g. usage.1.member.amount) and message = the same clause that appears in `message`. Smithy: GetUsageLinesEstimatedCost models ValidationException (errorKind client, httpError 400); ValidationException.members = {message (required), reason, fieldList}.
Emulator: for GetUsageLinesEstimatedCost it returns 400 with only `message` — `reason` is absent (expected 'fieldValidationFailed', got None) and `fieldList` is absent (expected one entry for usage.1.member.amount, got None). Other operations of the same service DO populate both (see Causes 1 and 2, where fieldList is present and merely mis-ordered), so this operation's validation path is building a bare message-only error instead of going through the shared structured one.
Why: a client that inspects err.reason to distinguish a parse failure from a field failure, or walks err.fieldList to attribute the error to a specific input line, gets nothing on the emulator and must fall back to scraping prose — and code that dereferences fieldList sees an absent member where AWS always sends a list.
Fix: GetUsageLinesEstimatedCost's input-validation path must raise through the service's shared ValidationException builder (the one the Batch* operations use) so that `reason` = fieldValidationFailed and `fieldList` are populated from the same ordered violation list that produces `message`.
Traces: bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#1, #task#2.

=== Cause 4 of 5: a @range bound on a double is rendered as an integer in the constraint message ===
AWS: the range clause is "Value at '<memberPath>' failed to satisfy constraint: Member must have value greater than or equal to <min>", and <min> is rendered in the target shape's numeric type — for a double member the bound is printed with its decimal part, i.e. "0.0", not "0". Smithy: GetUsageLinesEstimatedCost.usage -> GetUsageLinesEstimatedCostInput.amount targets GetUsageLinesEstimatedCostAmount, type double, @range min 0.0 ("This value must be 0 or greater.").
Emulator: emits "1 validation error detected: Value at 'usage.1.member.amount' failed to satisfy constraint: Member must have value greater than or equal to 0" — the bound formatted as the integer 0 where AWS emits 0.0. The member path and clause text are otherwise correct.
Why: the message is a requirement, and this one differs from AWS's for every double-ranged member in the service, so any assertion or log match on the documented text fails; a reader is also told the bound is an integer when the member accepts fractional amounts.
Fix: the range-constraint formatter in the validation layer — format the bound according to the constrained shape's numeric type (double bounds keep their decimal rendering) instead of trimming a whole-number double to an integer literal.
Traces: bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#1, #task#2 (same cluster as Cause 3; both defects appear in the one response).

=== Cause 5 of 5: the success response's Content-Type header is application/x-amz-json-1.0 where the recording carries application/x-amz-json-1.1 ===
AWS: recorded behavior only. The service's model declares protocol awsJson1_0 (service AWSBCMPricingCalculator, version 2024-06-19), but the recorded 200 response to GetUsageLinesEstimatedCost carries the response header Content-Type: application/x-amz-json-1.1. The recording is the wire requirement here; the header value is fixed text, with no per-run component.
Emulator: answers 200 with Content-Type: application/x-amz-json-1.0, derived from the declared protocol version. The body matched; only the header diverges.
Why: a client that negotiates or asserts on the JSON protocol version from the response header sees a different protocol than AWS announces for this service, and a strict proxy or recording-comparison tool treats the response as a different content type.
Fix: the service's response serializer / protocol binding for bcm-pricing-calculator — the Content-Type it stamps on responses must be the value AWS actually returns for this service rather than being derived from the model's declared awsJson version.
Traces: bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, /__admin/health 200): 15 fixtures replayed, 64 steps, 53 passed, 11 mismatched, 0 errored, 0 blocked, score 82.8%. No step carries stub_path or owned_by, so none of the five is already filed.

Cause 1 — bcm-pricing-calculator-commitment-modification-client-token-length-bounds#task#4, BatchCreateBillScenarioCommitmentModification, status 400 -> 400, key $.message:
  expected "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0021-\u007E]+; Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1"
  got      "2 validation errors detected: Value at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'clientToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0021-\u007E]+"
Cause 1 — bcm-pricing-calculator-commitment-modification-update-id-length#task#1 (also task#2, task#3), BatchUpdateBillScenarioCommitmentModification, status 400 -> 400, keys $.fieldList[0].message, $.fieldList[1].message, $.message:
  $.fieldList[0].message expected the pattern clause ("...Member must satisfy regular expression pattern: [a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}"), got the length clause ("...Member must have length greater than or equal to 36")
  $.fieldList[1].message expected the length clause, got the pattern clause
  $.message expected "2 validation errors detected: Value at 'commitmentModifications.1.member.id' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-f0-9]{8}-...; Value at 'commitmentModifications.1.member.id' failed to satisfy constraint: Member must have length greater than or equal to 36"; got the two clauses in the opposite order.
  (fieldList entry names and the member path itself matched — only the order of the two violations is wrong.)

Cause 2 — bcm-pricing-calculator-input-usage-modification-filter-match-option#task#2 (also bcm-pricing-calculator-usage-modification-filter-name-enum#task#1, #task#2, #task#3), ListBillEstimateInputUsageModifications, status 400 -> 400, keys $.fieldList[0].message, $.message:
  expected "1 validation error detected: Value at 'filters.1.member.matchOption' failed to satisfy constraint: Member must satisfy enum value set: [STARTS_WITH, CONTAINS, EQUALS]"
  got      "1 validation error detected: Value at 'filters.1.member.matchOption' failed to satisfy constraint: Member must satisfy enum value set: [EQUALS, STARTS_WITH, CONTAINS]"

Cause 3 — bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#1 (also task#2), GetUsageLinesEstimatedCost, status 400 -> 400:
  $.reason  expected 'fieldValidationFailed', got None (member absent)
  $.fieldList expected [{'name': 'usage.1.member.amount', 'message': "Value [redacted] failed to satisfy constraint: Member must have value greater than or equal to 0.0"}], got None (member absent)

Cause 4 — same step, key $.message:
  expected "1 validation error detected: Value at 'usage.1.member.amount' failed to satisfy constraint: Member must have value greater than or equal to 0.0"
  got      "1 validation error detected: Value at 'usage.1.member.amount' failed to satisfy constraint: Member must have value greater than or equal to 0"

Cause 5 — bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#3, GetUsageLinesEstimatedCost, status 200 -> 200, key $headers.content-type:
  expected 'application/x-amz-json-1.1', got 'application/x-amz-json-1.0' (body matched)

Model evidence (services/service-com-amazonaws-bcmpricingcalculator-awsbcmpricingcalculator/smithy-model/com-amazonaws-bcmpricingcalculator-awsbcmpricingcalculator.json): ClientToken @length 1-64 @pattern ^[\u0021-\u007E]+$; ResourceId @length 36-36 @pattern ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$; MatchOption enum values EQUALS, STARTS_WITH, CONTAINS; GetUsageLinesEstimatedCostInput.amount double @range min 0.0; ValidationException {message required, reason: ValidationExceptionReason, fieldList: ValidationExceptionFieldList} httpError 400; service protocol awsJson1_0.

## Steps to Reproduce
Cause 1a: POST X-Amz-Target BatchCreateBillScenarioCommitmentModification with a valid billScenarioId, one valid commitmentModifications entry, and clientToken set to a value that violates BOTH the length minimum and the pattern (e.g. the empty string, or a string of only whitespace/non-printable characters) -> inspect the order of the two clauses in $.message (pattern clause must come first). Replay bcm-pricing-calculator-commitment-modification-client-token-length-bounds#task#4.
Cause 1b: POST BatchUpdateBillScenarioCommitmentModification with commitmentModifications[0].id set to a value shorter than 36 chars that is also not a lowercase-hex UUID -> inspect $.message clause order and $.fieldList[0]/[1] ordering (pattern first). Replay bcm-pricing-calculator-commitment-modification-update-id-length#task#1.
Cause 2: POST ListBillEstimateInputUsageModifications with a valid billEstimateId and filters[0] = {name: <valid ListUsageFilterName>, values: [...], matchOption: "<not a MatchOption>"} -> inspect the bracketed value set in $.message and $.fieldList[0].message ([STARTS_WITH, CONTAINS, EQUALS]). Replay bcm-pricing-calculator-input-usage-modification-filter-match-option#task#2.
Causes 3 and 4: POST GetUsageLinesEstimatedCost with a valid rateType and usage[0] = {serviceCode, usageType, operation, key all valid, amount: a negative double} -> the 400 response must carry reason="fieldValidationFailed" and a one-entry fieldList for usage.1.member.amount, and $.message must state the bound as 0.0. Replay bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#1.
Cause 5: POST GetUsageLinesEstimatedCost with an entirely valid request so it answers 200 -> inspect the response Content-Type header (must be application/x-amz-json-1.1). Replay bcm-pricing-calculator-usage-lines-amount-and-rate-type#task#3.
