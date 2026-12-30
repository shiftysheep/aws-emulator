Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.server-certificate-body-outside-latin1-rejected iam.server-certificate-chain-out-of-range-character-rejected iam.upload-server-certificate-chain-length-bounds-rejected iam.upload-server-certificate-private-key-outside-charset-rejected iam.signing-certificate-id-off-pattern-rejected iam.enable-mfa-device-non-digit-code-rejected iam.change-password-old-password-outside-latin1-rejected iam.change-password-empty-old-password-rejected iam.context-keys-for-custom-policy-document-length-bounds iam.create-policy-whitespace-past-model-document-length-accepted iam.delete-aws-managed-policy-rejected iam.create-workload-identity-template-malformed-attestation-policy-rejected iam.last-accessed-job-id-read-by-another-principal-rejected iam.last-accessed-report-for-instance-profile-arn-rejected iam.policies-granting-service-access-follows-live-policies-not-the-report
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.server-certificate-body-outside-latin1-rejected|run#10|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: iam.server-certificate-chain-out-of-range-character-rejected|run#7|AssertionError|assert (code, message) == ("ValidationError", (
Issue-Key: iam.upload-server-certificate-chain-length-bounds-rejected|run#8|AssertionError|assert got == (
Issue-Key: iam.upload-server-certificate-private-key-outside-charset-rejected|run#8|AssertionError|assert got == ("ValidationError", _CHARSET_MSG), (
Issue-Key: iam.signing-certificate-id-off-pattern-rejected|run#14|AssertionError|assert message == expected, f"refusal message was {message!r}, expected {expected!r}"
Issue-Key: iam.enable-mfa-device-non-digit-code-rejected|run#16|AssertionError|assert (code, message) == ("ValidationError", (
Issue-Key: iam.change-password-old-password-outside-latin1-rejected|run#20|AssertionError|assert message == (
Issue-Key: iam.change-password-empty-old-password-rejected|run#21|AssertionError|assert message.startswith(head) and set(message[len(head):].split("; ")) == clauses, (
Issue-Key: iam.context-keys-for-custom-policy-document-length-bounds|run#10|AssertionError|assert got == want, f"a {_MAX_DOCUMENT + 1}-character document gave {got[0]!r} {got[1][:600]!r}"
Issue-Key: iam|CreatePolicy|ValidationError
Issue-Key: iam.delete-aws-managed-policy-rejected|run#14|AssertionError|assert (code, message) == (
Issue-Key: iam.create-workload-identity-template-malformed-attestation-policy-rejected|_error#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: iam.last-accessed-job-id-read-by-another-principal-rejected|_refusal#26|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {out!r}")
Issue-Key: iam.last-accessed-report-for-instance-profile-arn-rejected|run#19|AssertionError|assert got == want, f"a report on the instance profile's ARN answered {got!r}, expected {want!r}"
Issue-Key: iam.policies-granting-service-access-follows-live-policies-not-the-report|run#19|AssertionError|assert _services(frozen) == {"sqs"}, (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5d88a9efd25df46410906272f24209c8504087bd

# IAM: 8 net-new causes — generic model-validation text replaces IAM's refusal wording, plus policy-length, managed-policy delete, workload-identity and last-accessed divergences

> _Note: this issue was identified against the code base at commit `5d88a9efd25df46410906272f24209c8504087bd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UploadServerCertificate, UploadSigningCertificate, ChangePassword, EnableMFADevice, CreatePolicy, DeletePolicy, CreateWorkloadIdentityTemplate, GetServiceLastAccessedDetails, GenerateServiceLastAccessedDetails

## Description
Cause 1 of 8: charset/pattern refusals on string members answer with the generic model-constraint text instead of IAM's own wording.
AWS: for a member whose value falls outside the allowed character set, IAM answers ValidationError with 'The specified value for <member> is invalid. It must contain only printable ASCII characters.' (certificateBody, certificateChain, privateKey, policyDocument), 'The specified value for certificateId is invalid. It must contain only alphanumeric characters.' and 'The specified value for authenticationCode is invalid. It must be a six-digit decimal number.' The fixed text is that sentence pair; the only variable part is the member name.
Emulator: ValidationError with "1 validation error detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: ..." (and the two-error variant for an empty value).
Why: clients and operators matching IAM's documented refusal do not recognise it, and the emulator leaks the model's regex instead of the service's explanation.
Fix: the IAM request-validation layer's message rendering for these members.
Traces: iam.server-certificate-body-outside-latin1-rejected, iam.server-certificate-chain-out-of-range-character-rejected, iam.upload-server-certificate-chain-length-bounds-rejected, iam.upload-server-certificate-private-key-outside-charset-rejected, iam.signing-certificate-id-off-pattern-rejected, iam.enable-mfa-device-non-digit-code-rejected.

Cause 2 of 8: where IAM DOES emit the model-constraint text, the emulator renders it differently — the anchored pattern and extra constraints leak.
AWS: ChangePassword's oldPassword refusal is "1 validation error detected: Value at 'oldPassword' failed to satisfy constraint: Member must satisfy regular expression pattern: [\u0009\u000A\u000D\u0020-\u00FF]+" — the pattern is reported UNANCHORED and only the broken constraint is listed. GetContextKeysForCustomPolicy's list member lists the member's constraints as 'Member must satisfy constraint: [Member must have length less than or equal to 131072, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: [\u0009\u000A\u000D\u0020-\u007E\u00A1-\u00FF]+]'.
Emulator: emits '^[...]+$' with the anchors, reports a second length error AWS does not report for an empty oldPassword, and renders the policyInputList constraint list with the wrong character class and an extra 'Member must not be null'.
Why: the refusal text is a requirement; tests pinned to AWS's exact rendering fail on text that only looks similar.
Fix: the validation-message renderer (pattern normalisation and the constraint list it prints).
Traces: iam.change-password-old-password-outside-latin1-rejected, iam.change-password-empty-old-password-rejected, iam.context-keys-for-custom-policy-document-length-bounds.

Cause 3 of 8: CreatePolicy refuses a document whose excess over the modelled maximum is whitespace, which AWS accepts.
AWS: the 131072-character bound is applied to the document AWS measures; a document padded past it with whitespace is ACCEPTED and the policy is created (an empty document, by contrast, is refused with the Cause 1 wording for policyDocument).
Emulator: ValidationError "1 validation error detected: Value at 'policyDocument' failed to satisfy constraint: Member must have length less than or equal to 131072", so the policy is never created.
Why: valid policies are rejected — a client whose generated document carries trailing whitespace cannot create it at all.
Fix: CreatePolicy's document-length validation (what is measured, and the refusal wording for the genuinely invalid cases).
Traces: iam.create-policy-whitespace-past-model-document-length-accepted.

Cause 4 of 8: DeletePolicy of an AWS managed policy answers the wrong code and message.
AWS: ('AccessDenied', 'Cannot delete policies outside your own account.') — fixed text, no variable parts.
Emulator: ('InvalidInput', 'Policy arn:aws:iam::aws:policy/<name> is an AWS managed policy, which cannot be deleted.').
Why: the refusal is classified as a bad request rather than an authorization failure, so retry/alert logic keyed on the code behaves differently.
Fix: the DeletePolicy handler's refusal for ARNs outside the account.
Traces: iam.delete-aws-managed-policy-rejected.

Cause 5 of 8: CreateWorkloadIdentityTemplate accepts a malformed AttestationPolicy.
AWS: a malformed attestation policy document is refused and no template is created.
Emulator: a 200 carrying Name, TemplateId, Arn and AttestationPolicy {'Version': '2012-10-17'} — the malformed document is stored.
Why: an unusable template is created and the validation a client depends on never fires.
Fix: CreateWorkloadIdentityTemplate's attestation-policy validation.
Traces: iam.create-workload-identity-template-malformed-attestation-policy-rejected.

Cause 6 of 8: GetServiceLastAccessedDetails serves another principal's job.
AWS: a last-accessed job is private to the principal that generated it; another principal reading it is refused with ('NoSuchEntity', 'Job <job-id> does not exist.') — fixed text with the requested JobId — and the same holds for GetServiceLastAccessedDetailsWithEntities and in the reverse direction.
Emulator: the call returns the job (JobStatus COMPLETED, JobType SERVICE_LEVEL, ServicesLastAccessed …) to a principal that did not create it.
Why: one principal reads another's access report — an information disclosure AWS prevents.
Fix: the last-accessed job store must scope jobs to their generating principal and refuse others with NoSuchEntity.
Traces: iam.last-accessed-job-id-read-by-another-principal-rejected.

Cause 7 of 8: GenerateServiceLastAccessedDetails on an instance-profile ARN answers the wrong message.
AWS: ('InvalidInput', 'Invalid Entity Arn: <arn> is not supported.') — fixed text with the requested ARN.
Emulator: ('InvalidInput', 'ARN <arn> is not valid: Arn must be the ARN of an IAM user, group, role or managed policy').
Why: clients matching the documented refusal text do not recognise it.
Fix: the Arn validation message in GenerateServiceLastAccessedDetails.
Traces: iam.last-accessed-report-for-instance-profile-arn-rejected.

Cause 8 of 8: a completed last-accessed report follows live policy state instead of the snapshot taken when it was generated.
AWS: the report reflects the policies in effect at generation time; attaching another service's policy afterwards does not change a completed report.
Emulator: the completed report grew to cover ['sns', 'sqs'] after it was generated with sqs only.
Why: a client comparing two reports to see what changed sees the same (current) answer twice; the report is not a point-in-time artefact.
Fix: snapshot the evaluated policies when the job is generated and serve the report from that snapshot.
Traces: iam.policies-granting-service-access-follows-live-policies-not-the-report.

## Evidence
Cause 1: "refusal message was \"1 validation error detected: Value at 'certificateBody' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+\", expected 'The specified value for certificateBody is invalid. It must contain only printable ASCII characters.'" (same shape for certificateChain, privateKey, certificateId → '... only alphanumeric characters.', authenticationCode → '... must be a six-digit decimal number.').
Cause 2: emulator emits '^[\\u0009\\u000A\\u000D\\u0020-\\u00FF]+$' and a second length error; AWS emits the unanchored pattern alone. For policyInputList the emulator adds 'Member must not be null' and uses the \\u0020-\\u00FF class instead of \\u0020-\\u007E\\u00A1-\\u00FF.
Cause 3: 'An error occurred (ValidationError) when calling the CreatePolicy operation: 1 validation error detected: Value at \'policyDocument\' failed to satisfy constraint: Member must have length less than or equal to 131072' where the create must succeed.
Cause 4: got ('InvalidInput', 'Policy arn:aws:iam::aws:policy/IAMReadOnlyAccess is an AWS managed policy, which cannot be deleted.'); expected ('AccessDenied', 'Cannot delete policies outside your own account.').
Cause 5: "expected a refusal, but the call succeeded: {'Name': ..., 'TemplateId': ..., 'AttestationPolicy': {'Version': '2012-10-17'}}".
Cause 6: "the call was expected to be refused but returned {'JobStatus': 'COMPLETED', 'JobType': 'SERVICE_LEVEL', ...}"; expected ('NoSuchEntity', 'Job <job-id> does not exist.').
Cause 7: got ('InvalidInput', 'ARN <arn> is not valid: Arn must be the ARN of an IAM user, group, role or managed policy'); expected ('InvalidInput', 'Invalid Entity Arn: <arn> is not supported.').
Cause 8: "the completed report now covers ['sns', 'sqs']; it was generated with sqs only".

## Steps to Reproduce
Cause 1/2: call UploadServerCertificate with a certificateBody/certificateChain/privateKey containing U+0100, UploadSigningCertificate with an off-pattern CertificateId, EnableMFADevice with a non-digit code, ChangePassword with an empty and with a non-Latin-1 OldPassword, GetContextKeysForCustomPolicy with a 131073-character document — compare each message with AWS's.
Cause 3: CreatePolicy with a document padded past 131072 characters with whitespace.
Cause 4: DeletePolicy(PolicyArn='arn:aws:iam::aws:policy/IAMReadOnlyAccess').
Cause 5: CreateWorkloadIdentityTemplate with a malformed AttestationPolicy.
Cause 6: generate a last-accessed job as principal A, read it with GetServiceLastAccessedDetails as principal B.
Cause 7: GenerateServiceLastAccessedDetails(Arn=<instance-profile ARN>).
Cause 8: generate a report with only sqs granted, attach an sns-granting policy, re-read the completed report.
