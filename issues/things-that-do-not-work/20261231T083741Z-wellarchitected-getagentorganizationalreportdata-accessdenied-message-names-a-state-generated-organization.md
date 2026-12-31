Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-organizational-report-unknown-id-refusals
Issue-Step: task#5
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-organizational-report-unknown-id-refusals
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 1102bfa68e0d03ed20970b3664589e6f3891c3c9

# GetAgentOrganizationalReportData AccessDenied message names a state-generated organization id

> _Note: this issue was identified against the code base at commit `1102bfa68e0d03ed20970b3664589e6f3891c3c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentOrganizationalReportData

## Description
Cause 1 of 1: the AccessDeniedException body GetAgentOrganizationalReportData returns for an unauthorized caller carries a Message whose organization-id segment is filled from the emulator's own state instead of reproducing the recorded message text (fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5).

AWS: GetAgentOrganizationalReportData is GET /api/v1/agent-organizational-reports/{reportId}/data and models AccessDeniedException with httpError 403 (Smithy: GetAgentOrganizationalReportData errors = AccessDeniedException[403], InternalServerException[500], ResourceNotFoundException[404], ThrottlingException[429], ValidationException[400]; input members reportId @httpLabel @pattern UUID and format @httpQuery, neither of which carries an organization id). The model says nothing about the message text, so this is recorded behavior only: the recorded 403 body's Message is the single-line text 'Caller is not authorized for organization {{org_id}}'. Its fixed text is 'Caller is not authorized for organization ' followed by the organization-id segment; the recording shows that segment as the literal token '{{org_id}}' rather than an interpolated identifier. Hypothesis: the service emits this diagnostic from an uninterpolated template because the request carries no organization id to substitute (the operation's only inputs are reportId and format).

Emulator: the status (403) and the error class match, but the emulator substitutes an organization identifier of its own into that slot, so the body reads 'Caller is not authorized for organization <org-id-from-emulator-state>' (the replay observed one such value in this run). The identifier is not derived from the request — the request has no organization member — so it is produced by the emulator's state for this account.

Why: a client that surfaces or matches on this AccessDenied diagnostic sees an organization identifier the caller never named and that does not correspond to any organization in its own configuration. Error-text assertions and support-facing logs therefore report a different organization scope from the one AWS reports for the same refusal, and a client cannot distinguish 'caller is outside any organization' from 'caller is outside this specific organization'.

Fix: the AccessDeniedException construction in the GetAgentOrganizationalReportData handler of the wellarchitected service crate — the message should carry the organization-id segment exactly as the service emits it for this refusal class rather than splicing in an identifier taken from emulator state. The status code and error shape already match and need no change.

Traces: wellarchitected-organizational-report-unknown-id-refusals#task#5 (the only member of this cluster; affected_count 1). Note: no open wellarchitected issue covers this operation — the nearest, 20261229T140128Z-wellarchitected-validationexception-responses-omit-reason-and-fields-and-reword.md, is about ValidationException Reason/Fields and does not reach this 403 body.

## Evidence
Replay cluster service=wellarchitected|GetAgentOrganizationalReportData|status=403->403|keys=$.Message, verdict mismatch, owned_by empty, stub_path empty.
Expected (recorded): HTTP 403, $.Message = 'Caller is not authorized for organization {{org_id}}'.
Actual (emulator): HTTP 403, $.Message = 'Caller is not authorized for organization o-vxl9sy9fg7' — the trailing segment is an organization id produced by the emulator's state, not a value from the request (the operation's input carries only reportId and format).
Status and error class agree; the sole divergent key is $.Message.

## Steps to Reproduce
1. Boot the emulator and replay fixture wellarchitected-organizational-report-unknown-id-refusals.
2. At step task#5, issue GET /api/v1/agent-organizational-reports/{reportId}/data?format=... as a caller that is not authorized for the organization.
3. Observe the 403 AccessDeniedException body: its Message ends with an organization identifier drawn from emulator state, where the recorded AWS response ends with the literal '{{org_id}}' segment.
