Issue-Source: trace-sweep-divergence
Issue-Trace: iam-create-login-profile-password-length-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-create-login-profile-password-length-bounds iam-create-policy-document-latin1-range-edge iam-create-policy-path-character-set-and-segments iam-role-create-trust-policy-character-range iam-create-role-permissions-boundary-length-edges iam-create-service-linked-role-service-name-length-edges iam-delete-saml-provider-arn-length-bounds iam-list-policies-granting-service-access-arn-length-bounds iam-human-readable-summary-locale-length-edges
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|CreateLoginProfile|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreatePolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreateRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|CreateRole|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|CreateServiceLinkedRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteSAMLProvider|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|DeleteSAMLProvider|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteSAMLProvider|4xx->4xx|status
Issue-Key: iam|ListPoliciesGrantingServiceAccess|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|ListPoliciesGrantingServiceAccess|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetHumanReadableSummary|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: iam|GetHumanReadableSummary|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|GetHumanReadableSummary|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# IAM input validation picks the wrong error code, wording and ordering for semantic refusals

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLoginProfile

## Description
Eight net-new causes sharing one fault: where AWS refuses a request with a SEMANTIC, service-authored refusal, the emulator substitutes its generic protocol-level constraint message, the wrong Error.Code, or performs the resource lookup first and refuses with a not-found instead. These are not message-formatting nits (that is a separate issue): the status, the code, or the whole decision differ.

Cause 1 of 8 — CreateLoginProfile rejects a non-printable password with the generic constraint message instead of AWS's password sentence.
AWS: Smithy: CreateLoginProfile.Password targets passwordType; error InvalidInputException (awsQueryError InvalidInput, 400). The recorded refusal is 400 with the service-authored message "The specified value for password is invalid. It must contain only printable ASCII characters." — that whole sentence is fixed text except the member name ("password"), which is the request member rendered lower-camel.
Emulator: answers "2 validation errors detected: Value at 'password' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'password' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$".
Why: AWS refuses this class with a prose, human-actionable sentence; a client matching on it (or a console surfacing it) gets a protocol-validation dump instead, and is additionally told the password was too short when it was not.
Fix: the CreateLoginProfile handler's validation — the printable-ASCII check on Password must raise the service's own InvalidInput sentence rather than falling through to the generic input-constraint walker.
Traces: iam-create-login-profile-password-length-bounds#task#3.

Cause 2 of 8 — CreatePolicy rejects a non-printable policy document with the generic constraint message.
AWS: Smithy: CreatePolicy.PolicyDocument targets policyDocumentType; error InvalidInputException (InvalidInput, 400). Recorded refusal: 400, message "The specified value for policyDocument is invalid. It must contain only printable ASCII characters." (fixed sentence; the member name is the variable part).
Emulator: "1 validation error detected: Value at 'policyDocument' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+".
Why: same as cause 1 — the refusal a policy-authoring client is written against never appears.
Fix: CreatePolicy's validation path.
Traces: iam-create-policy-document-latin1-range-edge#task#3 (also iam-create-policy-path-character-set-and-segments#task#3 and #task#4).

Cause 3 of 8 — CreateRole rejects a non-printable trust policy with the generic constraint message.
AWS: Smithy: CreateRole.AssumeRolePolicyDocument targets policyDocumentType; error InvalidInputException (InvalidInput, 400). Recorded refusal: 400, "The specified value for assumeRolePolicyDocument is invalid. It must contain only printable ASCII characters."
Emulator: "1 validation error detected: Value at 'assumeRolePolicyDocument' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+".
Why: same class; role-creation clients see a different refusal text for the commonest trust-policy mistake.
Fix: CreateRole's validation path (shared printable-ASCII check with causes 1 and 2).
Traces: iam-role-create-trust-policy-character-range#task#1.

Cause 4 of 8 — CreateRole uses Error.Code ValidationError where AWS uses InvalidInput for a PermissionsBoundary length violation.
AWS: Smithy: CreateRole declares InvalidInputException with awsQueryError code InvalidInput and HTTP 400. The recorded refusal for an out-of-bounds PermissionsBoundary is 400 with Error.Code "InvalidInput".
Emulator: 400 with Error.Code "ValidationError".
Why: SDK clients branch on the error code, not the message — code InvalidInput is a modeled InvalidInputException the caller can catch, while ValidationError is the generic protocol code and is not one of this operation's modeled errors. Retry/handling logic keyed on InvalidInputException never fires.
Fix: CreateRole's validation — classify permissions-boundary bound violations as the modeled InvalidInputException instead of the generic validation error.
Traces: iam-create-role-permissions-boundary-length-edges#task#2.

Cause 5 of 8 — CreateServiceLinkedRole checks the character set before the length bound, so an empty AWSServiceName is refused for the wrong reason.
AWS: Smithy: CreateServiceLinkedRole.AWSServiceName is @required, @length min 1 max 128, @pattern "^[\\w+=,.@-]+$". For a zero-length value AWS reports the LENGTH violation: "1 validation error detected: Value at 'aWSServiceName' failed to satisfy constraint: Member must have length greater than or equal to 1" (note AWS's lower-camel rendering of the member as aWSServiceName).
Emulator: reports the charset refusal instead — "The specified value for aWSServiceName is invalid. It must contain only alphanumeric characters and/or the following: +=,.@_-".
Why: the caller is told to fix the characters of a value that has none; the actionable fact (the field is empty) is lost. It also shows the two checks run in the opposite order from AWS, which will mis-report every member that violates both.
Fix: CreateServiceLinkedRole's validation ordering — evaluate @length before @pattern, matching AWS's precedence.
Traces: iam-create-service-linked-role-service-name-length-edges#task#1.

Cause 6 of 8 — DeleteSAMLProvider looks the provider up before validating the ARN, answering 404 NoSuchEntity where AWS answers 400 ValidationError.
AWS: Smithy: DeleteSAMLProvider.SAMLProviderArn is @required with @length 20..2048 and the operation models both InvalidInputException (InvalidInput, 400) and NoSuchEntityException (NoSuchEntity, 404). For an ARN that exceeds the bound / cannot be parsed, the recorded answer is 400, Error.Code "ValidationError", message "Invalid ARN:  Could not be parsed!" — that whole string is fixed text (including its double space), with no request value interpolated.
Emulator: 404 with Error.Code "NoSuchEntity" and message "Manifest not found for arn <arn>".
Why: an unparseable ARN is a client-side input error (400, retry after fixing the argument) but is reported as a missing resource (404), so a caller distinguishing "I sent garbage" from "it is gone" takes the wrong branch — and idempotent delete logic that swallows NoSuchEntity silently swallows a malformed request.
Fix: DeleteSAMLProvider's handler — validate/parse the ARN before any state lookup.
Traces: iam-delete-saml-provider-arn-length-bounds#task#3.

Cause 7 of 8 — ListPoliciesGrantingServiceAccess reports an unparseable ARN with the wrong code and a value-echoing message.
AWS: Smithy: the operation models InvalidInputException (InvalidInput, 400) and NoSuchEntityException (404). The recorded refusal for an over-long entity ARN is 400 with Error.Code "ValidationError" and the same fixed message "Invalid ARN:  Could not be parsed!".
Emulator: 400 (status agrees) but Error.Code "InvalidInput" and message "Invalid Entity Arn: <the submitted arn>".
Why: the code and message both differ, so a client cannot tell this refusal apart from the other InvalidInput refusals of the same operation; and echoing a 2 KB ARN where AWS echoes nothing bloats the refusal.
Fix: ListPoliciesGrantingServiceAccess's ARN validation — emit the service's fixed unparseable-ARN refusal under code ValidationError, with no value interpolation.
Traces: iam-list-policies-granting-service-access-arn-length-bounds#task#4 (also #task#6).

Cause 8 of 8 — GetHumanReadableSummary resolves the delegation request before validating the locale.
AWS: recorded behavior only (the operation is not in the public reference). AWS refuses an unsupported locale with 400, Error.Code "ValidationError", message "Locale is not supported" — entirely fixed text — and does so BEFORE deciding whether the named delegation request exists.
Emulator: 404 with Error.Code "NoSuchEntity" and message "DelegationRequest not found: <id>".
Why: the caller is told the resource is absent when the actual fault is the locale argument; retrying with a valid locale is never suggested, and a caller that treats 404 as terminal gives up on a request that would succeed.
Fix: GetHumanReadableSummary's handler — argument validation must precede the state lookup.
Traces: iam-human-readable-summary-locale-length-edges#task#3.

## Evidence
Cause 1 — CreateLoginProfile 400/400: expected 'The specified value for password is invalid. It must contain only printable ASCII characters.', actual "2 validation errors detected: Value at 'password' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'password' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$".
Cause 2 — CreatePolicy 400/400: expected 'The specified value for policyDocument is invalid. It must contain only printable ASCII characters.', actual "1 validation error detected: Value at 'policyDocument' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+".
Cause 3 — CreateRole 400/400: expected 'The specified value for assumeRolePolicyDocument is invalid. It must contain only printable ASCII characters.', actual the generic pattern message for assumeRolePolicyDocument.
Cause 4 — CreateRole 400/400: Error.Code expected 'InvalidInput', actual 'ValidationError'.
Cause 5 — CreateServiceLinkedRole 400/400: expected "1 validation error detected: Value at 'aWSServiceName' failed to satisfy constraint: Member must have length greater than or equal to 1", actual 'The specified value for aWSServiceName is invalid. It must contain only alphanumeric characters and/or the following: +=,.@_-'.
Cause 6 — DeleteSAMLProvider: status expected 400, got 404; Error.Code expected 'ValidationError', got 'NoSuchEntity'; message expected 'Invalid ARN:  Could not be parsed!', got 'Manifest not found for arn arn:aws:iam::<account>:saml-provider/<name>'.
Cause 7 — ListPoliciesGrantingServiceAccess 400/400: Error.Code expected 'ValidationError', got 'InvalidInput'; message expected 'Invalid ARN:  Could not be parsed!', got 'Invalid Entity Arn: <submitted arn>'.
Cause 8 — GetHumanReadableSummary: status expected 400, got 404; Error.Code expected 'ValidationError', got 'NoSuchEntity'; message expected 'Locale is not supported', got 'DelegationRequest not found: <id>'.

## Steps to Reproduce
1. iam-create-login-profile-password-length-bounds step task#3 — CreateLoginProfile with a password containing a non-printable character.
2. iam-create-policy-document-latin1-range-edge step task#3 — CreatePolicy with a document containing a non-printable character.
3. iam-role-create-trust-policy-character-range step task#1 — CreateRole with such an AssumeRolePolicyDocument.
4. iam-create-role-permissions-boundary-length-edges step task#2 — CreateRole with an out-of-bounds PermissionsBoundary; read Error.Code.
5. iam-create-service-linked-role-service-name-length-edges step task#1 — CreateServiceLinkedRole with an empty AWSServiceName.
6. iam-delete-saml-provider-arn-length-bounds step task#3 — DeleteSAMLProvider with an unparseable/over-long ARN.
7. iam-list-policies-granting-service-access-arn-length-bounds step task#4 — same with an entity ARN.
8. iam-human-readable-summary-locale-length-edges step task#3 — GetHumanReadableSummary with an unsupported locale.
