Issue-Source: trace-sweep-divergence
Issue-Trace: sesv2-configuration-set-name-length-limit
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sesv2-configuration-set-name-length-limit sesv2-identity-certificate-association-lifecycle
Issue-Shape-Id: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Key: sesv2|GetConfigurationSet|2xx->2xx|$.DeliveryOptions
Issue-Key: sesv2|ListEmailIdentityCertificates|2xx->2xx|$.Certificates[*].CertificateExpiryTime
Issue-Key: sesv2|ListEmailIdentityCertificates|2xx->2xx|$.Certificates[*].Status
Issue-Finder-Service: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Trace-Services: com.amazonaws.sesv2#SimpleEmailService_v2
Issue-Commit: 970936186917e9b8172a67ed4625bbb34687d6df

# sesv2 successful-read response members diverge: GetConfigurationSet omits DeliveryOptions and ListEmailIdentityCertificates misreports certificate status and expiry

> _Note: this issue was identified against the code base at commit `970936186917e9b8172a67ed4625bbb34687d6df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetConfigurationSet

## Description
This issue carries 3 root causes, all of them 200-status reads of the sesv2 control plane whose SUCCESSFUL response body states a different member set / member value than AWS states. All three must be closed before submitting.

Cause 1 of 3 — GetConfigurationSet omits the DeliveryOptions member for a configuration set that was never given delivery options (fixture sesv2-configuration-set-name-length-limit, step task#4).
AWS: Smithy (services/service-com-amazonaws-sesv2-simpleemailservice-v2/smithy-model/com-amazonaws-sesv2-simpleemailservice-v2.json) declares GetConfigurationSet -> GetConfigurationSetResponse with the member DeliveryOptions targeting the DeliveryOptions structure (TlsPolicy enum, SendingPoolName, MaxDeliverySeconds @range 300-50400, SharedPoolDeliveryMode enum GLOBAL|REGIONAL|ACCOUNT); HTTP GET /v2/email/configuration-sets/{ConfigurationSetName}, success 200; modeled errors BadRequestException (400), NotFoundException (404), TooManyRequestsException (429). No member is @required and the model declares no default, so the model alone does not settle presence — recorded behavior only: the recorded 200 body for a set created with no delivery-options write carries the DeliveryOptions structure PRESENT, with SharedPoolDeliveryMode reported as the account fallback 'ACCOUNT' and TlsPolicy / SendingPoolName / MaxDeliverySeconds / RoutingServer / SmtpRelayArn all unset. No status, error code or error message diverges here — only the member set of a successful response.
Emulator: the same GET answers 200 with no DeliveryOptions key at all in the body.
Why: a client can never dereference a set's delivery configuration on a freshly created set — every SDK turns the absent member into a hard failure (botocore KeyError) — so read-modify-write reconcilers that read the set, change TlsPolicy and call PutConfigurationSetDeliveryOptions break on any set that has not yet had delivery options written, and code branching on whether a set pins TLS cannot distinguish 'no policy' from 'no such field'. It also cannot learn the shared-pool delivery mode in force (ACCOUNT) for the set.
Fix: the shared output projection for this member in the configuration-set state (ConfigurationSetRecord::reported_delivery_options), which short-circuits to None for a record holding no stored block, plus the GetConfigurationSet handler's use of it. The structure must be reported for every existing configuration set, stating SharedPoolDeliveryMode's account fallback and leaving unconfigured members absent; because the projection is shared with the write path, a put naming only one member must still leave the others absent rather than retaining an earlier value.
Note on prior filings: the open behavioral issue 20261226T070537Z-sesv2-getconfigurationset-omits-the-deliveryoptions-member-for-a.md describes this same defect from a behavioral check and carries no wire replay key, so this wire step is not owned by it; the replay binding above is recorded here. Two earlier fixed issues (20261221T191438Z, 20261223T115242Z) pushed the member in the opposite direction and the open issue about the SESv1 clearing put concerns a put that deletes a stored block, which is not this read.

Cause 2 of 3 — ListEmailIdentityCertificates reports an association as ACTIVE where AWS reports FAILED (fixture sesv2-identity-certificate-association-lifecycle, step task#5).
AWS: Smithy declares ListEmailIdentityCertificates (POST /v2/email/identity/certificates/list, success 200) -> Certificates: IdentityCertificateList of IdentityCertificate {FromAddress, Status: IdentityCertificateStatus, CertificateArn, CertificateExpiryTime: Timestamp}. IdentityCertificateStatus values are PROVISIONING, INACTIVE, DEPROVISIONING, ACTIVE, FAILED, and the model documents FAILED as 'The certificate couldn't be prepared for use, or the certificate has expired', ACTIVE as 'The certificate is ready to use for signing'; the operation doc adds 'the results include certificates in all states' and 'if a certificate has passed its expiration time, it's returned with a status of FAILED'. Recorded behavior: at this point in the association lifecycle the recorded 200 body reports Certificates[0].Status == 'FAILED'.
Emulator: the same read answers 200 with Certificates[0].Status == 'ACTIVE'.
Why: a client that polls the association's status to decide whether S/MIME signing is in force concludes the certificate is ready to sign when AWS says preparation failed, so it never surfaces the failure, never re-associates a usable certificate, and sends expecting signed mail that is not signed.
Fix: the status the association record settles to in the sesv2 identity-certificate state — the PROVISIONING -> ACTIVE/FAILED settlement that the handler materializes via store.settle(now) together with the signing predicate it is derived from (crate::state::certificate_can_sign, which gates ACTIVE on the holder's ACM record being ISSUED, unexpired and permitting emailProtection). The association the recording covers must settle to FAILED rather than ACTIVE.

Cause 3 of 3 — ListEmailIdentityCertificates states a CertificateExpiryTime that AWS does not state (fixture sesv2-identity-certificate-association-lifecycle, steps task#5 and task#7).
AWS: Smithy models IdentityCertificate$CertificateExpiryTime as an optional Timestamp, 'The timestamp after which the certificate is no longer valid'. Recorded behavior only: in both recorded 200 bodies for this identity's association the member is ABSENT — AWS states no expiry time for this association at either read, including the later one whose Status the emulator does match.
Emulator: both reads answer 200 with CertificateExpiryTime populated from the ACM holder's not_after (a concrete epoch timestamp; the exact instant in the replay is a per-run generated value and is not itself the requirement — the requirement is that the member is reported at all).
Why: a client reading the association's validity window gets an expiry for a certificate AWS reports none for, so expiry-driven rotation logic schedules renewals against an instant AWS never published, and 'has an expiry' / 'has no expiry' branches take the wrong arm.
Fix: the expiry projection used by the ListEmailIdentityCertificates handler — crate::state::certificate_expiry_time, which unconditionally reads the holder's not_after and hands it to IdentityCertificateRecord::view. The member must only be stated for an association for which AWS states it (and in particular must not be stated for an association that is not prepared for use).

Traces: sesv2-configuration-set-name-length-limit#task#4 (cause 1), sesv2-identity-certificate-association-lifecycle#task#5 (causes 2 and 3), sesv2-identity-certificate-association-lifecycle#task#7 (cause 3). Relevant files: services/service-com-amazonaws-sesv2-simpleemailservice-v2/src/state/configuration_sets.rs lines 516-542 (reported_delivery_options), src/ops/get_configuration_set.rs (the DeliveryOptions projection in the response), src/ops/list_email_identity_certificates.rs lines 194-237 (settle + view + certificate_expiry_time), src/state/identity_certificates.rs lines 79-154 (certificate_can_sign, certificate_expiry_time).

## Evidence
Replay of wire fixture corpus simparity-wire-aws-v1 against the emulator built from this checkout: 495 steps, 452 passed, 43 mismatched, score 91.3%, emulator_up true (/__admin/health 200). These are the only divergence clusters not carrying stub_path or owned_by.

Cause 1 — fixture sesv2-configuration-set-name-length-limit, step task#4, GetConfigurationSet, expected status 200 / actual 200:
  $.DeliveryOptions: missing (expected {'MaxDeliverySeconds': None, 'MaxRetryMinutes': None, 'RoutingServer': None, 'SendingPoolName': None, 'SharedPoolDeliveryMode': 'ACCOUNT', 'SmtpRelayArn': None, 'TlsPolicy': None}, got None)

Cause 2 + 3 — fixture sesv2-identity-certificate-association-lifecycle, step task#5, ListEmailIdentityCertificates, expected 200 / actual 200:
  $.Certificates[0].Status: value_mismatch (expected 'FAILED', got 'ACTIVE')
  $.Certificates[0].CertificateExpiryTime: type_mismatch (expected None, got 1821085861)

Cause 3 — fixture sesv2-identity-certificate-association-lifecycle, step task#7, ListEmailIdentityCertificates, expected 200 / actual 200:
  $.Certificates[0].CertificateExpiryTime: type_mismatch (expected None, got 1821085861)

In every case the HTTP status matches (200) and no error code or message is involved: the divergence is the member set / member value of a successful body. The concrete epoch value 1821085861 and the generated configuration-set and identity names in these fixtures are per-run values, not requirements; the requirements are that DeliveryOptions is present on any existing configuration set, that an association AWS reports FAILED is not reported ACTIVE, and that CertificateExpiryTime is not stated where AWS states none.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay fixture sesv2-configuration-set-name-length-limit up to step task#4 — CreateConfigurationSet with a fresh name and no delivery-options write, then GET /v2/email/configuration-sets/<that name>. Expect a 200 body containing a DeliveryOptions structure whose SharedPoolDeliveryMode is 'ACCOUNT' and whose other members are unset; observe a 200 body with no DeliveryOptions key at all.
3. Cause 2: replay fixture sesv2-identity-certificate-association-lifecycle up to step task#5 — create the email identity, associate the S/MIME certificate, then POST /v2/email/identity/certificates/list for that identity. Expect Certificates[0].Status == 'FAILED'; observe 'ACTIVE'.
4. Cause 3: in the same reads at step task#5 and at step task#7, expect Certificates[0] to carry NO CertificateExpiryTime member; observe the member present with a timestamp read from the ACM holder's not_after.
