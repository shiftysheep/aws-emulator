Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-organizational-report-unknown-id-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-organizational-report-unknown-id-refusals wellarchitected-pagination-and-limit-validation
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Message
Issue-Key: wellarchitected|ListAnswers|2xx->2xx|$.NextToken
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 18be1bd45226ffc1234c0651c33b2683fba1ab31

# Response values are synthesized from emulator constants instead of AWS-shaped state

> _Note: this issue was identified against the code base at commit `18be1bd45226ffc1234c0651c33b2683fba1ab31`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentOrganizationalReportData

## Description
Two net-new wellarchitected divergences share one root cause: where AWS fills a response value from the request/state (an organization id in an AccessDeniedException message) or emits a token in its own wire form (a pagination cursor), the emulator substitutes a value of its own making. Neither cause is covered by any open issue (the four open wellarchitected bundles — "Missing and malformed resources answer with the wrong status class and error text", "ValidationException responses omit Reason and Fields and reword the message", "Valid requests are refused and invalid inputs are accepted across four operations" and "Built-in catalog content and response bodies diverge from the published AWS data" — own the other 25 clusters and none of them carries these two replay keys). BOTH causes below must be closed before this issue is submitted.

Cause 1 of 2: GetAgentOrganizationalReportData — AccessDeniedException message names a constant organization id (fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5).
AWS: Smithy: GetAgentOrganizationalReportData (GET /api/v1/agent-organizational-reports/{reportId}/data), input is reportId + format only, error AccessDeniedException @httpError 403 — the organization id is NOT a request member, so AWS takes it from the organization that owns the report / the caller's organization. Recorded behavior only for the text: the recorded 403 body is Message = "Caller is not authorized for organization <organizationId>". Fixed text: "Caller is not authorized for organization "; variable part: the organization id, resolved from the emulator's state for that caller/report (the fixture asserts it as a bound value, which is why the recording shows it as a placeholder rather than a literal).
Emulator: answers 403 with Message = "Caller is not authorized for organization o-000000000000" — a hardcoded organization id that is emitted regardless of which organization the caller or the report belongs to, so it does not agree with the organization the replayed step is operating on.
Why: a client (or console) that parses or displays the denial sees an organization it never addressed; code that correlates the denial with the organization it requested — or that asserts on the organization id when deciding whether to retry under a different organization/role — draws the wrong conclusion, and an operator debugging an authorization failure is pointed at o-000000000000 instead of the real organization.
Fix: the GetAgentOrganizationalReportData handler's authorization/denial path — build the AccessDeniedException message from the organization id held in state for the caller/report rather than from a literal constant.
Traces: wellarchitected-organizational-report-unknown-id-refusals#task#5.

Cause 2 of 2: ListAnswers — the pagination cursor it returns is not in AWS's token form (fixture wellarchitected-pagination-and-limit-validation, step task#7).
AWS: Smithy: ListAnswers is @paginated (inputToken/outputToken NextToken, pageSize MaxResults); ListAnswersOutput.NextToken is @pattern "^[A-Za-z0-9+/=_-]+$", i.e. a base64url-style opaque cursor. Recorded behavior only beyond the pattern: the recorded 200 asserts NextToken's SHAPE and not its value, and the recorded cursor's form (character class and length) is what the assertion encodes.
Emulator: returns 200 with a NextToken whose form diverges from the recorded cursor — a fixed-length 100-character all-uppercase base32-style string (e.g. the replayed run produced one such string; the string itself is a generated id and is not the requirement, only its form is).
Why: the token is opaque but not shapeless — clients, test harnesses and recorded/serialized page cursors round-trip it, and tooling that validates it against the modeled pattern/length or that stores it in a sized column behaves differently against the emulator than against AWS; an emulator cursor also leaks that pagination is implemented by a different encoder than AWS's.
Fix: the ListAnswers handler's pagination/serializer path (the shared cursor encoder it draws NextToken from) — emit a base64url-form cursor matching the modeled NextToken pattern and the recorded token's form.
Traces: wellarchitected-pagination-and-limit-validation#task#7.

## Evidence
Cause 1 — fixture wellarchitected-organizational-report-unknown-id-refusals#task#5, GetAgentOrganizationalReportData:
  expected status 403, actual status 403 (status agrees)
  $.Message: expected "Caller is not authorized for organization <organizationId bound from the step's organization>", actual "Caller is not authorized for organization o-000000000000"
  The fixed text matches; only the organization id — the variable part AWS fills from state — is wrong, because the emulator emits a constant.

Cause 2 — fixture wellarchitected-pagination-and-limit-validation#task#7, ListAnswers:
  expected status 200, actual status 200 (status agrees)
  $.NextToken: shape asserted, value not asserted ('<shaped-not-asserted>'); actual value was a 100-char all-uppercase base32-style string, whose character class/length does not match the recorded base64url-form cursor nor what ListAnswersOutput.NextToken (@pattern ^[A-Za-z0-9+/=_-]+$) is produced as on AWS.

No other open wellarchitected issue carries either replay key (the replay report lists owned_by = [] for both clusters).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus (replay_wire_corpus).
2. Cause 1: replay fixture wellarchitected-organizational-report-unknown-id-refusals up to step task#5 — call GetAgentOrganizationalReportData (GET /api/v1/agent-organizational-reports/{reportId}/data?format=...) as a caller that is not authorized for the organization under test, and read $.Message of the 403 body: it names o-000000000000 instead of the organization the step addressed.
3. Cause 2: replay fixture wellarchitected-pagination-and-limit-validation up to step task#7 — call ListAnswers (GET /workloads/{WorkloadId}/lensReviews/{LensAlias}/answers?MaxResults=<less than the answer count>) and inspect $.NextToken in the 200 body: it is a 100-character all-uppercase base32-style string rather than a base64url-form cursor.
4. Both steps are reported as mismatch clusters with owned_by = [] in the replay output.
