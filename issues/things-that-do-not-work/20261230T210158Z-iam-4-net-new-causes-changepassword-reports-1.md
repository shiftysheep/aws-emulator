Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.change-password-empty-old-password-rejected iam.server-certificate-chain-out-of-range-character-rejected iam.upload-server-certificate-chain-length-bounds-rejected iam.upload-server-certificate-private-key-outside-charset-rejected iam.workload-identity-template-create-time-attestation-policy-is-superseded-by-put
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.change-password-empty-old-password-rejected|run#21|AssertionError|assert message.startswith(head) and set(message[len(head):].split("; ")) == clauses, (
Issue-Key: iam.server-certificate-chain-out-of-range-character-rejected|run#15|AssertionError|assert stored.get("CertificateChain") == chain_pem.rstrip(), (
Issue-Key: iam.upload-server-certificate-chain-length-bounds-rejected|run#12|AssertionError|assert got == ("MalformedCertificate", ""), (
Issue-Key: iam.upload-server-certificate-private-key-outside-charset-rejected|run#14|AssertionError|assert latin == ("MalformedCertificate", None), (
Issue-Key: iam.workload-identity-template-create-time-attestation-policy-is-superseded-by-put|run#25|AssertionError|assert _error(lambda: iam.get_workload_identity_template_attestation_policy(
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 9efc11dd27ae64b049d24029239f7e728b765944

# IAM: 4 net-new causes — ChangePassword reports 1 of 2 validation errors, UploadServerCertificate MalformedCertificate carries a message AWS omits, GetServerCertificate returns the chain untrimmed, and an attestation-policy read after its delete reports the template absent

> _Note: this issue was identified against the code base at commit `9efc11dd27ae64b049d24029239f7e728b765944`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ChangePassword, UploadServerCertificate, GetServerCertificate, GetWorkloadIdentityTemplateAttestationPolicy

## Description
Four independent, net-new root causes in the IAM emulator, all surfaced by behavioral checks that are not owned by any open issue. Each must be closed before this issue is submitted.

Cause 1 of 4 — ChangePassword with an empty OldPassword reports only one of the two constraint violations.
AWS: Smithy model (com-amazonaws-iam-awsidentitymanagementv20100508) ChangePassword$OldPassword targets passwordType with @length(min:1,max:128) AND @pattern "^[\u0009\u000A\u000D\u0020-\u00FF]+$". The empty string breaks BOTH, and AWS's Query-protocol constraint reporter lists every violation it found: code ValidationError (HTTP 400) with a message whose fixed head is "<n> validation errors detected: " — here "2 validation errors detected: " — followed by the clauses joined by "; ", one per violation, each of the fixed form "Value at '<wireMemberName>' failed to satisfy constraint: Member must satisfy regular expression pattern: <the member's pattern>" and "Value at '<wireMemberName>' failed to satisfy constraint: Member must have length greater than or equal to <the member's min>". The variable parts are the member's wire name ('oldPassword'), the pattern text and the bound, all taken from the model; the clause order is not fixed by AWS, so only the set is a requirement.
Emulator: answers ValidationError with "1 validation error detected: Value at 'oldPassword' failed to satisfy constraint: Member must have length greater than or equal to 1" — the @pattern violation is not reported and the count in the head is therefore 1 instead of 2.
Why: a client that parses the validation report to show a user every reason a value was rejected (or that counts the clauses against the head) sees one reason where AWS gives two, and tooling that asserts on the number of detected errors mis-parses the message.
Fix: the shared request-constraint walk that builds the ValidationError report for Query-protocol members — it must evaluate @length and @pattern independently and emit one clause per violation, rather than stopping at the first failed constraint (an empty value that trips both must emit both).
Traces: check iam.change-password-empty-old-password-rejected. The same run shows the rest of the operation is right: a 1-character wrong OldPassword is correctly refused AccessDenied "Either the new password does not conform to the account password policy or the old password was incorrect.".

Cause 2 of 4 — GetServerCertificate returns CertificateChain with the upload's trailing newline instead of the trimmed PEM.
AWS: recorded behavior only (the model puts no trait on ServerCertificate$CertificateChain). The recording shows that after UploadServerCertificate stores a PEM chain supplied with a trailing newline, GetServerCertificate returns that chain with trailing whitespace removed — the check compares the read value against the uploaded text rstrip()ed and passes against AWS.
Emulator: stores the request value verbatim (services/.../src/ops/upload_server_certificate.rs writes `certificate_chain: input.certificate_chain` into the record) and serves it verbatim (services/.../src/ops/get_server_certificate.rs returns `held.certificate_chain.clone()`), so the read carries the final "-----END CERTIFICATE-----\n" newline that AWS drops.
Why: a client that compares the stored chain byte-for-byte with the PEM it uploaded (an idempotent re-upload check, a drift detector, a hash of the material) sees a difference AWS never shows, and a client concatenating the read chain with another PEM gets different text than against AWS.
Fix: the server-certificate record/serializer in the IAM state — trim trailing whitespace from the PEM material when it is stored (or when GetServerCertificate projects it), for CertificateChain and CertificateBody alike.
Traces: check iam.server-certificate-chain-out-of-range-character-rejected (the earlier assertions of that check pass: the U+0100 chain is correctly refused ValidationError "The specified value for certificateChain is invalid. It must contain only printable ASCII characters." and the name reads back NoSuchEntity).

Cause 3 of 4 — UploadServerCertificate's MalformedCertificate refusals carry a Message element AWS omits.
AWS: Smithy: UploadServerCertificate errors include MalformedCertificateException (awsQueryError code MalformedCertificate, HTTP 400). Recorded behavior: for a CertificateChain of 2097152 characters that is not PEM (the chain passes @length max 2097152 and the printable-ASCII @pattern, so it reaches the parser) and for a PrivateKey whose last character is U+00E9 (inside the Latin-1 @pattern, so it too reaches the parser), AWS answers that error with NO Message element at all — botocore reads Error.Message as absent/None.
Emulator: emits a Message on both paths — "Unable to parse certificate. Please ensure the certificate is in PEM format." for the unparseable chain (fn unparseable_certificate in services/.../src/ops/upload_server_certificate.rs) and "Invalid PrivateKey: the value must be one unencrypted PEM-encoded private key" for the key (fn malformed in the same file).
Why: a client that branches on the presence of Error.Message, or that logs/compares the refusal text, sees a message where AWS sends none; error-shape conformance tests on this operation fail against the emulator.
Fix: the UploadServerCertificate handler's MalformedCertificateException constructors — leave `message` as None for these refusals rather than filling in emulator-authored text.
Traces: checks iam.upload-server-certificate-chain-length-bounds-rejected (the empty chain and the 2097153-character chain are both refused exactly as AWS does, so only the no-message case diverges) and iam.upload-server-certificate-private-key-outside-charset-rejected (the U+0100 key is correctly refused ValidationError "The specified value for privateKey is invalid. It must contain only printable ASCII characters.").

Cause 4 of 4 — after DeleteWorkloadIdentityTemplateAttestationPolicy, the policy read reports the TEMPLATE absent instead of reporting that it holds no policy.
AWS: Smithy: GetWorkloadIdentityTemplateAttestationPolicy errors include NoSuchEntityException (awsQueryError code NoSuchEntity, HTTP 404). Recorded behavior: for a template that still exists but whose attestation policy was deleted, AWS answers NoSuchEntity with the fixed message "This Workload Identity Template has no attestation policy attached." — entirely fixed text, carrying nothing of the request.
Emulator: answers NoSuchEntity with the absent-TEMPLATE sentence instead — services/.../src/ops/get_workload_identity_template_attestation_policy.rs returns crate::state::workload_identity_template_not_found(arn), which renders "The Workload Identity Template with name <name> cannot be found." (the name read off the request ARN), so a template that exists and a template that has no policy are indistinguishable.
Why: a caller that reads the policy to decide whether to put one cannot tell "this template has no policy, set one" from "this template does not exist, create it", and retry/branching logic keyed on the message takes the wrong path. The same run confirms the template itself is still readable afterwards, so the emulator's own state disagrees with the sentence it sends.
Fix: the GetWorkloadIdentityTemplateAttestationPolicy handler — distinguish the two absences: when the ARN resolves to a held template whose attestation_policy is None, refuse NoSuchEntity with the no-policy sentence; keep workload_identity_template_not_found only for an ARN the collection holds no template under.
Traces: check iam.workload-identity-template-create-time-attestation-policy-is-superseded-by-put (its earlier assertions pass: the create-time policy reads back, and a put replaces it whole rather than merging).

## Evidence
Cause 1 — expected (AWS): code ValidationError, message "2 validation errors detected: " + the set {"Value at 'oldPassword' failed to satisfy constraint: Member must satisfy regular expression pattern: [\\u0009\\u000A\\u000D\\u0020-\\u00FF]+", "Value at 'oldPassword' failed to satisfy constraint: Member must have length greater than or equal to 1"} joined by "; ". Actual (emulator): "1 validation error detected: Value at 'oldPassword' failed to satisfy constraint: Member must have length greater than or equal to 1". (AssertionError: an empty OldPassword was refused with the message "1 validation error detected: ...")

Cause 2 — expected (AWS): GetServerCertificate.ServerCertificate.CertificateChain == the uploaded PEM with trailing whitespace removed. Actual (emulator): the value ends with "-----END CERTIFICATE-----\n" (the upload's trailing newline kept). (AssertionError: the stored chain is '-----BEGIN CERTIFICATE-----\n...-----END CERTIFICATE-----\n', expected the uploaded authority)

Cause 3 — expected (AWS): ("MalformedCertificate", <no Message element>) for both a 2097152-character non-PEM CertificateChain and a PrivateKey ending in U+00E9. Actual (emulator): ("MalformedCertificate", "Unable to parse certificate. Please ensure the certificate is in PEM format.") and ("MalformedCertificate", "Invalid PrivateKey: the value must be one unencrypted PEM-encoded private key").

Cause 4 — expected (AWS): ("NoSuchEntity", "This Workload Identity Template has no attestation policy attached."). Actual (emulator): NoSuchEntity carrying the absent-template sentence "The Workload Identity Template with name <templateName> cannot be found." (AssertionError: a policy read after the policy delete did not report the policy absent).

## Steps to Reproduce
Replay the four behavioral checks against the emulator:
1. iam.change-password-empty-old-password-rejected — create a user with a login profile and an iam:ChangePassword grant, sign as that user with parameter_validation off, call ChangePassword(OldPassword="", NewPassword=<valid>) and read Error.Code/Error.Message.
2. iam.server-certificate-chain-out-of-range-character-rejected — UploadServerCertificate with a PEM CertificateChain ending in a newline, then GetServerCertificate and compare CertificateChain with the uploaded text.
3. iam.upload-server-certificate-chain-length-bounds-rejected — UploadServerCertificate with CertificateChain = "A"*2097152; and iam.upload-server-certificate-private-key-outside-charset-rejected — UploadServerCertificate with PrivateKey = <valid PEM key> + "\u00e9". In both, inspect whether Error contains a Message key.
4. iam.workload-identity-template-create-time-attestation-policy-is-superseded-by-put — CreateWorkloadIdentityProvider, CreateWorkloadIdentityTemplate with an AttestationPolicy, DeleteWorkloadIdentityTemplateAttestationPolicy, then GetWorkloadIdentityTemplateAttestationPolicy and read the refusal code and message.
