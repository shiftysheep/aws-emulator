Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-with-saml-policy-arn-length-bounds
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-with-saml-policy-arn-length-bounds sts-assume-role-with-saml-policy-arns-arn-character-pattern sts-assume-role-with-web-identity-role-arn-length-bounds sts-saml-role-arn-character-pattern sts-transitive-tag-key-must-name-a-session-tag sts-web-identity-token-subject-mode-allowed-values
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRoleWithSAML|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRoleWithSAML|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|AssumeRoleWithWebIdentity|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRoleWithWebIdentity|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|AssumeRole|4xx->2xx|$.ErrorResponse
Issue-Key: sts|AssumeRole|4xx->2xx|status
Issue-Key: sts|GetWebIdentityToken|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 30a91ed268d3f709d49de21b35bec091b3d36ad0

# sts refusal paths diverge: validation order, error code, message text and a missing check

> _Note: this issue was identified against the code base at commit `30a91ed268d3f709d49de21b35bec091b3d36ad0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRoleWithSAML

## Description
Five net-new causes in the STS request-refusal path. They share one fault: when a request is invalid, the emulator decides WHICH check fires, and HOW the refusal is worded, differently from AWS — it validates the identity material before the request's own parameters, paraphrases the refusal sentence, renders an enum value set in the wrong order, and in one case runs no check at all. All five are sts; severity is the highest of the bundle (HIGH, from the accepted-request cause).

Cause 1 of 5 — AssumeRoleWithSAML validates the SAML provider before PolicyArns.
AWS: Smithy: AssumeRoleWithSAML.PolicyArns -> policyDescriptorListType of PolicyDescriptorType, whose member `arn` carries @length min 20 max 2048 and pattern ^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$. The recorded response shows AWS evaluating the request's own PolicyArns member BEFORE any lookup of the SAML provider named by PrincipalArn: HTTP 400 with Error.Code 'ValidationError' and the fixed sentence 'At least one ARN in the request is not an IAM Managed Policy ARN.' (code and sentence are recorded behavior only — ValidationError is not one of the operation's modeled errors; the sentence has no variable parts, it names no ARN).
Emulator: answers HTTP 400 but with Error.Code 'InvalidIdentityToken' and Error.Message "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: <uuid>; Proxy: null)" — i.e. it reaches the provider/assertion resolution step and never evaluates PolicyArns.
Why: a client that passes a bad session-policy ARN is told its identity token/provider is wrong. It retries the federation setup instead of fixing the ARN, and SDK retry/classification keyed on InvalidIdentityToken treats a permanent request defect as an identity problem.
Fix: AssumeRoleWithSAML's input validation — move the PolicyArns length/pattern check ahead of SAML provider resolution in the operation's handler, and emit ValidationError with the fixed sentence above.
Traces: sts-assume-role-with-saml-policy-arn-length-bounds#task#2 (representative), #task#3; sts-assume-role-with-saml-policy-arns-arn-character-pattern#task#2, #task#3.

Cause 2 of 5 — AssumeRoleWithWebIdentity validates the ID token before RoleArn.
AWS: Smithy: AssumeRoleWithWebIdentity.RoleArn is @required, target arnType, @length min 20 max 2048, pattern ^[\u0009\u000A\u000D\u0020-\u007E...]+$; WebIdentityToken is @required @length min 4 max 20000. The recording shows AWS refusing on RoleArn first: HTTP 400, Error.Code 'ValidationError', fixed message 'Request ARN is invalid' (no variable parts; recorded behavior only for the code).
Emulator: HTTP 400 with Error.Code 'InvalidIdentityToken' and message 'The ID Token provided is not a valid JWT. (You may see this error if you sent an Access Token)' — the token is parsed before the RoleArn length/pattern constraint is applied.
Why: the caller is pointed at its identity provider for a malformed role ARN, so the actual defect is unreportable; error-code-driven branches (InvalidIdentityToken vs ValidationError) take the wrong arm.
Fix: AssumeRoleWithWebIdentity's input validation — apply the RoleArn @length/@pattern constraint before web-identity token parsing in the operation's handler.
Traces: sts-assume-role-with-web-identity-role-arn-length-bounds#task#2 (cluster representative), #task#3.

Cause 3 of 5 — AssumeRoleWithSAML's invalid-ARN sentence is reworded per member.
AWS: for an ARN that violates arnType's pattern, AWS emits one fixed sentence regardless of which ARN member carried it: 'Request ARN is invalid'. The whole sentence is fixed text — it interpolates neither the member name nor the offending value.
Emulator: HTTP 400 with the same code but message 'Role ARN is invalid' — the member name has been substituted into the sentence.
Why: callers and test suites that match AWS's refusal text do not match; the divergence is purely in wording a client can assert on.
Fix: AssumeRoleWithSAML's validation/serializer path — emit the single fixed sentence 'Request ARN is invalid' for arnType pattern violations rather than composing a per-member sentence.
Traces: sts-saml-role-arn-character-pattern#task#2.

Cause 4 of 5 — AssumeRole accepts a TransitiveTagKeys entry that names no session tag.
AWS: Smithy: AssumeRole.Tags -> tagListType (@length 0..50) and AssumeRole.TransitiveTagKeys -> tagKeyListType (@length 0..50, member tagKeyType @length 1..128). AWS requires every transitive tag key to also appear as a key in Tags, and refuses otherwise with HTTP 400, ErrorResponse.Error.Type 'Sender', Error.Code 'InvalidParameterValue' and the fixed sentence 'The specified transitive tag key must be included in the requested tags.' (code and sentence are recorded behavior only — InvalidParameterValue is not among the operation's modeled errors; the sentence has no variable parts).
Emulator: answers HTTP 200 and mints a session, emitting no ErrorResponse at all.
Why: a request AWS rejects succeeds, and the session is created with a transitive tag key that corresponds to no session tag — so downstream role chaining sees a tag set the real service would never have produced, and negative-path tests pass against the emulator and fail against AWS.
Fix: AssumeRole's input validation — add the cross-member check that every TransitiveTagKeys entry matches a Tags key, raising the InvalidParameterValue refusal above.
Traces: sts-transitive-tag-key-must-name-a-session-tag#task#3.

Cause 5 of 5 — GetWebIdentityToken's enum-constraint message lists the value set in the wrong order.
AWS: Smithy: GetWebIdentityToken.SubjectMode targets webIdentityTokenSubjectModeType, an enum whose values are AWSIdentity and OriginIdentity. The recorded refusal is HTTP 400 with the standard constraint sentence "1 validation error detected: Value '<value>' at 'subjectMode' failed to satisfy constraint: Member must satisfy enum value set: [OriginIdentity, AWSIdentity]". The fixed text is '1 validation error detected: Value ... at ... failed to satisfy constraint: Member must satisfy enum value set: [...]'; the quoted value and the member path come from the request, and the bracketed set is AWS's own ordering for this enum — OriginIdentity first, AWSIdentity second — which is NOT the model's declaration order.
Emulator: emits the same sentence with the set as '[AWSIdentity, OriginIdentity]', i.e. in model-declaration order.
Why: clients and conformance suites that assert on the refusal text (the only machine-readable statement of the permitted set) see a different permitted-set rendering than AWS emits.
Fix: GetWebIdentityToken's validation/message formatting — render the subjectMode enum value set in AWS's order rather than the model's member order.
Traces: sts-web-identity-token-subject-mode-allowed-values#task#1 (representative), #task#2.

No already-open sts issue covers these: 20261221T045001Z-sts-assumerole-policyarns-length-pattern-refusal-does-not covers the AssumeRole (not SAML) PolicyArns refusal rendering, 20261225T222446Z-sts-5-net-new-causes covers AccessKeyId prefixes, and 20261029T191504Z / 20261209T105135Z cover vended-credential and MinimumSessionTokenSize members — all distinct from the five causes above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (89 fixtures, 346 steps, 286 passed, score 82.7%). Five divergence clusters with no owning issue and no blocking stub:

Cause 1 — fixture sts-assume-role-with-saml-policy-arn-length-bounds, step task#2, AssumeRoleWithSAML, verdict mismatch, status 400 -> 400:
  $.ErrorResponse.Error.Code: expected 'ValidationError', got 'InvalidIdentityToken'
  $.ErrorResponse.Error.Message: expected 'At least one ARN in the request is not an IAM Managed Policy ARN.', got "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: 444efb21-dbf2-49b6-8088-a2f778390e84; Proxy: null)"  [the request id is a per-run value and not part of the requirement]
  affected (4): sts-assume-role-with-saml-policy-arn-length-bounds#task#2, #task#3, sts-assume-role-with-saml-policy-arns-arn-character-pattern#task#2, #task#3

Cause 2 — fixture sts-assume-role-with-web-identity-role-arn-length-bounds, step task#2, AssumeRoleWithWebIdentity, status 400 -> 400:
  $.ErrorResponse.Error.Code: expected 'ValidationError', got 'InvalidIdentityToken'
  $.ErrorResponse.Error.Message: expected 'Request ARN is invalid', got 'The ID Token provided is not a valid JWT. (You may see this error if you sent an Access Token)'
  affected (2): #task#2, #task#3

Cause 3 — fixture sts-saml-role-arn-character-pattern, step task#2, AssumeRoleWithSAML, status 400 -> 400:
  $.ErrorResponse.Error.Message: expected 'Request ARN is invalid', got 'Role ARN is invalid'

Cause 4 — fixture sts-transitive-tag-key-must-name-a-session-tag, step task#3, AssumeRole, status expected 400, got 200:
  $.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'InvalidParameterValue', 'Message': 'The specified transitive tag key must be included in the requested tags.'}, 'RequestId': '<shaped-not-asserted>'}, got None)

Cause 5 — fixture sts-web-identity-token-subject-mode-allowed-values, step task#1, GetWebIdentityToken, status 400 -> 400:
  $.ErrorResponse.Error.Message: expected "1 validation error detected: Value 'CallerIdentity' at 'subjectMode' failed to satisfy constraint: Member must satisfy enum value set: [OriginIdentity, AWSIdentity]", got "... enum value set: [AWSIdentity, OriginIdentity]"
  affected (2): #task#1, #task#2

Model evidence (services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json): AssumeRoleWithSAML.RoleArn/PrincipalArn @required arnType @length 20..2048 + pattern; PolicyArns -> policyDescriptorListType(PolicyDescriptorType.arn @length 20..2048 + pattern); AssumeRoleWithWebIdentity.RoleArn @required arnType @length 20..2048, WebIdentityToken @required @length 4..20000; AssumeRole.Tags/TransitiveTagKeys @length 0..50 (tagKeyType @length 1..128); webIdentityTokenSubjectModeType values = [AWSIdentity, OriginIdentity].

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: replay fixture sts-assume-role-with-saml-policy-arn-length-bounds step task#2 — send AssumeRoleWithSAML with a valid-shaped PrincipalArn/SAMLAssertion and a PolicyArns[0].arn that violates arnType's length/pattern bound. Expect 400 ValidationError 'At least one ARN in the request is not an IAM Managed Policy ARN.'; observe 400 InvalidIdentityToken "Specified provider doesn't exist (...)". Same for #task#3 and both steps of sts-assume-role-with-saml-policy-arns-arn-character-pattern.
4. Cause 2: replay sts-assume-role-with-web-identity-role-arn-length-bounds step task#2 — AssumeRoleWithWebIdentity with a RoleArn outside @length 20..2048. Expect 400 ValidationError 'Request ARN is invalid'; observe 400 InvalidIdentityToken 'The ID Token provided is not a valid JWT. ...'.
5. Cause 3: replay sts-saml-role-arn-character-pattern step task#2 — AssumeRoleWithSAML with a RoleArn violating arnType's character pattern. Expect message 'Request ARN is invalid'; observe 'Role ARN is invalid'.
6. Cause 4: replay sts-transitive-tag-key-must-name-a-session-tag step task#3 — AssumeRole with TransitiveTagKeys naming a key absent from Tags. Expect 400 Sender/InvalidParameterValue 'The specified transitive tag key must be included in the requested tags.'; observe 200 with a minted session.
7. Cause 5: replay sts-web-identity-token-subject-mode-allowed-values steps task#1 and task#2 — GetWebIdentityToken with SubjectMode outside the enum. Expect the enum set rendered '[OriginIdentity, AWSIdentity]'; observe '[AWSIdentity, OriginIdentity]'.
