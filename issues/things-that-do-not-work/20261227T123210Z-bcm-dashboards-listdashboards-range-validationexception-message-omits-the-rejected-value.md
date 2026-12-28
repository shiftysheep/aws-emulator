Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected|run#4|AssertionError|assert message == (
Issue-Finder-Service: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Trace-Services: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Commit: 24404eff6b9d7f7021b62ac29e478bf65614c1c9

# ListDashboards @range ValidationException message omits the rejected value from the 'Value ...' position

> _Note: this issue was identified against the code base at commit `24404eff6b9d7f7021b62ac29e478bf65614c1c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
One root cause, grounded in one failing behavioral check.

=== Cause 1 of 1: the boundary @range violation message drops the rejected value ===

AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range min 1 max 100 and @default 20; ListDashboards models ValidationException (HTTP 400). A maxResults above the modeled maximum is refused with code `ValidationException` at HTTP 400, and the message follows AWS's standard constraint-violation template:

  1 validation error detected: Value '<rejected value>' at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>

In that template the FIXED text is `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have value less than or equal to `. The VARIABLE parts are taken from the request and the model: the rejected value as the client sent it, the member path (`maxResults`), and the modeled maximum (`100`). For the replayed request (maxResults=101) that renders as: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".

Emulator: HTTP 400 and code `ValidationException` are CORRECT, but the message is "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the whole `Value '<rejected value>'` slot collapses to the bare word `Value`, with no quoted value at all. The handler documents that "its @range 1..100 is already enforced at the boundary" (src/ops/list_dashboards.rs:174-179), so the defective text comes from the shared boundary validator's @range message formatter, not from this handler.

Why: the constraint message is request-derived and deterministic, so clients, CLI users and test suites that read the quoted value position out of a ValidationException to report which input was rejected find nothing there. Any client (or assertion) matching AWS's documented template fails even though the operation refused correctly, and a caller paging with a computed page size cannot tell from the message which value was out of range.

Fix: the boundary request-validation layer's constraint-violation message formatter for @range violations on numeric members — it must render the rejected member's value in the quoted value position (as it must also do for aggregate @length violations; see the related open issue 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md, Cause 2, which reports the same formatter substituting a placeholder '21 items' for a rejected list value. That issue does NOT cover this check: it concerns @length on CreateDashboard.widgets, while this is the @range path on an integer, where the value is dropped entirely rather than summarized). The positive control in the same check (maxResults=100 succeeding and returning a `dashboards` key) is not reached and should be confirmed once the message is fixed.

Traces: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected; handler note citing boundary enforcement at services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:174-179.

## Evidence
Suite: simparity-behavioral-aws-v1 — bcm-dashboards 25/26 passed (96%), 1 failed.

[mismatch] bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
  Call: bcm.list_dashboards(maxResults=101)
  Error code: ValidationException (MATCHES), HTTP 400 (MATCHES)
  Expected message: "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual message:   "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Assertion: check_bcm_dashboards_list_dashboards_max_results_out_of_range_rejected.py:19, `assert message == (...)`, AssertionError reporting the actual message above.

Model evidence (smithy_query, operation=ListDashboards): input member maxResults -> MaxResults, integer, range {min: 1, max: 100}, default 20; errors include ValidationException (httpError 400).

The divergence is confined to the message text: the status and error code are already right, and the value `101` is the only part of the expected text the emulator fails to produce.

## Steps to Reproduce
1. Boot the emulator and point a botocore client at the bcm-dashboards endpoint.
2. Call list_dashboards(maxResults=101) — any value above the modeled maximum of 100.
3. Catch the ClientError and read response['Error']['Code'] and response['Error']['Message'].
   Expected: code ValidationException, HTTP 400, message "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
   Observed: the same code and status, but the message "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" — the quoted rejected value is missing.
4. Repeat with another out-of-range value (e.g. maxResults=1000) to confirm the value position is always empty rather than wrong for one input.
5. Positive control, which must keep passing: list_dashboards(maxResults=100) succeeds and returns a 'dashboards' key.
