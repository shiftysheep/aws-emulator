Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-organizational-report-unknown-id-refusals
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-organizational-report-unknown-id-refusals
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: a300498405c9eeed4fc13c1cad56e26d053b15da

# GetAgentOrganizationalReportData denies an organization-member caller with the standalone-account sentence instead of naming the organization

> _Note: this issue was identified against the code base at commit `a300498405c9eeed4fc13c1cad56e26d053b15da`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAgentOrganizationalReportData

## Description
Cause 1 of 1: the AccessDeniedException raised by the organizational-report entitlement check does not name the organization the calling account belongs to, so a caller that IS in an AWS Organization but has not enabled the Well-Architected Agent's Organizations integration gets the refusal reserved for an account that belongs to no organization at all.

AWS: GetAgentOrganizationalReportData (Smithy: GET /api/v1/agent-organizational-reports/{reportId}/data, errors AccessDeniedException httpError 403, ResourceNotFoundException 404, ValidationException 400, ThrottlingException 429, InternalServerException 500) refuses an unentitled caller with HTTP 403 and error code AccessDeniedException. The recorded response's message is "Caller is not authorized for organization <organizationId>": the fixed text is "Caller is not authorized for organization " and the only variable part is the organization id, taken from the organization AWS Organizations reports the calling account belongs to (DescribeOrganization / Organization$id), not from the request. The model itself states only the generic shape sentence (Smithy: AccessDeniedException.Message targets ExceptionMessage, shape doc "User does not have sufficient access to perform this action."), so the organization-naming wording is recorded behavior only.

Emulator: the status and error code are right (403, AccessDeniedException) but the message is the constant "User does not have sufficient access to perform this action." — the service's INSUFFICIENT_ACCESS_SENTENCE, which it reserves for a caller entitled to no organization at all because there is none to name. No organization id appears anywhere in the body.

Why: the message is the only place this refusal says WHICH organization the caller was refused on, and the two sentences mean different things — one says "you are in organization o-… but the integration is not enabled for you", the other says "you are a standalone account". A client that branches on the refusal (prompting the operator to enable the Organizations integration for the named organization, logging the organization under audit, or retrying after enabling it) cannot distinguish an unentitled member account from a standalone one, and an operator reading the refusal is told the wrong remediation.

Hypothesis: the message formatter is already correct — it emits "Caller is not authorized for organization {organization_id}" whenever an organization id is present and falls back to the generic sentence only for None — so the defect is upstream of it: the entitlement path resolves the caller's organization as None even though the organization exists. The cross-service read that supplies it discards every failure (`organizations.describe_organization().send().await.ok()?`), so an unreachable, unmounted or non-answering Organizations control plane is indistinguishable from a standalone account and silently degrades the refusal's wording.

Fix: the operation's entitlement path — the caller-organization lookup that feeds the AccessDeniedException (state/agent_preferences.rs: caller_organization_id and entitled_organization, called from the handler before the reportId is resolved), not the message formatter not_authorized_for_organization, which already produces AWS's sentence once an organization id is resolved. A caller that belongs to an organization must be refused with the organization named; the generic sentence must be reserved for an account that genuinely belongs to none. The same entitlement gate is shared by the other organizational-surface operations, so every one of them states this refusal.

## Evidence
Fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5, operation GetAgentOrganizationalReportData.
Status: expected 403, got 403 (agrees).
Body: $.Message value_mismatch — expected 'Caller is not authorized for organization {{org_id}}' (fixed text "Caller is not authorized for organization " plus the organization id of the calling account), got 'User does not have sufficient access to perform this action.'
Error code AccessDeniedException in both, so the divergence is confined to the message text.
Verdict: mismatch. Replay score 95.8% (322/336 steps passed); this cluster has affected_count 1.
Source: services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/get_agent_organizational_report_data.rs lines 193-212 (caller_organization_id then entitled_organization); services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/state/agent_preferences.rs lines 76-115 (the Organizations read whose failure is swallowed, and the None branch that emits INSUFFICIENT_ACCESS_SENTENCE) and lines 175-185 (entitled_organization).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture wellarchitected-organizational-report-unknown-id-refusals up to step task#5: the account is placed in an AWS Organization through the Organizations control plane, the Well-Architected Agent ORG_INTEGRATION preference is left unenabled (PutAgentPreferences never turns it on), and GetAgentOrganizationalReportData is called with a reportId and a format the OrganizationalReportFormat enum publishes.
3. Observe HTTP 403 with __type AccessDeniedException and Message 'User does not have sufficient access to perform this action.'
4. AWS answers 403 AccessDeniedException with Message 'Caller is not authorized for organization <organizationId>', naming the organization the calling account belongs to.
