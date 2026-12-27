Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.op-contract-get-distribution-tenant-by-domain cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected
Issue-Key: cloudfront.op-contract-get-distribution-tenant-by-domain|run#12|AssertionError|assert cert_message == (
Issue-Key: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected|run#8|EgressRefused|data = kvs.describe_key_value_store(KvsARN=arn)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudfrontkeyvaluestore#CloudFrontKeyValueStore
Issue-Commit: 34c4026a07cdda1bd00efd288e7a50ea468e48ca

# cloudfront: 2 net-new causes — CreateDistributionTenant answers one catch-all "invalid domain name" message for the missing-certificate refusal, and the KeyValueStore data plane is still only addressable on an account-id-prefixed host

> _Note: this issue was identified against the code base at commit `34c4026a07cdda1bd00efd288e7a50ea468e48ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistributionTenant

## Description
2 causes.

=== Cause 1 of 2: CreateDistributionTenant's missing-certificate refusal is worded as a malformed-domain refusal (check: cloudfront.op-contract-get-distribution-tenant-by-domain) ===

AWS: Smithy (services/service-com-amazonaws-cloudfront-cloudfront2020-05-31) models CreateDistributionTenant POST /2020-05-31/distribution-tenant with errors including EntityNotFound 404 and InvalidArgument 400. The model does not word the InvalidArgument variants, so the wording is recorded behavior only: a tenant created on a real multi-tenant distribution for a syntactically valid domain with NO certificate path at all — no Customizations.Certificate, no ManagedCertificateRequest, and no certificate on the distribution — is refused 400 / InvalidArgument / "There must be at least one certificate in the distribution tenant or distribution, or there must be a managed certificate request". That sentence is entirely fixed text: it names no request value, no id and no limit. It is a distinct refusal from the malformed-domain one, and from the EntityNotFound "The specified distribution does not exist." the same call returns for an unknown DistributionId.

Emulator: the call answers 400 / InvalidArgument (status and code correct) but with the message "The request contains an invalid domain name." for the domain sim2real-tenantdom<...>.example.com, which is well formed. The emulator never reaches a certificate-presence check; it refuses on domain syntax instead, and uses the malformed-domain sentence to do it. The adjacent assertions in the same check pass — GetDistributionTenantByDomain answers EntityNotFound "The specified distribution tenant doesn't exist." and an unknown DistributionId answers EntityNotFound "The specified distribution does not exist." — so the operation is reachable and does discriminate some inputs; it is the certificate-presence branch that is missing and the message that is wrong.

Why: a client that must decide whether to supply ManagedCertificateRequest, attach Customizations.Certificate, or put a ViewerCertificate on the distribution is told instead that its domain name is invalid. It will rewrite or drop a perfectly valid domain and never add the certificate the request is actually missing, so onboarding a tenant can never be made to succeed by following the error.

Fix: the CreateDistributionTenant handler's validation — add the certificate-presence check (no tenant certificate, no distribution certificate and no managed certificate request => the fixed "There must be at least one certificate..." sentence) and restrict the malformed-domain sentence to domains that are actually malformed. This is the same collapsed validation chain reported, from the ACM entry point, under acm__cloudfront (tenant-certificate-outside-us-east-1-rejected / tenant-certificate-pending-validation-rejected); it is filed there separately because that check sits under a different service heading.

Traces: cloudfront.op-contract-get-distribution-tenant-by-domain.

=== Cause 2 of 2: the cloudfront-keyvaluestore data plane is addressable only on an account-id-prefixed host the emulator does not serve, so the control-plane/data-plane ETag contract is unreachable (check: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected) ===

AWS: recorded behavior only for the addressing itself. Every SDK derives the cloudfront-keyvaluestore endpoint host from the KvsARN that CloudFront's CreateKeyValueStore/DescribeKeyValueStore returns, and on AWS that derived host resolves and serves the KVS data plane. The behavior under test on top of it: CloudFront DescribeKeyValueStore and KeyValueStore DescribeKeyValueStore return DIFFERENT ETags, and neither API accepts the other's. PutKey(IfMatch=<control-plane ETag>) is refused ValidationException / "Pre-Condition failed during update of Key-Value-Store" and leaves ItemCount 0 and the data-plane ETag unmoved; UpdateKeyValueStore(IfMatch=<data-plane ETag>) is refused InvalidIfMatchVersion / "The If-Match version is missing or not valid for the resource." and leaves Comment unchanged; each API then accepts its own ETag for the same write. Both messages are entirely fixed text.

Emulator: the KvsARN the control plane returns makes every SDK address the data plane at <accountId>.<endpoint-authority> (recorded instance: the host 000000000000.127.0.0.1), which nothing in the emulator serves, so the very first data-plane call is refused: "egress refused: '<accountId>.<host>' is not the endpoint under test; ... the emulator announces an address other than the endpoint it is reached on". The check therefore reaches no verdict on any of the ETag assertions. Open issues 20261217T164844Z-cloudfront-keyvaluestore-data-plane-is-still-unaddressable-the.md, 20261207T021836Z-cloudfront-reopens-the-cloudfront-keyvaluestore-data-plane-is-still.md and 20261116T223611Z-cloudfront-keyvaluestore-data-plane-is-unaddressable-the-sdk.md describe the same addressing defect under the cloudfront-keyvaluestore and cloudfront__cloudfront-keyvaluestore__s3 headings; none of them carries this check's replay key, so it is recorded here.

Why: a client cannot use the KVS data plane at all — PutKey, GetKey, DeleteKey and the data-plane DescribeKeyValueStore are unreachable through the ARN the control plane itself hands out. Concurrency-token code is additionally mis-taught: with no reachable data plane a client cannot discover that the two APIs' ETags are separate namespaces and will pass one API's ETag to the other, which AWS refuses and the emulator cannot be observed to refuse.

Fix: the cloudfront-keyvaluestore data-plane listener and the KvsARN/endpoint that CloudFront's key-value-store state publishes — the ARN-derived host must be one the emulator is reached on. Once reachable, the PutKey and UpdateKeyValueStore IfMatch handlers must maintain distinct control-plane and data-plane ETags and emit the two fixed refusal sentences above without mutating state.

Traces: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected.

## Evidence
Cause 1 — expected vs actual:
  Expected: (400, 'InvalidArgument', 'There must be at least one certificate in the distribution tenant or distribution, or there must be a managed certificate request')
  Actual:   (400, 'InvalidArgument', 'The request contains an invalid domain name.')
  check_cloudfront_op_contract_get_distribution_tenant_by_domain.py, line 64, in run
    assert cert_message == (...)
  AssertionError: expected AWS's exact message, got 'The request contains an invalid domain name.'
  (Status 400 and code InvalidArgument are correct; only the message diverges. The whole expected sentence is fixed text — no request value, id or limit is interpolated. The domain in the request, sim2real-tenantdom<unique>.example.com, is a per-run value and is not part of the requirement.)

Cause 2 — expected vs actual:
  Expected: kvs.describe_key_value_store(KvsARN=<arn>) answers with an ETag differing from the control plane's; PutKey(IfMatch=<control ETag>) -> ('ValidationException', 'Pre-Condition failed during update of Key-Value-Store') with ItemCount still 0; UpdateKeyValueStore(IfMatch=<data ETag>) -> ('InvalidIfMatchVersion', 'The If-Match version is missing or not valid for the resource.') with Comment still 'before'.
  Actual: no data-plane call is made at all —
    CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
    File "egress.py", line 417, in resolve / line 317, in refuse
    simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
  The account id and loopback authority are environment values; the requirement is that the host every SDK derives from the KvsARN the emulator published be an address the emulator serves.

## Steps to Reproduce
Cause 1 (CreateDistributionTenant missing-certificate message):
1. CreateDistributionWithTags for a tenant-only multi-tenant distribution: ConnectionMode=tenant-only, one CustomOriginConfig origin (https-only, TLSv1.2), DefaultCacheBehavior with CachePolicyId 658327ea-f89d-4fab-a63d-7e88639e58f6 and ViewerProtocolPolicy allow-all.
2. Confirm the discriminating control: CreateDistributionTenant(DistributionId='EDFDVBD6EXAMPLE', Name=<n>, Domains=[{Domain:<d>}]) answers EntityNotFound "The specified distribution does not exist." (passes today).
3. CreateDistributionTenant(DistributionId=<the real distribution>, Name=<n>, Domains=[{Domain: sim2real-tenantdom<unique>.example.com}], Enabled=False) with NO Customizations and NO ManagedCertificateRequest.
   Expected 400 InvalidArgument "There must be at least one certificate in the distribution tenant or distribution, or there must be a managed certificate request"; observed 400 InvalidArgument "The request contains an invalid domain name."
4. GetDistributionTenantByDomain(Domain=<that domain>) must still answer EntityNotFound "The specified distribution tenant doesn't exist." (effect-absent).

Cause 2 (KVS data-plane addressing and ETag namespaces):
1. cloudfront.CreateKeyValueStore(Name=<store>, Comment='before'); poll DescribeKeyValueStore until Status READY; take ARN and ETag.
2. cloudfront-keyvaluestore.DescribeKeyValueStore(KvsARN=<ARN>) — today the SDK-derived host <accountId>.<emulator authority> is served by nothing and the call cannot be issued. Expected: it answers KvsARN=<ARN> with an ETag different from the control plane's.
3. PutKey(KvsARN=<ARN>, Key='palette', Value='teal', IfMatch=<control-plane ETag>) must be refused ValidationException "Pre-Condition failed during update of Key-Value-Store", leaving ItemCount 0 and the data-plane ETag unchanged.
4. UpdateKeyValueStore(Name=<store>, IfMatch=<data-plane ETag>, Comment='after') must be refused InvalidIfMatchVersion "The If-Match version is missing or not valid for the resource.", leaving Comment 'before'.
5. Each API then accepts its own current ETag for the same write: PutKey reports ItemCount 1 and GetKey reads 'teal'; UpdateKeyValueStore leaves Comment 'after'.
