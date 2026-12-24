Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-agent-preferences-validation-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-agent-preferences-validation-refusals wellarchitected-organizational-report-unknown-id-refusals
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|PutAgentPreferences|4xx->4xx|$.Fields[*]
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$.Message
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: wellarchitected|GetAgentOrganizationalReportData|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 90f472c4671da63bc805ebb36f4ecfb772337480

# Agent API refusals diverge from AWS: wrong ValidationException field path and wrong error class for an unknown organizational report

> _Note: this issue was identified against the code base at commit `90f472c4671da63bc805ebb36f4ecfb772337480`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutAgentPreferences

## Description
Two causes, both on the Well-Architected agent API's refusal paths: the emulator rejects bad input and missing resources with a differently-shaped refusal than AWS serves, so a client that branches on the refusal gets the wrong answer. Both must be closed before this issue is submitted.

Cause 1 of 2 — PutAgentPreferences: ValidationException.Fields[].Name does not identify the offending list element/member (fixture wellarchitected-agent-preferences-validation-refusals, step task#3).
AWS: Smithy: PutAgentPreferences.preferences -> PreferenceUpdates (@required, @length min 1 max 50), member PreferenceUpdate with @required members key -> PreferenceKey (enum) and state -> PreferenceState (enum); error ValidationException (httpError 400) carrying Fields -> ValidationExceptionFieldList of ValidationExceptionField {Name, Message} — the modelled purpose of that shape is to 'store information about a field passed inside a request that resulted in an exception'. For a value that is not a member of the enum, AWS reports status 400 with a Fields entry whose Message is the fixed text 'Value is not a permitted value' and whose Name is the structural PATH to the rejected member, built from the request: the input member name, the zero-based index of the offending list element, the literal 'member', and the offending structure member name — i.e. '<inputMember>.<index>.member.<structMember>', here 'preferences.1.member.key' because the second element of the submitted preferences list carried an out-of-enum key. Only the index and the member names are taken from the request; the rest of the path form, and the message text, are fixed.
Emulator: returns the correct status 400 and the correct Fields[0].Message, but Fields[0].Name is the bare top-level input member name 'preferences' — the element index and the offending structure member are dropped, so every bad element of the list produces an identical Name.
Why: a client (console form, SDK validator, CLI) uses Fields[].Name to point the user at the field it must fix. With only 'preferences' it cannot tell which of up to 50 submitted updates was rejected, nor whether the fault was in key or state, so it cannot highlight or auto-correct the offending entry and it cannot distinguish two different bad elements in one request.
Fix: PutAgentPreferences' input validation — the routine that builds ValidationExceptionField entries must emit the fully-qualified member path (container member, element index, 'member', struct member) rather than the top-level member name.
Traces: wellarchitected-agent-preferences-validation-refusals#task#3.

Cause 2 of 2 — GetAgentOrganizationalReportData: an unknown reportId is refused as ResourceNotFoundException instead of AccessDeniedException (fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5).
AWS: Smithy: GetAgentOrganizationalReportData, GET /api/v1/agent-organizational-reports/{reportId}/data, reportId -> UUID (@required, @httpLabel, pattern ^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$); modelled errors include AccessDeniedException (httpError 403, 'User does not have sufficient access to perform this action') and ResourceNotFoundException (httpError 404). Recorded behavior: for a well-formed reportId the caller is not entitled to, AWS answers status 403 with error code AccessDeniedException and message 'Caller is not authorized for organization <organizationId>' — the authorization check on the organization precedes any existence check, so the caller is never told whether the report exists. The fixed text is 'Caller is not authorized for organization '; the only variable part is the organization id, taken from the caller's account/organization state (the recording renders it as the placeholder {{org_id}}; that placeholder is not literal text).
Emulator: answers status 404 with x-amzn-errortype 'ResourceNotFoundException' and Message '[ResourceNotFound] No Organizational Report with ID <uuid> was found in account <accountId>.' — the wrong status, the wrong error code, a '[ResourceNotFound]' prefix AWS does not emit, and a message that discloses the lookup outcome instead of the authorization refusal.
Why: a client retries or branches on error class. AccessDenied means 'fix your permissions / you are in the wrong organization' and is not retryable or recoverable by polling; ResourceNotFound reads as 'the report has not been produced yet' and drives a create-or-wait path. Against the emulator an unauthorized caller is silently told the report does not exist, and a caller probing report ids learns which ids exist — the information AWS's ordering deliberately withholds.
Fix: the GetAgentOrganizationalReportData handler — evaluate organization authorization before the report lookup and raise AccessDeniedException(403) with AWS's message template; also drop the '[ResourceNotFound]'-style bracketed prefix from this service's error messages.
Traces: wellarchitected-organizational-report-unknown-id-refusals#task#5.

No open wellarchitected issue covers either cause; the nearest filed one, 'ListAnswers refuses an undefined PillarId with a constant message...', is a different operation and a different refusal.

## Evidence
Cause 1 — fixture wellarchitected-agent-preferences-validation-refusals, step task#3, PutAgentPreferences. Status matches (400 expected, 400 actual). Body diverges at $.Fields[0]:
  expected: {"Name": "preferences.1.member.key", "Message": "Value is not a permitted value"}
  actual:   {"Name": "preferences", "Message": "Value is not a permitted value"}
Verdict: mismatch; divergence_key service=wellarchitected|PutAgentPreferences|status=400->400|keys=$.Fields[0].

Cause 2 — fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5, GetAgentOrganizationalReportData.
  expected status 403, actual status 404
  $.Message expected 'Caller is not authorized for organization {{org_id}}' (fixed text 'Caller is not authorized for organization ' + the organization id from state), actual '[ResourceNotFound] No Organizational Report with ID 00000000-0000-4000-8000-6c6bd00d4f2f was found in account 000000000000.' (the uuid and account are this run's values, not part of any requirement)
  $headers.x-amzn-errortype actual 'ResourceNotFoundException:http://internal.amazon.com/coral/com.amazonaws.wellarchitected/' where an AccessDeniedException was expected
Verdict: mismatch; divergence_key service=wellarchitected|GetAgentOrganizationalReportData|status=403->404|keys=$.Message,$headers.x-amzn-errortype,status.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator (replay_wire_corpus).

Cause 1: fixture wellarchitected-agent-preferences-validation-refusals, step task#3 — PUT /api/v1/agent-preferences with a preferences list whose second element (index 1) carries a `key` that is not a PreferenceKey enum value. Observe the 400 ValidationException: Fields[0].Name is 'preferences' instead of 'preferences.1.member.key'.

Cause 2: fixture wellarchitected-organizational-report-unknown-id-refusals, step task#5 — GET /api/v1/agent-organizational-reports/00000000-0000-4000-8000-6c6bd00d4f2f/data?format=<OrganizationalReportFormat> with a well-formed UUID that names no report the caller is entitled to. Observe 404 ResourceNotFoundException instead of 403 AccessDeniedException with 'Caller is not authorized for organization <organizationId>'.
