Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected|run#4|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 95575a83040054b9aaf991f1bdac476cfbb5d186

# bcm-dashboards: ListDashboards maxResults @range ValidationException message drops the rejected-value clause, emitting "Value at 'maxResults'" instead of "Value '<n>' at 'maxResults'"

> _Note: this issue was identified against the code base at commit `95575a83040054b9aaf991f1bdac476cfbb5d186`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
One root cause, grounded in one failing behavioral check.

=== Cause 1 of 1: the @range violation message for ListDashboards.maxResults omits the rejected-value clause that precedes the member path ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range min 1 / max 100 and @default 20; ListDashboards models ValidationException with httpError 400, whose only required member is `message`. The model fixes the status (400) and the code (ValidationException) but says nothing about the wording, so for the wording this is recorded behavior only. The recorded behavior for a maxResults above the modeled maximum is HTTP 400, code ValidationException, with the standard AWS constraint template:

  1 validation error detected: Value '<rejected value>' at '<member path>' failed to satisfy constraint: Member must have value less than or equal to <max>

Fixed text of that template: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have value less than or equal to `. Variable parts: the rejected value, taken from the request; the member path, taken from the request's input member (`maxResults` here); and the modeled maximum, taken from the model (`100` for MaxResults). The literal 101 / 100 in the replayed check are one recording filling that template, not part of it.

Emulator: the HTTP status (400), the error code (ValidationException), the member path and the limit are all correct, but the whole `Value '<rejected value>' ` clause is missing — the emulator emits "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" where the expected text is "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". The check fails on exactly that message comparison; the positive control (maxResults=100 succeeding and returning a `dashboards` key) is not reached.

Why: the ValidationException message is a requirement. A client, CLI user or test that compares the message to AWS's text for this error class, or that parses the quoted value out of the `Value '...'` slot to report which input was rejected, gets text AWS never produced and cannot recover the offending value at all — the request is refused with the right status and code but the diagnostic is wrong.

Fix: the shared boundary request-validation layer's constraint-violation message formatter for numeric @range violations (the layer ListDashboards delegates its @range 1..100 to — see services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:174-179, which records that the range is "already enforced at the boundary", so the handler itself does not format this text). It must render the rejected request value in the leading quoted position for this service's numeric @range violations.

CONFLICT NOTE for the fixer: open issue 20261228T234231Z-bcm-dashboards-listdashboards-range-validationexception-message-renders-a-quoted-rejected.md asserts the OPPOSITE requirement for the same formatter (that the bare `Value at '<member>'` form is correct, from a wire recording), and the current emulator text is exactly what that issue asked for. The two expectations cannot both hold for one formatter. Reconcile them before editing — flipping the formatter back and forth simply moves the failure between the behavioral and wire corpora, and any change here also moves the @length message reported in 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md (Cause 2). The same oscillation is visible in the resolved history (e.g. 20261226T213634Z-bcm-dashboards-response-wire-fidelity-json-content-type.md and 20261222T151754Z-bcm-dashboards-listdashboards-maxresults-range-refusal-omits-the.md), so a durable fix must make one formatter satisfy both corpora (for example by keying the value clause on the constraint kind/service rather than toggling it globally).

Traces: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1 — bcm-dashboards 25/26 passed (96%), 1 failed.

[mismatch] bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
  check_bcm_dashboards_list_dashboards_max_results_out_of_range_rejected.py, line 19, in run
    assert message == (
  AssertionError: 1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100

  Call:     bcm.list_dashboards(maxResults=101)
  Expected: HTTP 400, code ValidationException (both MATCHED), message
            "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual:   message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
            — the `Value '101' ` clause (fixed text `Value '` + request value + `' `) is absent.

Model evidence (smithy_query, model_path=services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json):
  - ListDashboards input member maxResults -> MaxResults, integer, range {min: 1, max: 100}, default 20.
  - ListDashboards errors: AccessDeniedException(403), InternalServerException(500), ThrottlingException(429), ValidationException(400); ValidationException has one required member `message` with no modeled wording.

Code evidence: services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:174-179 states the @range 1..100 is enforced at the boundary, so the diverging text originates in the shared boundary validator's @range message formatter rather than in this handler.

The divergence is confined to the message text; status, error code, member path and limit already match.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a botocore client at the bcm-dashboards endpoint.
2. Call list_dashboards(maxResults=101) — a value above the modeled maximum of 100.
3. Read the ClientError's code and message.
   Expected: code ValidationException, HTTP 400, message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — fixed template text with the rejected value from the request, the member path from the request, and the limit from the model.
   Observed: code ValidationException and HTTP 400, but message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" (no quoted rejected value).
4. Repeat with another out-of-range value (e.g. maxResults=1000) to confirm the clause is always absent rather than mis-rendered for one input.
5. Positive control that must pass after the fix: list_dashboards(maxResults=100) succeeds and returns a `dashboards` key, and the other 28 behavioral checks still pass.
6. Before submitting, re-replay the wire fixture named in open issue 20261228T234231Z (bcm-dashboards-list-dashboards-max-results-above-range-rejected#task#1) — the two expectations conflict and both corpora must be reconciled.
