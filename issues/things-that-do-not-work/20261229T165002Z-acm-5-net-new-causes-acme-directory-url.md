Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.acme-account-deactivated-by-its-holder-later-request-rejected acm.acme-key-rollover-moves-the-account-to-the-new-key acm.acme-new-account-jws-url-naming-another-resource-rejected acm.acme-new-account-signed-with-a-mac-algorithm-rejected acm.acme-new-account-with-a-non-mailto-contact-rejected acm.n2-certificate-ignores-requested-ct-logging-preference acm.n2-certificate-key-algorithm-outside-the-n2-set-rejected acm.n2-request-with-p521-key-algorithm-rejected acm.request-certificate-ec-secp521r1-rejected acm.request-certificate-larger-rsa-keys-rejected acm.refused-certificate-request-leaves-no-certificate-and-frees-its-token
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.acme-account-deactivated-by-its-holder-later-request-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-key-rollover-moves-the-account-to-the-new-key|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-new-account-jws-url-naming-another-resource-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-new-account-signed-with-a-mac-algorithm-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-new-account-with-a-non-mailto-contact-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.n2-certificate-ignores-requested-ct-logging-preference|run#13|AssertionError|assert asked_opts == {
Issue-Key: acm.n2-certificate-key-algorithm-outside-the-n2-set-rejected|run#4|AssertionError|assert got == want, f"{hierarchy} with RSA_3072 answered {got!r}, expected {want!r}"
Issue-Key: acm.n2-request-with-p521-key-algorithm-rejected|run#5|AssertionError|assert got == (
Issue-Key: acm.request-certificate-ec-secp521r1-rejected|run#7|AssertionError|raise AssertionError(f"EC_secp521r1 was accepted on a request: {stray!r}")
Issue-Key: acm.request-certificate-larger-rsa-keys-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: acm.refused-certificate-request-leaves-no-certificate-and-frees-its-token|run#13|AssertionError|assert err["Message"] == _ENUM_REFUSAL, f"refusal message was {err['Message']!r}"
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: 2de79975b426de8e504ffa1585d2ea6282e1c02f

# acm: 5 net-new causes — ACME directory URL host, N2 CT-logging preference, N2 and public key-algorithm refusals, and the enum value-set order in RequestCertificate's ValidationException

> _Note: this issue was identified against the code base at commit `2de79975b426de8e504ffa1585d2ea6282e1c02f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RequestCertificate

## Description
THIS ISSUE CARRIES 5 CAUSES in the ACM service. All five must be closed before it is submitted; each cause below names the failing behavioral checks it is grounded in.

Cause 1 of 5: the ACME endpoint's published directory URL (AcmeEndpoint.EndpointUrl) carries the emulator's bare listener authority instead of the service-assigned acm-acme-enroll.<region>.<domain> host, which blocks every ACME *protocol* check at its first step. Failing checks: acm.acme-account-deactivated-by-its-holder-later-request-rejected, acm.acme-key-rollover-moves-the-account-to-the-new-key, acm.acme-new-account-jws-url-naming-another-resource-rejected, acm.acme-new-account-signed-with-a-mac-algorithm-rejected, acm.acme-new-account-with-a-non-mailto-contact-rejected.
AWS: recorded behavior only for the exact value. Smithy: com.amazonaws.acm#AcmeEndpoint$EndpointUrl -> String (no pattern); neither CreateAcmeEndpointRequest nor UpdateAcmeEndpointRequest exposes an EndpointUrl member, so the whole URL is service-assigned. The recordings show the template https://acm-acme-enroll.<region>.<domain>/<endpoint-id>/directory: fixed text is the https scheme, the leading DNS label acm-acme-enroll and the trailing path segment /directory; the variable parts are the request's region, the target's remaining domain labels and the server-generated endpoint id.
Emulator: EndpointUrl is https://<listener-host>:<port>/<endpoint-id>/directory, e.g. 'https://127.0.0.1:35073/046834d3-ecc7-4a06-86f2-47b89bf811dc/directory' — no acm-acme-enroll label and no region label (the IP, port and uuid are per-run values and are NOT the requirement). Each of the five checks aborts in its own _endpoint() helper with 'AssertionError: EndpointUrl is not the endpoint's ACME directory URL', before any ACME request is made.
Why: these five checks exercise the ACME data plane (new-account, key rollover, JWS url/alg validation, contact validation). A client derives the enrollment authority, the newAccount/newNonce URLs and the TLS/SNI name from EndpointUrl; with a bare address it cannot pin the host, cannot split the region out of the authority, and nothing it stores is resolvable from another process. The whole ACME enrollment surface is therefore unverifiable.
Same root cause as open issue 20261118T091700Z-acm-acme-endpoint-endpointurl-is-published-on-the.md, which the replay report lists as the owner of four *representation* checks (acm.acme-endpoint-directory-url-immutable-server-generated, ...-managed-by-service, acm.acme-endpoint-server-managed-directory-url, acm.describe-acme-endpoint-returns-server-managed-urls). These five protocol checks are not attributed to it by the report, so they are filed here: fixing the host must also leave the acm-acme-enroll.<region>.<domain> authority SERVED (bound to the ACME routes), otherwise these five still fail at the next step.
Fix: the ACME endpoint URL minting in the acm crate (where CreateAcmeEndpoint composes EndpointUrl into endpoint state, served by DescribeAcmeEndpoint/ListAcmeEndpoints) plus the per-endpoint route/vhost binding for the ACME data plane.

Cause 2 of 5: an Amazon N2 certificate request honours Options.CertificateTransparencyLoggingPreference instead of forcing it to DISABLED. Failing check: acm.n2-certificate-ignores-requested-ct-logging-preference.
AWS: Smithy com.amazonaws.acm#CertificateOptions$CertificateTransparencyLoggingPreference (enum ENABLED|DISABLED, @deprecated 'Certificate transparency logging opt-out is no longer available.') documents 'ACM records all public certificates other than Amazon N2 certificates in a certificate transparency log'; RootHierarchyType = N2_AMAZON_MANAGED|N2_SFG2_AMAZON_MANAGED. Recorded behavior: RequestCertificate with RootHierarchyType=N2_AMAZON_MANAGED and Options={CertificateTransparencyLoggingPreference: ENABLED} is accepted (200) and DescribeCertificate then reports Options.CertificateTransparencyLoggingPreference = DISABLED and Export = ENABLED — identical to an N2 request that asked for nothing — while the same Options on a *public* request describes CertificateTransparencyLoggingPreference = ENABLED, Export = DISABLED.
Emulator: the N2 certificate that asked for logging is described as {'root': 'N2_AMAZON_MANAGED', 'CertificateTransparencyLoggingPreference': 'ENABLED', 'Export': 'ENABLED'} — the requested preference is stored verbatim instead of being overridden to DISABLED for the N2 root hierarchy.
Why: a client that reads Options to decide whether a name will appear in CT logs is told an N2 certificate is logged when AWS never logs it; auditing and CT-monitoring logic built on the described preference is inverted for every N2 certificate.
Fix: the RequestCertificate handler / certificate state projection — when RootHierarchyType names an N2 hierarchy, set Options.CertificateTransparencyLoggingPreference to DISABLED regardless of what the request asked, leaving the public path as it is.

Cause 3 of 5: the refusal of an unsupported KeyAlgorithm on an Amazon N2 request is worded with an emulator-authored sentence instead of AWS's per-algorithm/per-hierarchy sentence. Failing checks: acm.n2-certificate-key-algorithm-outside-the-n2-set-rejected, acm.n2-request-with-p521-key-algorithm-rejected.
AWS: Smithy KeyAlgorithm = [RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1]; RootHierarchyType = [N2_AMAZON_MANAGED, N2_SFG2_AMAZON_MANAGED]; RequestCertificate's refusal class here is ValidationException (400). Recorded behavior: an N2 request whose KeyAlgorithm is outside the N2 set is refused with code ValidationException and message 'Key algorithm <KeyAlgorithm> is not supported for root hierarchy type <RootHierarchyType>.' — fixed text is 'Key algorithm ', ' is not supported for root hierarchy type ' and the terminating '.'; the variable parts are the request's KeyAlgorithm and RootHierarchyType values.
Emulator: code ValidationException (correct) with the message 'An Amazon N2 certificate request must specify a KeyAlgorithm of RSA_2048, EC_prime256v1, EC_secp384r1.' — a sentence AWS never emits, naming the allowed set instead of the rejected value and the hierarchy. Observed for KeyAlgorithm=RSA_3072 and for KeyAlgorithm=EC_secp521r1, both with RootHierarchyType=N2_AMAZON_MANAGED.
Why: the message is produced by a known rule from the request, so the rule is the requirement. A client or test that matches ACM's refusal text (or parses the rejected algorithm/hierarchy out of it to report which input was wrong) never matches, and surfaced error text differs from production.
Fix: the KeyAlgorithm/RootHierarchyType validation in the RequestCertificate handler — emit the per-value sentence above.

Cause 4 of 5: RequestCertificate ACCEPTS the import-only key algorithms on a public (non-N2) request instead of refusing them, and mints a certificate. Failing checks: acm.request-certificate-ec-secp521r1-rejected, acm.request-certificate-larger-rsa-keys-rejected.
AWS: Smithy models the whole KeyAlgorithm enum on the input, so the restriction is service-side; recorded behavior: a public RequestCertificate with KeyAlgorithm EC_secp521r1, RSA_3072 or RSA_4096 is refused with HTTP 400, code ValidationException and message 'Encryption Algorithm <KeyAlgorithm> is not supported in <scope> region' — fixed text 'Encryption Algorithm ', ' is not supported in ', ' region'; the variable parts are the request's KeyAlgorithm and the scope value AWS substitutes (the recordings show the caller's region for EC_secp521r1 and RSA_3072, and the caller's account id for RSA_4096). Nothing is created: the domain lists only the accepted control certificate.
Emulator: HTTP 200 and a CertificateArn for each of EC_secp521r1 ('EC_secp521r1 was accepted on a request: {CertificateArn: arn:aws:acm:<region>:<account>:certificate/<uuid>, HTTPStatusCode: 200}') and RSA_3072/RSA_4096 ('expected the request to be refused, but it succeeded'), so a certificate AWS would never mint is left in state.
Why: a client or template that asks for an import-only key size passes in the emulator and fails in production; worse, the emulator holds a public certificate on a curve/size ACM cannot issue, so every later read of that certificate diverges permanently.
Fix: the RequestCertificate handler's KeyAlgorithm validation for the public (non-N2, non-PCA) path — refuse EC_secp521r1, RSA_3072 and RSA_4096 with the ValidationException message above before any certificate is created.

Cause 5 of 5: the enum value set in RequestCertificate's constraint ValidationException is rendered in Smithy declaration order rather than the order AWS emits. Failing check: acm.refused-certificate-request-leaves-no-certificate-and-frees-its-token.
AWS: Smithy com.amazonaws.acm#ValidationMethod declares EMAIL, DNS, HTTP; recorded behavior for the rendering: Options.ValidationMethod outside the enum is refused 400 ValidationException with "1 validation error detected: Value of the input at 'options.validationMethod' failed to satisfy constraint: Member must satisfy enum value set: [HTTP, DNS, EMAIL]" — fixed text is '<N> validation error(s) detected: Value of the input at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [...]'; the variable parts are the member path (from the request) and the bracketed set, which AWS emits as [HTTP, DNS, EMAIL], i.e. NOT the model's declaration order.
Emulator: same status and same skeleton, set rendered as '[EMAIL, DNS, HTTP]'. The rest of this check passes (no certificate is left behind and the idempotency token is reusable), so the check fails only on the ordering.
This is the same root cause as open issue 20261229T151134Z-acm-requestcertificate-input-validation-certificateauthorityarn-accepted-unvalidated-and.md (its Cause 2, from the WIRE corpus); that issue is not listed as the owner of this behavioral check, so the check is recorded here and should be re-replayed with that fix.
Fix: the shared constraint-violation message serializer used by ACM's request validator — emit the enum value set in AWS's order for the enum, not the model's member order.

Traces: the eleven failing checks listed in trace_ids, grouped per cause above.

## Evidence
Cause 1 (5 checks), identical assertion in each check's _endpoint() helper:
  acm.acme-account-deactivated-by-its-holder-later-request-rejected — AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:35073/046834d3-ecc7-4a06-86f2-47b89bf811dc/directory'
  acm.acme-key-rollover-moves-the-account-to-the-new-key — ... 'https://127.0.0.1:41255/81354b82-f56a-4f11-8bd0-804e4c5e3b81/directory'
  acm.acme-new-account-jws-url-naming-another-resource-rejected — ... 'https://127.0.0.1:41781/ebf3fea3-8aaa-4a56-be43-2dc06e5e08b4/directory'
  acm.acme-new-account-signed-with-a-mac-algorithm-rejected — ... 'https://127.0.0.1:37049/264f9011-f26b-4931-aa08-a0381a30e5f9/directory'
  acm.acme-new-account-with-a-non-mailto-contact-rejected — ... 'https://127.0.0.1:44825/1a8703ce-955b-45bd-ac66-ff904322b53a/directory'
  The checks require re.fullmatch(r'https://acm-acme-enroll\.<region>\.[a-z0-9.-]+/<uuid>/directory'). Expected: https://acm-acme-enroll.<region>.<domain>/<endpoint-id>/directory. The IPs, ports and uuids above are per-run values, not requirements.

Cause 2 — acm.n2-certificate-ignores-requested-ct-logging-preference:
  expected DescribeCertificate(Options) for the N2 request that asked for logging: {'root': 'N2_AMAZON_MANAGED', 'CertificateTransparencyLoggingPreference': 'DISABLED', 'Export': 'ENABLED'}
  actual:   {'root': 'N2_AMAZON_MANAGED', 'CertificateTransparencyLoggingPreference': 'ENABLED', 'Export': 'ENABLED'}
  (the public control certificate must describe {'root': None, 'CT...': 'ENABLED', 'Export': 'DISABLED'})

Cause 3:
  acm.n2-certificate-key-algorithm-outside-the-n2-set-rejected — AssertionError: N2_AMAZON_MANAGED with RSA_3072 answered ('ValidationException', 'An Amazon N2 certificate request must specify a KeyAlgorithm of RSA_2048, EC_prime256v1, EC_secp384r1.'), expected ('ValidationException', 'Key algorithm RSA_3072 is not supported for root hierarchy type N2_AMAZON_MANAGED.')
  acm.n2-request-with-p521-key-algorithm-rejected — AssertionError: an N2 request with EC_secp521r1 was refused as ('ValidationException', 'An Amazon N2 certificate request must specify a KeyAlgorithm of RSA_2048, EC_prime256v1, EC_secp384r1.'); expected ('ValidationException', 'Key algorithm EC_secp521r1 is not supported for root hierarchy type N2_AMAZON_MANAGED.')
  Code and status (ValidationException / 400) agree; only the message diverges.

Cause 4:
  acm.request-certificate-ec-secp521r1-rejected — AssertionError: EC_secp521r1 was accepted on a request: {'CertificateArn': 'arn:aws:acm:us-west-2:000000000000:certificate/717c8c9c-6839-4220-85d2-833b6e94bfa6', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected ('ValidationException', 'Encryption Algorithm EC_secp521r1 is not supported in <region> region').
  acm.request-certificate-larger-rsa-keys-rejected — AssertionError: expected the request to be refused, but it succeeded: {'CertificateArn': 'arn:aws:acm:us-west-2:000000000000:certificate/e8e06cd3-1b5d-470a-9fe3-595e48f4bf5b', 'ResponseMetadata': {'HTTPStatusCode': 200, ...}}; expected ('ValidationException', 'Encryption Algorithm RSA_3072 is not supported in <region> region') and, for RSA_4096, the same sentence with the account id in place of the region. The ARNs/uuids are per-run values.

Cause 5 — acm.refused-certificate-request-leaves-no-certificate-and-frees-its-token:
  AssertionError: refusal message was "1 validation error detected: Value of the input at 'options.validationMethod' failed to satisfy constraint: Member must satisfy enum value set: [EMAIL, DNS, HTTP]"
  expected: "... Member must satisfy enum value set: [HTTP, DNS, EMAIL]"; code ValidationException matched.

Smithy (services/service-com-amazonaws-acm-certificatemanager/smithy-model/com-amazonaws-acm-certificatemanager.json):
  RequestCertificate input: DomainName (required), ValidationMethod, Options -> CertificateOptions, KeyAlgorithm -> KeyAlgorithm, RootHierarchyType -> RootHierarchyType; errors include InvalidParameterException and (service-common) ValidationException, httpError 400.
  KeyAlgorithm values: RSA_1024, RSA_2048, RSA_3072, RSA_4096, EC_prime256v1, EC_secp384r1, EC_secp521r1.
  ValidationMethod values (declaration order): EMAIL, DNS, HTTP.
  RootHierarchyType values: N2_AMAZON_MANAGED, N2_SFG2_AMAZON_MANAGED.
  CertificateOptions$CertificateTransparencyLoggingPreference: enum ENABLED|DISABLED, deprecated, doc: 'ACM records all public certificates other than Amazon N2 certificates in a certificate transparency log'.
  AcmeEndpoint$EndpointUrl: String, no pattern; no request shape exposes it.

## Steps to Reproduce
1. Boot the emulator and replay the ACM behavioral suite.
2. Cause 1: acm.create_acme_endpoint(...) -> poll acm.describe_acme_endpoint until ACTIVE, read AcmeEndpoint.EndpointUrl. It is https://<ip>:<port>/<id>/directory instead of https://acm-acme-enroll.<region>.<domain>/<id>/directory, so every ACME protocol flow (new-account, key rollover, JWS url/alg checks, contact checks) stops before its first HTTP exchange.
3. Cause 2: acm.request_certificate(DomainName=<d>, RootHierarchyType='N2_AMAZON_MANAGED', Options={'CertificateTransparencyLoggingPreference': 'ENABLED'}) then acm.describe_certificate -> Certificate.Options reports ENABLED; AWS reports DISABLED (and the same request without Options also reports DISABLED).
4. Cause 3: acm.request_certificate(DomainName=<d>, ValidationMethod='DNS', RootHierarchyType='N2_AMAZON_MANAGED', KeyAlgorithm='RSA_3072') and again with KeyAlgorithm='EC_secp521r1' -> ValidationException with the allowed-set sentence instead of 'Key algorithm <alg> is not supported for root hierarchy type N2_AMAZON_MANAGED.'
5. Cause 4: acm.request_certificate(DomainName=<d>, ValidationMethod='DNS', KeyAlgorithm='EC_secp521r1') (then 'RSA_3072', then 'RSA_4096') with no RootHierarchyType -> HTTP 200 and a CertificateArn; AWS refuses with ValidationException 'Encryption Algorithm <alg> is not supported in <region|account> region' and creates nothing (ListCertificates for the domain shows only the RSA_2048/EC_secp384r1 control).
6. Cause 5: acm.request_certificate(DomainName=<d>, ValidationMethod='DNS', Options={'ValidationMethod': 'PHONE'}) -> ValidationException whose message ends '[EMAIL, DNS, HTTP]' instead of '[HTTP, DNS, EMAIL]'.
7. Re-replay the eleven checks in trace_ids.
