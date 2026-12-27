Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected|run#4|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: b0d6b23264f0ff2e23986d469ce347fc63d7fdce

# bcm-dashboards ListDashboards maxResults range refusal omits the rejected value from the ValidationException message

> _Note: this issue was identified against the code base at commit `b0d6b23264f0ff2e23986d469ce347fc63d7fdce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
One cause, grounded in one failing behavioral check.

Cause 1 of 1: the ValidationException message for an out-of-range `maxResults` on ListDashboards drops the rejected-value clause of the AWS validation-framework sentence.

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults with @range {min:1, max:100} and @default 20; the operation models ValidationException (errorKind client, httpError 400). A page size above the modeled ceiling is refused 400 ValidationException, and the behavioral recording shows the standard AWS constraint sentence WITH the rejected value in the value position. Fixed text: "<count> validation error detected: Value '<rejected value>' at '<member path>' failed to satisfy constraint: Member must have value less than or equal to <max>". Variable parts, all taken from the request and the model: the error count (1 here), the rejected value as supplied in the request (101 in this check), the member path from the request (`maxResults`), and the ceiling from the member's modeled @range max (100). None of those literal values are part of the template.

Emulator: the status (400) and the error code (ValidationException) are correct, but the message is rendered as "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the "Value '<rejected value>'" clause is collapsed to a bare "Value", so the sentence never reports which input value was refused. The positive control in the same check (maxResults=100 succeeding and returning a `dashboards` key) is not reached.

Why: a client that reads the refusal text to report which input was rejected — a validation-surface test, a recorded-response matcher, or code that parses the value position out of the sentence — gets a sentence from the emulator that AWS never emits and cannot recover the offending value. Anything that splits the sentence positionally (value clause, then member path) also mis-reads the member path.

NOTE / direction conflict with an open issue: 20261221T165736Z-bcm-dashboards-listdashboards-maxresults-range-refusal-inserts-a--r2.md (open, wire corpus) describes this SAME sentence in the OPPOSITE direction — it asserts the recording omits the value clause and asks the formatter to stop interpolating it. That issue does not cover this failure, and closing it as written re-breaks this behavioral check. The two must be reconciled: the behavioral corpus for this operation requires the rejected value in the value position, consistent with cause 2 of 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md, which requires the same value position to carry the rejected value for the widgets @length violation on CreateDashboard. The remaining open bcm-dashboards issues (20261217T032849Z, 20261219T065327Z) concern the response Content-Type media type and are unrelated.

Fix: the ValidationException message formatter in this service's request-validation layer — the code that renders @range violations for ListDashboards input. It must emit the value clause with the rejected value from the request, the member path, and the modeled bound, so the whole sentence matches the AWS validation-framework template. File and line citations belong under Traces.

Traces: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected (behavioral suite simparity-behavioral-aws-v1).

## Evidence
Suite: simparity-behavioral-aws-v1 — 28/29 passed; bcm-dashboards 25/26 (96%), 1 failed.

[mismatch] bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
  check_bcm_dashboards_list_dashboards_max_results_out_of_range_rejected.py line 19: `assert message == (...)`
  AssertionError raised with the ACTUAL message: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Expected message: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Error code asserted first (ValidationException) matched, so only the message diverges.

Fixed vs variable text in the expected sentence:
  fixed  — "validation error detected: Value '" ... "' at '" ... "' failed to satisfy constraint: Member must have value less than or equal to "
  variable — error count (1); rejected value from the request (101 in this check); member path from the request (maxResults); bound from the model (100).

Model evidence (smithy_query query=operation operation=ListDashboards on services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json): input member maxResults -> MaxResults, "range": {"min": 1, "max": 100}, "default": 20; errors include ValidationException (errorKind client, httpError 400).

## Steps to Reproduce
1. Boot the emulator from this checkout and point a botocore bcm-dashboards client at it.
2. Call list_dashboards(maxResults=101) — a value above the modeled @range max of 100.
3. Catch the ClientError: the code is ValidationException at HTTP 400 (correct), but Error.Message reads "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100", with no "Value '101'" clause.
4. Expected: the message reports the rejected value in the value position, i.e. "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
5. Positive control in the same check: list_dashboards(maxResults=100) must succeed and return a `dashboards` key.
6. After fixing the @range message formatter, re-replay bcm-dashboards.list-dashboards-max-results-out-of-range-rejected and the other bcm-dashboards behavioral checks, and reconcile with open wire issue 20261221T165736Z before closing that one.
