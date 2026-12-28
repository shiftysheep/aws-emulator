Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.disable-default-connection-group-rejected cloudfront.field-level-encryption-config-caller-reference-replay-rejected cloudfront.field-level-encryption-config-sixth-query-arg-mapping-rejected cloudfront.list-distributions-unissued-marker-rejected cloudfront.multi-tenant-distribution-max-ttl-rejected cloudfront.origin-request-policy-all-viewer-listing-non-cloudfront-header-rejected cloudfront.origin-request-policy-cloudfront-headers-behavior-rejects-viewer-header cloudfront.tenant-only-distribution-with-iam-certificate-rejected
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront.disable-default-connection-group-rejected|run#13|AssertionError|raise AssertionError("UpdateConnectionGroup disabled the default connection group")
Issue-Key: cloudfront.field-level-encryption-config-caller-reference-replay-rejected|_refusal#15|AssertionError|raise AssertionError(f"the create was expected to be refused, but it returned {result!r}")
Issue-Key: cloudfront.field-level-encryption-config-sixth-query-arg-mapping-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: cloudfront.list-distributions-unissued-marker-rejected|_refusal#18|AssertionError|raise AssertionError(f"expected a refusal, got a response with keys {sorted(result)!r}")
Issue-Key: cloudfront.multi-tenant-distribution-max-ttl-rejected|_refused_create#9|AssertionError|raise AssertionError(
Issue-Key: cloudfront.origin-request-policy-all-viewer-listing-non-cloudfront-header-rejected|_error#5|AssertionError|raise AssertionError("the request was accepted, but a refusal was expected")
Issue-Key: cloudfront.origin-request-policy-cloudfront-headers-behavior-rejects-viewer-header|_refused_create#10|AssertionError|raise AssertionError(f"expected a refusal, the policy was created: {made['OriginRequestPolicy']!r}")
Issue-Key: cloudfront.tenant-only-distribution-with-iam-certificate-rejected|_refusal#4|AssertionError|raise AssertionError(f"CreateDistribution accepted {config['ViewerCertificate']!r}")
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# cloudfront: 7 net-new causes — control-plane writes AWS refuses are accepted (connection-group disable, FLE caller reference, FLE query-arg limit, dead ListDistributions Marker, multi-tenant MaxTTL, origin-request-policy CloudFront header list, unknown IAM certificate)

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Seven independent CloudFront control-plane validations are missing: each of these requests is accepted (2xx) where AWS refuses it. They are distinct code paths in distinct handlers, so each must be closed separately. The open issue 20261022T025800Z-cloudfront-createdistribution-accepts-configurations-aws-rejects.md and 20261023T140640Z-cloudfront-9-fidelity-divergences-19-control-plane-operations.md name CreateDistribution validation generally but do not carry these replay keys; none of these checks is marked owned.

Cause 1 of 7: UpdateConnectionGroup disables the DEFAULT connection group.
AWS: UpdateConnectionGroup models InvalidArgument (httpError 400). AWS refuses Enabled=false on the account's default connection group with 400 / InvalidArgument / "You cannot disable the default connection group." (message is fixed text, no variable part), and the group keeps Enabled=true.
Emulator: the call succeeds and the default connection group reads back disabled.
Why: a client can turn off the account-wide default routing group, which in AWS is impossible; code that relies on the refusal to protect the default group silently destroys edge routing.
Fix: UpdateConnectionGroup's handler/validation — reject Enabled=false when the target group is the default one, before any state mutation.
Traces: cloudfront.disable-default-connection-group-rejected

Cause 2 of 7: CreateFieldLevelEncryptionConfig accepts a replayed CallerReference.
AWS: Smithy: CreateFieldLevelEncryptionConfig errors include FieldLevelEncryptionConfigAlreadyExists (httpError 409). Re-sending a create whose CallerReference is already held by another FLE config in the account is answered 409 / FieldLevelEncryptionConfigAlreadyExists / "The caller reference that you are using to create a field level encryption config is associated with another field level encryption config in your account." (wholly fixed text), and the first config keeps its ETag.
Emulator: the replay is answered 201 and a SECOND configuration is minted with a new Id.
Why: caller-reference idempotency/collision is the client's retry-safety contract; a retried create silently multiplies configurations instead of being refused.
Fix: CreateFieldLevelEncryptionConfig handler — index configs by caller reference and refuse a replay before creating state.
Traces: cloudfront.field-level-encryption-config-caller-reference-replay-rejected

Cause 3 of 7: the field-level-encryption query-arg-profile quota is not enforced.
AWS: Smithy: CreateFieldLevelEncryptionConfig errors include TooManyFieldLevelEncryptionQueryArgProfiles (httpError 400). A config carrying more than the fixed quota of QueryArgProfiles (5) is refused 400 / TooManyFieldLevelEncryptionQueryArgProfiles / "Processing your request will cause you to exceed the maximum number of query arg profiles allowed in a field level encryption config." (fixed text) and no config is created.
Emulator: a request with 6 QueryArgProfiles items is answered 201 and the config is stored with Quantity 6.
Why: a client that expects the quota refusal gets an unservable configuration instead of an error, and the emulator's quota surface disagrees with AWS.
Fix: CreateFieldLevelEncryptionConfig validation — count QueryArgProfiles.Items against the non-adjustable limit.
Traces: cloudfront.field-level-encryption-config-sixth-query-arg-mapping-rejected

Cause 4 of 7: ListDistributions accepts a Marker that names no distribution.
AWS: Smithy: ListDistributions' only modeled error is InvalidArgument (httpError 400). A Marker in distribution-id form that identifies no distribution in the account is refused 400 / InvalidArgument / "Marker must be a valid Distribution Id" (fixed text). A Marker that IS an existing id (or an issued NextMarker) resumes after that id.
Emulator: the same request returns 200 with a DistributionList.
Why: paginators cannot distinguish a stale/foreign marker from a live one, so a resumed walk silently restarts from the top instead of erroring.
Fix: ListDistributions handler — resolve Marker against stored distribution ids and refuse an unresolvable one.
Traces: cloudfront.list-distributions-unissued-marker-rejected

Cause 5 of 7: MaxTTL on a multi-tenant (tenant-only) distribution's cache behavior is accepted.
AWS: recorded behavior only (the model carries InvalidArgument 400 on CreateDistribution). A distribution created with ConnectionMode tenant-only whose cache behavior sets MaxTTL is refused 400 / InvalidArgument / "You can't specify the MaxTTL field for a multi-tenant distribution." — fixed text naming the member MaxTTL — and this rule is evaluated AHEAD of the cache-policy rule a direct distribution reports ("The parameter MaxTTL cannot be used when a cache policy is associated to the cache behavior.").
Emulator: the tenant-only create succeeds and a distribution is minted.
Why: a multi-tenant distribution is created in a state AWS cannot produce, and the ordering of the two MaxTTL refusals (tenant rule before cache-policy rule) is lost.
Fix: CreateDistribution validation — add the multi-tenant field restriction and order it before the cache-policy TTL rule.
Traces: cloudfront.multi-tenant-distribution-max-ttl-rejected

Cause 6 of 7: the allViewerAndWhitelistCloudFront header list accepts non-CloudFront-* headers.
AWS: Smithy: OriginRequestPolicyHeaderBehavior values are none|whitelist|allViewer|allViewerAndWhitelistCloudFront|allExcept; CreateOriginRequestPolicy answers InvalidArgument (400). With HeaderBehavior allViewerAndWhitelistCloudFront, every name in Headers.Items must be a CloudFront-* header; any other name is refused 400 / InvalidArgument / "The parameter Headers contains <header-name> that is not a valid CloudFront-* header." — fixed text around the one header name echoed from the request — and no policy is created.
Emulator: the create succeeds; the policy is stored with the viewer header in its CloudFront whitelist and appears in the custom listing.
Why: a client that relies on the refusal gets a policy whose header list AWS would never store, and the error template is never exercised.
Fix: CreateOriginRequestPolicy (and UpdateOriginRequestPolicy) validation — enforce the CloudFront-* prefix for this behavior.
Traces: cloudfront.origin-request-policy-all-viewer-listing-non-cloudfront-header-rejected, cloudfront.origin-request-policy-cloudfront-headers-behavior-rejects-viewer-header

Cause 7 of 7: ViewerCertificate.IAMCertificateId naming no certificate is accepted.
AWS: Smithy: CreateDistribution models InvalidViewerCertificate (httpError 400). A ViewerCertificate naming an IAM server certificate id that exists in no account is refused 400 / InvalidViewerCertificate / "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." (fixed text) — for a tenant-only distribution and for a direct distribution alike — and no distribution is left behind.
Emulator: CreateDistribution accepts the ViewerCertificate (IAMCertificateId, SSLSupportMethod sni-only, MinimumProtocolVersion TLSv1.2_2021) and creates the distribution.
Why: no certificate lookup happens at all, so a distribution is created that could never serve TLS, and the InvalidViewerCertificate class is unreachable.
Fix: CreateDistribution's viewer-certificate validation — resolve IAMCertificateId (as it already must resolve ACMCertificateArn) and refuse an unknown one.
Traces: cloudfront.tenant-only-distribution-with-iam-certificate-rejected

## Evidence
Replay output, one line per cause:
1. disable-default-connection-group-rejected: AssertionError: UpdateConnectionGroup disabled the default connection group (expected (400, 'InvalidArgument', 'You cannot disable the default connection group.')).
2. field-level-encryption-config-caller-reference-replay-rejected: 'the create was expected to be refused, but it returned {... HTTPStatusCode: 201 ... FieldLevelEncryption: {Id: C1UR8ULNMWPFK1 ...}}'; expected ('FieldLevelEncryptionConfigAlreadyExists', 409, 'The caller reference that you are using to create a field level encryption config is associated with another field level encryption config in your account.').
3. field-level-encryption-config-sixth-query-arg-mapping-rejected: 'expected a refusal, but the call succeeded: {... HTTPStatusCode: 201 ... QueryArgProfiles: {Quantity: 6, ...}}'; expected code TooManyFieldLevelEncryptionQueryArgProfiles with "Processing your request will cause you to exceed the maximum number of query arg profiles allowed in a field level encryption config.".
4. list-distributions-unissued-marker-rejected: 'expected a refusal, got a response with keys [DistributionList, ResponseMetadata]'; expected ('InvalidArgument', 'Marker must be a valid Distribution Id').
5. multi-tenant-distribution-max-ttl-rejected: 'the create of <name> was expected to be refused, but it was created'; expected ('InvalidArgument', "You can't specify the MaxTTL field for a multi-tenant distribution.").
6. origin-request-policy-cloudfront-headers-behavior-rejects-viewer-header: 'expected a refusal, the policy was created: {HeadersConfig: {HeaderBehavior: allViewerAndWhitelistCloudFront, Headers: {Quantity: 1, Items: [x-sim-tenant]}} ...}'; expected ('InvalidArgument', 'The parameter Headers contains x-sim-tenant that is not a valid CloudFront-* header.'). The sibling check reports 'the request was accepted, but a refusal was expected' for header X-Viewer-Probe.
7. tenant-only-distribution-with-iam-certificate-rejected: 'CreateDistribution accepted {IAMCertificateId: ASCAEXAMPLE0EXAMPLE00, SSLSupportMethod: sni-only, MinimumProtocolVersion: TLSv1.2_2021}'; expected (400, 'InvalidViewerCertificate', "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain.").

## Steps to Reproduce
Replay the behavioral suite checks listed in trace_ids against the emulator. Per cause: (1) CreateConnectionGroup/the account default group, then UpdateConnectionGroup Enabled=false with the current If-Match. (2) CreateFieldLevelEncryptionConfig twice with the identical CallerReference. (3) CreateFieldLevelEncryptionConfig with 6 QueryArgProfiles items. (4) ListDistributions with Marker set to a distribution-id-shaped value no distribution carries (e.g. EZZZZZZZZZZZZZ) and MaxItems=1. (5) CreateDistribution with ConnectionMode tenant-only and DefaultCacheBehavior.MaxTTL=3600. (6) CreateOriginRequestPolicy with HeadersConfig {HeaderBehavior: allViewerAndWhitelistCloudFront, Headers: [a non-CloudFront-* name]}. (7) CreateDistribution with ViewerCertificate.IAMCertificateId=ASCAEXAMPLE0EXAMPLE00.
