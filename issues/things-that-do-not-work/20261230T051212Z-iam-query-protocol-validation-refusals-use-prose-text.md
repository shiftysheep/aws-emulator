Issue-Source: trace-sweep-divergence
Issue-Trace: iam-reset-service-specific-credential-id-pattern-edges
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-reset-service-specific-credential-id-pattern-edges iam-service-specific-credential-delete-id-pattern iam-upload-ssh-public-key-body-latin1-boundary
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|ResetServiceSpecificCredential|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|DeleteServiceSpecificCredential|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: iam|UploadSSHPublicKey|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 61de967c7b88c2d30e51073e9b393f2be8fdeecf

# IAM query-protocol validation refusals use prose text instead of AWS's validation-error form

> _Note: this issue was identified against the code base at commit `61de967c7b88c2d30e51073e9b393f2be8fdeecf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ResetServiceSpecificCredential

## Description
Three net-new causes, one fault class: for these three operations the emulator does not use AWS's constraint-violation message form at all. It answers 400 with a hand-written English sentence ("The specified value for <member> is invalid. It must contain only ...") where AWS answers 400 with the standard "N validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" sentence. The HTTP status (400) and the error code agree in all three; only $.ErrorResponse.Error.Message diverges, so these three operations are bypassing the shared query-protocol constraint-violation renderer entirely and emitting a bespoke string.

Note: the open issue 20261229T114213Z-iam-constraint-violation-messages-render-pattern-enum-and.md covers a DIFFERENT defect in that shared renderer (anchors/char-class/enum-ordering/nullability detail inside a message that IS in AWS's form). It does not cover these three operations, whose messages are not in AWS's form at all, and none of these three replay keys appear in it.

Cause 1 of 3 - ResetServiceSpecificCredential, the ServiceSpecificCredentialId pattern refusal is prose.
AWS: Smithy: ResetServiceSpecificCredential.ServiceSpecificCredentialId targets serviceSpecificCredentialId, @required, @length min 20 / max 128, @pattern "^[\\w]+$"; the operation's only modeled error is NoSuchEntityException (awsQueryError NoSuchEntity, 404), so an input that violates the pattern is refused by the protocol validation layer. The recorded refusal is HTTP 400 with Error.Code matching and Error.Message "1 validation error detected: Value at 'serviceSpecificCredentialId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w]+". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: the error count, the member name rendered lower-camel from the request member (serviceSpecificCredentialId), and the pattern literal for that member - which AWS renders UNANCHORED, i.e. "[\\w]+" and not the model trait's "^[\\w]+$".
Emulator: answers 400 with Error.Message "The specified value for serviceSpecificCredentialId is invalid. It must contain only alphanumeric characters." - a sentence AWS never emits for any constraint violation, and one that also misstates the rule (@pattern [\\w]+ admits the underscore, which is not alphanumeric).
Why: a client that parses IAM validation refusals - the AWS SDKs' own error-message surfacing, and any test or retry policy keyed on the "N validation error detected" prefix - cannot recognise this response as a constraint violation, and a caller reading the message is told the wrong accepted character set.
Fix: the input-validation path of this operation's handler - route its member-constraint refusals through the shared query-protocol constraint-violation message renderer rather than emitting an operation-local string.
Traces: iam-reset-service-specific-credential-id-pattern-edges#task#2.

Cause 2 of 3 - DeleteServiceSpecificCredential, the same member, the same prose.
AWS: Smithy: DeleteServiceSpecificCredential.ServiceSpecificCredentialId targets serviceSpecificCredentialId, @required, @length 20..128, @pattern "^[\\w]+$"; modeled error NoSuchEntityException (NoSuchEntity, 404). Recorded refusal: 400 with "1 validation error detected: Value at 'serviceSpecificCredentialId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w]+" - same fixed text and same variable parts as cause 1.
Emulator: 400 with "The specified value for serviceSpecificCredentialId is invalid. It must contain only alphanumeric characters."
Why: same client breakage as cause 1, on the delete path, so a caller cannot distinguish a malformed id from any other refusal by message shape.
Fix: same - this operation's validation path must use the shared renderer.
Traces: iam-service-specific-credential-delete-id-pattern#task#3 (also #task#4).

Cause 3 of 3 - UploadSSHPublicKey, the SSHPublicKeyBody character-class refusal is prose.
AWS: Smithy: UploadSSHPublicKey.SSHPublicKeyBody targets publicKeyMaterialType, @required, @length 1..16384, @pattern "^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$"; modeled errors include InvalidPublicKeyException (InvalidPublicKey, 400) and UnrecognizedPublicKeyEncodingException (400), but a character-class violation is refused by protocol validation. Recorded refusal: 400 with "1 validation error detected: Value at 'sSHPublicKeyBody' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+". Fixed text as in cause 1; variable parts are the member name - note AWS lower-cames only the FIRST letter of an acronym member, giving 'sSHPublicKeyBody' - and the unanchored pattern literal, which for this member AWS renders as the collapsed \\u0020-\\u00FF range (unlike addPrivateKey, where AWS splits it).
Emulator: 400 with "The specified value for sSHPublicKeyBody is invalid. It must contain only printable ASCII characters." The member name is already right, so only the sentence form and the stated rule are wrong - and the stated rule is wrong twice over, since the accepted class includes tab/LF/CR and the whole Latin-1 high band, not just printable ASCII.
Why: a caller uploading a key with a legal high-range byte is told printable ASCII is required; a caller whose key is genuinely rejected gets a message no AWS-compatible parser recognises.
Fix: this operation's validation path - same shared renderer, with the per-member pattern literal rendered unanchored.
Traces: iam-upload-ssh-public-key-body-latin1-boundary#task#2.

## Evidence
Cause 1 - ResetServiceSpecificCredential, status 400 vs 400, code matching; expected Error.Message "1 validation error detected: Value at 'serviceSpecificCredentialId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w]+", actual "The specified value for serviceSpecificCredentialId is invalid. It must contain only alphanumeric characters."
Cause 2 - DeleteServiceSpecificCredential, status 400 vs 400, code matching; expected Error.Message "1 validation error detected: Value at 'serviceSpecificCredentialId' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\w]+", actual "The specified value for serviceSpecificCredentialId is invalid. It must contain only alphanumeric characters." (2 affected steps)
Cause 3 - UploadSSHPublicKey, status 400 vs 400, code matching; expected Error.Message "1 validation error detected: Value at 'sSHPublicKeyBody' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+", actual "The specified value for sSHPublicKeyBody is invalid. It must contain only printable ASCII characters."
In all three the status and Error.Code match AWS and only $.ErrorResponse.Error.Message diverges, which localises the fault to message construction and not to the accept/reject decision.

## Steps to Reproduce
1. Replay fixture iam-reset-service-specific-credential-id-pattern-edges, step task#2: it submits a ServiceSpecificCredentialId containing a character outside [\\w] and compares $.ErrorResponse.Error.Message.
2. Replay fixture iam-service-specific-credential-delete-id-pattern, steps task#3 and task#4: same member, DeleteServiceSpecificCredential.
3. Replay fixture iam-upload-ssh-public-key-body-latin1-boundary, step task#2: it submits an SSHPublicKeyBody at the Latin-1 boundary and compares $.ErrorResponse.Error.Message.
In each case the response is 400 with a matching Error.Code but a message that is not in AWS's "N validation error detected: ..." form.
