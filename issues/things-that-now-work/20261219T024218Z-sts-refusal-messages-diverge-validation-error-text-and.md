Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-optional-feature-permissions
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-optional-feature-permissions sts-assume-role-unauthorized-role sts-assume-role-policy-arn-length-bounds sts-assume-role-policy-arns-arn-character-pattern sts-get-certificate-session-without-workload-identity sts-issue-workload-identity-context-caller-refusals
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|GetCertificate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|IssueWorkloadIdentityContext|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Related: 20261219T024218Z-sts-refuses-on-authorization-or-feature-state-before.md
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0ece54d3e87d72039f4de954348b749dcbba134d

# sts refusal messages diverge: validation-error text and the AccessDenied trailer

> _Note: this issue was identified against the code base at commit `0ece54d3e87d72039f4de954348b749dcbba134d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Four net-new causes in the sts emulator share one root fault: the refusal is classified correctly (status and Error.Code match the recording) but the Error.Message the emulator writes is not the message AWS words for that error class — a trailer is appended that AWS does not send on this denial, or the standard single-validation-error sentence is rendered with the wrong parts. The message is part of the contract, so each of the four must be closed.

Cause 1 of 4: AssumeRole's sts:SetSourceIdentity AccessDenied appends an authorization-details trailer this denial does not carry.
AWS: recorded behavior (the model documents only the error classes, not the sentence). For this denial AWS answers HTTP 403, Error.Code 'AccessDenied', and the message ends at the deny sentence: fixed text "User: <caller-arn> is not authorized to perform: <action> on resource: <resource-arn>", where the caller ARN, the action (here sts:SetSourceIdentity) and the role ARN are taken from the request and the emulator's state. Nothing follows it.
Emulator: appends ". Go to https://<region>.console.aws.amazon.com/iam/home?region=<region>#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>" to the same sentence. The trailer and its authorization id are emulator-generated per request.
Why: clients and tests that assert on the deny message (and humans reading it) get a pointer to an authorization-details record that does not exist, and the message no longer equals AWS's for this denial class. Note the open issue 20261218T205448Z-sts-authorization-denials-carry-the-wrong-authorization-details.md describes the same trailer fault for other denials; it does not carry this fixture step's replay key, so this cause is filed here.
Fix: the AssumeRole handler's authorization-denial path — emit the trailer only for the denial classes AWS attaches it to, and never synthesise an authorization id for this one.
Traces: sts-assume-role-optional-feature-permissions#task#3 (same cluster: #task#4, and sts-assume-role-unauthorized-role#task#2).

Cause 2 of 4: AssumeRole's PolicyArns member-ARN length refusal is worded differently from AWS's.
AWS: Smithy AssumeRole.PolicyArns targets policyDescriptorListType whose member arn is bounded (arnType-style @length max 2048). An over-long member ARN is a constraint violation answered HTTP 400 with the standard sentence, which renders the offending LIST MEMBER in AWS's PolicyDescriptorType(arn=<arn>) form inside the quoted value and names the member path; the recorded expectation carries exactly that rendering (expected message begins 'PolicyDescriptorType(arn=arn:aws:iam::<account>:policy/<path>...'). Fixed text is the '1 validation error detected: Value ... failed to satisfy constraint: ...' frame plus the PolicyDescriptorType(arn=) rendering; the ARN itself and the limit are variable.
Emulator: status 400 and Error.Code match, but $.ErrorResponse.Error.Message is a different string — the emulator does not render the policy-descriptor list member the way AWS does in its validation sentence.
Why: a client parsing the validation message to find which policy ARN was rejected cannot locate it, and message-equality assertions against AWS fail.
Fix: the AssumeRole validation-error serializer — render a rejected policyArns member as PolicyDescriptorType(arn=...) inside the standard validation sentence.
Traces: sts-assume-role-policy-arn-length-bounds#task#6 (same cluster: sts-assume-role-policy-arns-arn-character-pattern#task#5).

Cause 3 of 4: GetCertificate's validation refusal text diverges.
AWS: Smithy GetCertificate.CertificateSigningRequest is required, @length 1..32768 with @pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$, and MaxDurationSeconds @range 3600..43200. A violating request is refused HTTP 400 with the standard sentence "1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: <constraint clause>" — the recorded expectation quotes the offending value verbatim and names the member; the frame and the constraint clause are fixed text for the class, the value/member/limit come from the request and the model.
Emulator: same 400 and same Error.Code, different Error.Message — the emulator's rendering of the same single-constraint violation does not match AWS's sentence.
Why: the message is the only place the member and the limit are named, so a caller cannot tell which field of the certificate request was rejected or why.
Fix: GetCertificate's input validation / validation-error serializer — emit AWS's single-validation-error sentence with the quoted value, the member path and the constraint clause.
Traces: sts-get-certificate-session-without-workload-identity#task#9.

Cause 4 of 4: IssueWorkloadIdentityContext inlines the whole AttestationDocument in the length-violation message where AWS elides it.
AWS: Smithy IssueWorkloadIdentityContext.AttestationDocument is required with @length min 1 max 2048. When it is too long AWS omits the offending value and names only the member: fixed text "1 validation error detected: Value at 'attestationDocument' failed to satisfy constraint: Member must have length less than or equal to 2048" — the member name and the limit are the variable parts, and the absence of a quoted value is the rule for this member.
Emulator: emits the value-quoting form instead — "1 validation error detected: Value '<entire attestation document>' at 'attestationDocument' failed to satisfy constraint: ..." — echoing the full oversize document back to the caller.
Why: the response reflects the whole (potentially sensitive, multi-kilobyte) attestation document back to the client, and the message does not match AWS's, so clients asserting on the refusal text fail.
Fix: the IssueWorkloadIdentityContext validation-error serializer — use the value-elided 'Value at '<member>'' form for attestationDocument rather than the value-quoting form.
Traces: sts-issue-workload-identity-context-caller-refusals#task#9 (same cluster: #task#10).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (76 fixtures, 300 steps, 242 passed). In all four clusters the HTTP status matches and only $.ErrorResponse.Error.Message diverges:

Cause 1 — sts-assume-role-optional-feature-permissions#task#3 (AssumeRole), status 403 both sides, affected 3 steps:
  expected 'User: arn:aws:iam::000000000000:user/emulator is not authorized to perform: sts:SetSourceIdentity on resource: arn:aws:iam::000000000000:role/<role>'
  got     the same sentence followed by '. Go to https://us-west-2.console.aws.amazon.com/iam/home?region=us-west-2#/authorization-details/<id> for complete details, or call the GetRequestAuthorizationDetails API with the following authorization id: <id>'

Cause 2 — sts-assume-role-policy-arn-length-bounds#task#6 (AssumeRole), status 400 both sides, affected 2 steps:
  $.ErrorResponse.Error.Message value_mismatch; the expected text renders the rejected list member as 'PolicyDescriptorType(arn=arn:aws:iam::000000000000:policy/<path>/xxxx…)' (over-long ARN), the emulator's text differs.

Cause 3 — sts-get-certificate-session-without-workload-identity#task#9 (GetCertificate), status 400 both sides:
  $.ErrorResponse.Error.Message value_mismatch; expected "1 validation error detected: Value 'AAAA…' at '<member>' failed to satisfy constraint: …" (value quoted verbatim), the emulator's text differs.

Cause 4 — sts-issue-workload-identity-context-caller-refusals#task#9 (IssueWorkloadIdentityContext), status 400 both sides, affected 2 steps:
  expected "1 validation error detected: Value at 'attestationDocument' failed to satisfy constraint: Member must have length less than or equal to 2048"
  got     "1 validation error detected: Value '{\"k\":\"aaaa…\"}' at 'attestationDocument' failed to satisfy constraint: …" — the full document is echoed into the message.

Model grounding: smithy_query on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json — AssumeRole.PolicyArns -> policyDescriptorListType; GetCertificate.CertificateSigningRequest required @length 1..32768 @pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$, MaxDurationSeconds @range 3600..43200; IssueWorkloadIdentityContext.AttestationDocument required @length 1..2048.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture sts-assume-role-optional-feature-permissions, step task#3 — AssumeRole requesting SourceIdentity without the sts:SetSourceIdentity grant. Expect the 403 AccessDenied message to stop at '... on resource: <role arn>'; observe the appended console/authorization-id trailer.
4. Cause 2: replay fixture sts-assume-role-policy-arn-length-bounds, step task#6 — AssumeRole with a PolicyArns member ARN longer than the modelled bound. Compare Error.Message against the recorded sentence that renders the member as PolicyDescriptorType(arn=...).
5. Cause 3: replay fixture sts-get-certificate-session-without-workload-identity, step task#9 — GetCertificate with a constraint-violating input. Compare Error.Message against the recorded '1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: ...' sentence.
6. Cause 4: replay fixture sts-issue-workload-identity-context-caller-refusals, step task#9 — IssueWorkloadIdentityContext with an AttestationDocument longer than 2048 bytes. Expect "1 validation error detected: Value at 'attestationDocument' failed to satisfy constraint: Member must have length less than or equal to 2048"; observe the full document quoted into the message.
