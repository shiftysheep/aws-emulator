Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm.acme-account-deactivated-by-its-holder-later-request-rejected acm.acme-key-rollover-moves-the-account-to-the-new-key acm.acme-new-account-jws-url-naming-another-resource-rejected acm.acme-new-account-signed-with-a-mac-algorithm-rejected acm.acme-new-account-with-a-non-mailto-contact-rejected
Issue-Shape-Id: com.amazonaws.acm#CertificateManager
Issue-Key: acm.acme-account-deactivated-by-its-holder-later-request-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-key-rollover-moves-the-account-to-the-new-key|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-new-account-jws-url-naming-another-resource-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-new-account-signed-with-a-mac-algorithm-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Key: acm.acme-new-account-with-a-non-mailto-contact-rejected|_endpoint#2|AssertionError|assert re.fullmatch(
Issue-Finder-Service: com.amazonaws.acm#CertificateManager
Issue-Trace-Services: com.amazonaws.acm#CertificateManager
Issue-Commit: adb6cd3753948e780acccc0f42868de51e20e3b9

# ACM ACME endpoint: EndpointUrl is published on the emulator's bare listener authority, so every ACME-protocol check is blocked before the directory is ever fetched (1 cause)

> _Note: this issue was identified against the code base at commit `adb6cd3753948e780acccc0f42868de51e20e3b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAcmeEndpoint

## Description
Cause 1 of 1: the ACME directory URL the service assigns (AcmeEndpoint.EndpointUrl, minted by CreateAcmeEndpoint and echoed by DescribeAcmeEndpoint) is published with the emulator's raw listener authority (host:port it is reached on) as its host, so the published URL carries neither the acm-acme-enroll service label nor the region label. Five ACME-protocol checks in this suite never reach the behavior they exist to test (account deactivation, key rollover, newAccount JWS url validation, MAC-algorithm rejection, non-mailto contact rejection): all five abort in their shared _endpoint() setup on the very first read of EndpointUrl, so none of the downstream ACME protocol assertions were exercised at all. Failing checks: acm.acme-account-deactivated-by-its-holder-later-request-rejected, acm.acme-key-rollover-moves-the-account-to-the-new-key, acm.acme-new-account-jws-url-naming-another-resource-rejected, acm.acme-new-account-signed-with-a-mac-algorithm-rejected, acm.acme-new-account-with-a-non-mailto-contact-rejected.

Related open issue: 20261118T091700Z-acm-acme-endpoint-endpointurl-is-published-on-the.md reports the same authority defect from four endpoint-shape checks (acm.acme-endpoint-directory-url-immutable-server-generated, acm.acme-endpoint-directory-url-managed-by-service, acm.acme-endpoint-server-managed-directory-url, acm.describe-acme-endpoint-returns-server-managed-urls), and its counterpart 20261118T015007Z-acm-acme-endpoint-the-published-endpointurl-host-acm.md reports the AWS-shaped host being announced but not served. Neither of those issues carries the replay keys of the five checks listed here (they assert in _endpoint, not _assert_directory_url, and the suite does not mark these checks as owned), so this issue is filed to carry them; a fixer closing the authority defect should re-replay this trace_ids list too, because these five checks additionally require the ACME data plane to be reachable on the announced host and will keep failing if the host is only cosmetically corrected.

AWS: recorded behavior only as to the exact value. Smithy com.amazonaws.acm#AcmeEndpoint$EndpointUrl -> String, doc "<p>The URL of the ACME endpoint.</p>", with no pattern; CreateAcmeEndpointRequest and UpdateAcmeEndpointRequest expose no EndpointUrl member and CreateAcmeEndpointResponse returns only AcmeEndpointArn, so the value is wholly service-assigned and no part of it comes from the caller. The recordings show the assigned template: scheme https, first DNS label exactly "acm-acme-enroll", second label the request's region, at least one further non-empty domain label, then path exactly /<endpoint-id>/directory where <endpoint-id> is a server-generated uuid; no query, no fragment. Fixed text of that template: the scheme, the leading label acm-acme-enroll and the trailing /directory segment. Variable parts: the region (from the request), the remaining domain labels (the target's own domain) and <endpoint-id> (server-generated). The URL must also be SERVED: the ACME directory, newAccount, newOrder, keyChange and account resources are reachable on that announced authority, which is what these five protocol checks go on to exercise.

Emulator: EndpointUrl comes back as https://<listener-host>:<port>/<endpoint-id>/directory — the bare address the emulator happens to be reached on. Each of the five checks fails at the same assertion in its _endpoint() helper, e.g. "AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:40945/c8a95771-7024-4221-b7ef-6fc1de7edfdc/directory'". The particular IP, port and endpoint uuid in those messages are per-run values and are not the requirement; the absent acm-acme-enroll label and absent region label are. Everything before that point is correct in these runs: CreateAcmeEndpoint answers 200 with an ARN matching ^arn:aws[a-z-]*:acm:<region>:<account>:acme-endpoint/[a-zA-Z0-9-]+$, and the endpoint reaches Status ACTIVE.

Why: a client reads EndpointUrl as the service's published enrollment authority and hands it to an ACME client. An ACME client pins, allow-lists or TLS-verifies the enrollment host, and derives the region from it; given a region-less transient host:port it either refuses the URL outright or binds to an address meaningless outside this one process, so account registration, key rollover and account deactivation can never be driven through the published endpoint. The caller cannot repair the value — the host is the service's own assigned field.

Fix: the ACME endpoint URL minting in the acm crate — whatever composes EndpointUrl when CreateAcmeEndpoint creates the endpoint and stores it for DescribeAcmeEndpoint/ListAcmeEndpoints to serve — must build the host as acm-acme-enroll.<region>.<own domain> rather than the listener address, keeping the /<endpoint-id>/directory path, AND the per-endpoint ACME data-plane route binding must accept that host so the directory and its newAccount/keyChange/account resources are reachable on the URL as published. Satisfying only one of the two leaves these five checks failing (one on the shape assertion, the other on the subsequent HTTP exchange).

Traces: acm.acme-account-deactivated-by-its-holder-later-request-rejected, acm.acme-key-rollover-moves-the-account-to-the-new-key, acm.acme-new-account-jws-url-naming-another-resource-rejected, acm.acme-new-account-signed-with-a-mac-algorithm-rejected, acm.acme-new-account-with-a-non-mailto-contact-rejected.

## Evidence
Expected (AWS, per the recordings): describe_acme_endpoint(...)["AcmeEndpoint"]["EndpointUrl"] matches https://acm-acme-enroll\.<region>\.[a-z0-9.-]+/<uuid>/directory — scheme https; first host label exactly "acm-acme-enroll"; second host label the request's region; at least one further non-empty domain label; path exactly /<endpoint-id>/directory. The directory document and the newAccount/keyChange/account URLs it advertises are then served on that same authority.

Actual (emulator), all five checks, same assertion in _endpoint():
  AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:40945/c8a95771-7024-4221-b7ef-6fc1de7edfdc/directory'   (acm.acme-account-deactivated-by-its-holder-later-request-rejected)
  AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:41141/ce819d5f-1e05-41e1-aad9-5c0089d06c5b/directory'   (acm.acme-key-rollover-moves-the-account-to-the-new-key)
  AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:37815/e154ea07-112f-4483-95df-792eb065b3a6/directory'   (acm.acme-new-account-jws-url-naming-another-resource-rejected)
  AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:35109/43372498-9de8-4547-b65e-998c696502db/directory'   (acm.acme-new-account-signed-with-a-mac-algorithm-rejected)
  AssertionError: EndpointUrl is not the endpoint's ACME directory URL: 'https://127.0.0.1:36997/674dd631-3e1e-4c77-bb1b-d8411cca2713/directory'   (acm.acme-new-account-with-a-non-mailto-contact-rejected)

In those messages the requirement is the template "acm-acme-enroll.<region>.<domain>" plus the /<uuid>/directory path; the IP address, port and endpoint uuid are per-run values echoed back from the emulator's own EndpointUrl and are NOT part of the requirement. The divergence is that the authority carries neither the acm-acme-enroll label nor the region label.

Because the five checks abort in setup, every assertion they exist to make is unverified: the urn:ietf:params:acme:error:unauthorized response to a request from a deactivated account, the account moving to the new key after keyChange, and the rejections of a newAccount JWS whose url names another resource, of a newAccount signed with a MAC algorithm, and of a newAccount with a non-mailto contact. Those will need a second look once the endpoint is reachable.

Smithy: com.amazonaws.acm#AcmeEndpoint$EndpointUrl -> String (no pattern); AcmeEndpointArn pattern ^arn:aws[a-z-]*:acm:[a-z0-9-]+:[0-9]{12}:acme-endpoint/[a-zA-Z0-9-]+$ (the emulator satisfies this); CreateAcmeEndpointRequest/UpdateAcmeEndpointRequest expose no EndpointUrl member and CreateAcmeEndpointResponse returns only AcmeEndpointArn — the URL is entirely service-assigned.

## Steps to Reproduce
1. acm.create_acme_endpoint(AuthorizationBehavior="PRE_APPROVED", Contact="NOT_REQUIRED", CertificateAuthority={"PublicCertificateAuthority": {"AllowedKeyAlgorithms": ["EC_secp384r1"]}}, Tags=[{"Key": "sim2real", "Value": "<check>"}]) -> AcmeEndpointArn (200, ARN matches the modeled pattern).
2. Poll acm.describe_acme_endpoint(AcmeEndpointArn=arn)["AcmeEndpoint"] until Status == "ACTIVE".
3. Read EndpointUrl and match it against https://acm-acme-enroll\.<region>\.[a-z0-9.-]+/<uuid>/directory: the emulator returns https://<listener-ip>:<port>/<uuid>/directory, so the match fails — the first host label is not "acm-acme-enroll" and the second is not the region.
4. Then GET the published EndpointUrl and confirm the directory document is served on the announced authority (the ACME-protocol checks proceed from here to POST newAccount, keyChange and account updates against the advertised URLs).
5. Re-replay the five checks in trace_ids; each fails at the same EndpointUrl assertion in _endpoint() before any ACME exchange is made.
