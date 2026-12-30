Issue-Source: trace-sweep-divergence
Issue-Trace: artifact-get-report-term-token-character-set
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: artifact-get-report-term-token-character-set artifact-get-report-term-token-length-bounds artifact-get-report-version-lower-bound
Issue-Shape-Id: com.amazonaws.artifact#Artifact
Issue-Key: artifact|GetReport|4xx->4xx|$.message
Issue-Key: artifact|GetReport|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: artifact|GetReport|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.artifact#Artifact
Issue-Trace-Services: com.amazonaws.artifact#Artifact
Issue-Commit: 2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5

# GetReport request validation diverges from AWS in message, status and ordering

> _Note: this issue was identified against the code base at commit `2aee24be6ce5bf3f2172f991d4c2e62461f1f8c5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetReport

## Description
AWS Artifact GetReport rejects bad requests in a specific order, with specific statuses and specific message text. The emulator's GetReport input validation diverges from all three in ways a client can observe. Three distinct causes, all in the GetReport request-validation path of the artifact service.

Cause 1 of 3: the @pattern violation message reproduces the anchored regex instead of AWS's unanchored rendering.
  AWS: Smithy: GetReport.termToken targets ShortStringAttribute with @pattern "^[a-zA-Z0-9_\\-\\s]*$" and @length min 1 max 256; modeled error ValidationException (httpError 400). When the supplied termToken does not match, AWS answers HTTP 400 with message "1 validation error detected: Value at 'termToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-\\s]*". Fixed text: "<n> validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"; the variable parts are the member name taken from the request (termToken) and the pattern taken from the model. AWS renders that pattern WITHOUT the leading ^ and trailing $ anchors, which is the general rule for every pattern-constraint message, not a property of this one member.
  Emulator: same status 400 but message "1 validation error detected: Value at 'termToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-\\s]*$" — the raw Smithy trait string, anchors included.
  Why: a client (or a test fixture) that matches on the pattern AWS reports back, or that re-compiles the reported pattern, sees a regex AWS never emits; message assertions against the real service fail against the emulator.
  Fix: the shared constraint-message renderer used by the artifact GetReport input validation — strip the anchors when interpolating a @pattern into the "must satisfy regular expression pattern" message.
  Traces: artifact-get-report-term-token-character-set#task#4.

Cause 2 of 3: an empty required query parameter is validated as a length violation instead of reported as a missing parameter.
  AWS: Smithy: GetReport.termToken is @required and bound as httpQuery "termToken". When the query string carries termToken with an empty value, AWS's REST front end treats the parameter as absent and answers HTTP 400 with message "Missing required request parameters: [termToken]" — fixed text "Missing required request parameters: [<members>]", variable part being the list of missing member names from the request — and does NOT classify the failure as ValidationException (the recorded response's x-amzn-errortype is not the ValidationException the emulator sends). The @length min 1 constraint is never reached, because parameter presence is resolved before member constraints.
  Emulator: HTTP 400 with message "1 validation error detected: Value at 'termToken' failed to satisfy constraint: Member must have length greater than or equal to 1" and header x-amzn-errortype: ValidationException.
  Why: a client distinguishing a malformed request from a missing one — by error type header or by message — mis-classifies this case; SDK error-shape mapping yields ValidationException where AWS yields the front-end protocol error.
  Fix: GetReport's request binding/validation — resolve required httpQuery parameter presence (empty value == absent) and emit the missing-parameter protocol error before running member constraint checks.
  Traces: artifact-get-report-term-token-length-bounds#task#4.

Cause 3 of 3: input validation runs before authorization, so a request AWS refuses with 401 is answered with a 400 validation error.
  AWS: recorded behavior only. For a GetReport request whose reportVersion is below the modeled minimum (Smithy: GetReport.reportVersion targets VersionAttribute with @range min 1), AWS answers HTTP 401 with body {"message": "Unauthorized"} — fixed text "Unauthorized", no variable part — i.e. the caller is rejected at the authentication/authorization layer and the range constraint is never evaluated. Hypothesis: AWS Artifact resolves caller identity/entitlement for the GetReport route before deserializing and validating the query parameters, so any auth failure wins over any input defect.
  Emulator: HTTP 400 with message "1 validation error detected: Value at 'reportVersion' failed to satisfy constraint: Member must have value greater than or equal to 1" and header x-amzn-errortype: ValidationException.
  Why: the status class itself is wrong (4xx client-validation vs 401). A client that retries or re-authenticates on 401, or that surfaces an auth failure to the user, instead receives a permanent validation failure and reports a bad parameter the caller cannot fix.
  Fix: the artifact GetReport handler's pre-processing order — run the authentication/authorization check ahead of input deserialization and constraint validation, and answer 401 with message "Unauthorized" when it fails.
  Traces: artifact-get-report-version-lower-bound#task#4.

Note: the two ListReports / ListComplianceInquiryQueries clusters in this same replay are already owned by open issue 20261227T160413Z-artifact-list-operations-serve-synthesized-bodies-instead-of.md and are deliberately not re-filed here; that issue concerns synthesized list bodies and does not cover any of the three GetReport causes above.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator (15 fixtures, 53 steps, 48 passed, 5 mismatched).

Cause 1 — fixture artifact-get-report-term-token-character-set, step task#4, GetReport, status 400 -> 400:
  $.message: expected "1 validation error detected: Value at 'termToken' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9_\\-\\s]*"
  got      "1 validation error detected: Value at 'termToken' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9_\\-\\s]*$"

Cause 2 — fixture artifact-get-report-term-token-length-bounds, step task#4, GetReport, status 400 -> 400:
  $.message: expected 'Missing required request parameters: [termToken]'
  got      "1 validation error detected: Value at 'termToken' failed to satisfy constraint: Member must have length greater than or equal to 1"
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Cause 3 — fixture artifact-get-report-version-lower-bound, step task#4, GetReport:
  status: expected 401, got 400
  $.message: expected 'Unauthorized'
  got      "1 validation error detected: Value at 'reportVersion' failed to satisfy constraint: Member must have value greater than or equal to 1"
  $headers.x-amzn-errortype: shape_mismatch (expected '<shaped-not-asserted>', got 'ValidationException')

Model reference (services/service-com-amazonaws-artifact-artifact/smithy-model/com-amazonaws-artifact-artifact.json): GetReport GET /v1/report/get; termToken required, httpQuery, length 1..256, pattern ^[a-zA-Z0-9_\-\s]*$; reportVersion httpQuery, long, range min 1; errors include ValidationException (400).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay corpus simparity-wire-aws-v1 (replay_wire_corpus).
2. Cause 1: replay fixture artifact-get-report-term-token-character-set to step task#4 — GET /v1/report/get with a termToken containing a character outside [a-zA-Z0-9_\-\s]; observe the 400 body quotes the anchored pattern ^...$ instead of the unanchored one.
3. Cause 2: replay fixture artifact-get-report-term-token-length-bounds to step task#4 — GET /v1/report/get with termToken present but empty; observe a ValidationException length message instead of 400 'Missing required request parameters: [termToken]'.
4. Cause 3: replay fixture artifact-get-report-version-lower-bound to step task#4 — GET /v1/report/get with reportVersion below 1; observe 400 ValidationException instead of 401 'Unauthorized'.
5. Compare each response's status, x-amzn-errortype header and $.message against the recorded response in the fixture.
