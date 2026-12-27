Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.create-distribution-oac-s3-origin-config-omitting-origin-access-identity-rejected cloudfront.distribution-tenant-allow-takeover-moves-active-domain cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected cloudfront.list-domain-conflicts-detects-collision cloudfront.update-function-association-to-missing-kvs-rejected
Issue-Key: cloudfront.create-distribution-oac-s3-origin-config-omitting-origin-access-identity-rejected|run#19|AssertionError|assert got == _OMITTED_REFUSAL, f"expected {_OMITTED_REFUSAL!r}, got {got!r}"
Issue-Key: cloudfront.distribution-tenant-allow-takeover-moves-active-domain|run#20|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused|run#21|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected|run#8|EgressRefused|data = kvs.describe_key_value_store(KvsARN=arn)
Issue-Key: cloudfront.list-domain-conflicts-detects-collision|run#7|AssertionError|assert message == "The request contains an invalid domain name.", (
Issue-Key: cloudfront.update-function-association-to-missing-kvs-rejected|run#22|AssertionError|assert unbound == "threw:InternalError", (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudfrontkeyvaluestore#CloudFrontKeyValueStore
Issue-Commit: 0afdaeeb647d89249e1847441652c337744bbdb1

# cloudfront: 5 net-new causes — a null-member validation sentence drops the word "null", ConnectionGroup.RoutingEndpoint is published as an ip:port authority, the KVS data plane is unaddressable, CreateDistributionTenant refuses a usable imported certificate, and cf.kvs() throws the wrong error name

> _Note: this issue was identified against the code base at commit `0afdaeeb647d89249e1847441652c337744bbdb1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution, CreateConnectionGroup, DescribeKeyValueStore, CreateDistributionTenant, UpdateFunction

## Description
THIS BUNDLE CONTAINS 5 CAUSES. A fixer must close all five before submitting.

--- Cause 1 of 5: the null-member validation sentence omits the word "null". ---
Failing check ids: cloudfront.create-distribution-oac-s3-origin-config-omitting-origin-access-identity-rejected.
AWS: Smithy (com.amazonaws.cloudfront#S3OriginConfig): member OriginAccessIdentity is @required with an added default of "" — "If you're using origin access control (OAC) instead of origin access identity, specify an empty OriginAccessIdentity element." Recorded behavior: a CreateDistribution whose Origins.Items[n].S3OriginConfig element omits OriginAccessIdentity entirely is refused HTTP 400 MalformedXML with the message "1 validation error detected: Value null at '<member-path>' failed to satisfy constraint: Member must not be null". The fixed text is "1 validation error detected: Value null at '" ... "' failed to satisfy constraint: Member must not be null"; the only variable part is <member-path>, which is derived from the submitted document (in the recorded run it was distributionConfig.origins.items.1.member.s3OriginConfig.originAccessIdentity — the index and member names come from the request, not from the template).
Emulator: same status and same code, but the message is "1 validation error detected: Value at '<member-path>' failed to satisfy constraint: Member must not be null" — the literal token "null" that follows "Value" is missing.
Why: AWS's constraint sentence states the offending VALUE as well as its location; a client (or an SDK retry/classification layer, or a test) that matches AWS's wording sees a sentence AWS never emits, and the message no longer says that the member was null rather than merely bad.
Fix: the validation-message formatter behind the cloudfront CreateDistribution DistributionConfig validator — the "member must not be null" branch must render "Value null at '<path>'", not "Value at '<path>'".
Traces: cloudfront.create-distribution-oac-s3-origin-config-omitting-origin-access-identity-rejected.

--- Cause 2 of 5: ConnectionGroup.RoutingEndpoint is published as an "<ip>:<port>" authority instead of a DNS name. ---
Failing check ids: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused.
AWS: Smithy (com.amazonaws.cloudfront#ConnectionGroup), member RoutingEndpoint: "The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net." The value is therefore a DNS host name — two or more dot-separated labels — and never an IP literal and never an authority carrying a port.
Emulator: the connection group created for a distribution tenant reports RoutingEndpoint as the emulator's own bind address and port, of the form "<ip>:<port>". Both tenant-domain-takeover checks stop on the very first read of that field. The specific address and port in a recording are per-run values and are not the requirement; the requirement is the DNS-name FORM.
Why: the RoutingEndpoint is exactly the value a client installs as the target of a Route 53 alias or CNAME for the tenant's domain. An authority with a port (or a bare IP) is not a legal DNS target, so no tenant domain can ever be pointed at the connection group and the whole multi-tenant domain lifecycle (claim, takeover, refusal of takeover) is unreachable.
Fix: the connection-group state/serializer in the cloudfront handlers that produce ConnectionGroup (CreateConnectionGroup, GetConnectionGroup, ListConnectionGroups, and the default group synthesized by CreateDistributionTenant) — RoutingEndpoint must be synthesized as the group's DNS name; where the emulator is actually reached belongs in endpoint resolution, not in this field. Related open issue 20261126T004507Z-cloudfront-ec2-elbv2-a-vpc-origin-distribution-announces.md describes the same family for a distribution's announced domain under a different service heading and does not carry these two checks.
Traces: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused.

--- Cause 3 of 5: the cloudfront-keyvaluestore data plane is announced on an account-id-prefixed host the emulator does not serve. ---
Failing check ids: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected.
AWS: recorded behavior only (endpoint construction is an endpoint-rules concern, not a modelled member). Every SDK derives the KVS data-plane host from the store's KvsARN as "<accountId>.<kvs-endpoint-authority>"; DescribeKeyValueStore(KvsARN=<arn>) answers 200 with KvsARN, ItemCount and an ETag that is deliberately NOT interchangeable with the CloudFront control-plane ETag for the same store.
Emulator: CreateKeyValueStore hands back an ARN from which the SDK derives "<accountId>.<emulator-host>", a host the emulator serves nothing on, and the call never leaves the harness: "egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on." The account id and the address are per-run values; the defect is that the emulator makes a client derive a host it does not answer on.
Why: no KVS data-plane call is answerable at all, so the entire cross-plane concurrency-token contract (control-plane ETag refused by PutKey with ValidationException "Pre-Condition failed during update of Key-Value-Store"; data-plane ETag refused by UpdateKeyValueStore with InvalidIfMatchVersion "The If-Match version is missing or not valid for the resource."; each API accepting its own ETag) is unverifiable and unusable.
Fix: endpoint resolution and virtual-host routing for the cloudfront-keyvaluestore data plane — the emulator must accept and route the account-id-prefixed authority it causes clients to derive from KvsARN. Open issues 20261217T164844Z-cloudfront-keyvaluestore-data-plane-is-still-unaddressable-the.md and 20261222T171225Z-cloudfront-cloudfront-keyvaluestore-s3-cloudfront-keyvaluestore-data-plane-is-announced-on-an.md describe this family under the cloudfront-keyvaluestore and cloudfront__cloudfront-keyvaluestore__s3 headings and do not carry this check's replay key.
Traces: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected.

--- Cause 4 of 5: CreateDistributionTenant refuses a usable imported us-east-1 ACM certificate, so the domain-ownership check is never reached. ---
Failing check ids: cloudfront.list-domain-conflicts-detects-collision.
AWS: recorded behavior only. ACM ImportCertificate performs no domain validation, so a self-signed certificate imported into us-east-1 covering the tenant domain is present, in-region and ISSUED — a certificate CloudFront accepts. CreateDistributionTenant naming that certificate in Customizations.Certificate.Arn therefore passes the certificate gate and is refused by the DOMAIN gate: HTTP 400 InvalidArgument "The request contains an invalid domain name." (entirely fixed text), because the tenant domain was never proven under DNS control. No tenant is created, and an independent GetDistributionTenantByDomain for that domain then answers EntityNotFound "The specified distribution tenant doesn't exist."
Emulator: the same request is refused 400 InvalidArgument with the CERTIFICATE sentence "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain." — served for a certificate that does exist, is in us-east-1 and is ISSUED. The code is right; the message is the wrong one of AWS's two refusal sentences.
Why: the client is told to re-import or re-issue a certificate that is fine, while the real fault — an unvalidated domain, whose fix is to prove DNS control — is hidden. The two faults have unrelated remedies, so the refusal is actively misleading.
Fix: the certificate gate in the cloudfront CreateDistributionTenant handler — an imported, us-east-1, ISSUED ACM certificate must pass it (import skips validation; a self-signed chain is still usable), and the domain-ownership check behind it must be the one that produces the refusal. This is the counterpart of fixed issue 20261216T212303Z-acm-cloudfront-createdistributiontenant-refuses-an-unusable-acm-certificate.md: that fix put the certificate gate in front of the domain gate, and the gate now fires for certificates AWS accepts.
Traces: cloudfront.list-domain-conflicts-detects-collision.

--- Cause 5 of 5: in a CloudFront Function with no KeyValueStore association, cf.kvs() throws an exception named "Error" instead of "InternalError". ---
Failing check ids: cloudfront.update-function-association-to-missing-kvs-rejected.
AWS: recorded behavior only — the cloudfront-js runtime's exception names are not described by the Smithy model. A cloudfront-js-2.0 function that does `import cf from 'cloudfront'` and calls `await cf.kvs().exists(<key>)` while the executing function version has NO KeyValueStoreAssociations throws an exception whose `name` property is "InternalError" (the check records it as 'threw:InternalError'). With a store associated, the identical code resolves and reports 'has-key:false'.
Emulator: the exception's `name` is the generic "Error" ('threw:Error'). The rest of this check is correct: UpdateFunction naming a never-created store ARN is refused InvalidArgument "The parameter KeyValueStoreAssociationArn is invalid; <arn> was not found.", the function's ETag does not move and no association is stored — only the runtime error NAME diverges.
Why: the documented way for function code to distinguish "no store is attached to me" from an ordinary key miss or runtime fault is to branch on the caught error's name. Function logic written and tested against the emulator takes a different branch at the real edge, and vice versa.
Fix: the CloudFront Functions JavaScript runtime's `cf.kvs()` binding, on both the TestFunction path and the edge-invoke path — when the executing function has no key value store associated, the thrown error must carry name "InternalError".
Traces: cloudfront.update-function-association-to-missing-kvs-rejected.

## Evidence
Behavioral suite replay, service heading `cloudfront`: 502/540 (93%), 38 failed; the five causes below are the failures not already owned by an open issue.

Cause 1 — cloudfront.create-distribution-oac-s3-origin-config-omitting-origin-access-identity-rejected:
  Expected (AWS): ('MalformedXML', "1 validation error detected: Value null at 'distributionConfig.origins.items.1.member.s3OriginConfig.originAccessIdentity' failed to satisfy constraint: Member must not be null")
  Actual (emulator): ('MalformedXML', "1 validation error detected: Value at 'distributionConfig.origins.items.1.member.s3OriginConfig.originAccessIdentity' failed to satisfy constraint: Member must not be null")
  The member path shown is the one the recorded request produced; the missing token is the word `null` after `Value`.

Cause 2 — cloudfront.distribution-tenant-allow-takeover-moves-active-domain and cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused:
  AssertionError: unexpected RoutingEndpoint form: '127.0.0.1:33155' (and '127.0.0.1:33717' in the second check).
  The checks accept any value matching ^[a-z0-9]+(\.[a-z0-9-]+)+$ — i.e. a DNS name such as d111111abcdef8.cloudfront.net, per the ConnectionGroup.RoutingEndpoint model documentation. The addresses/ports quoted are per-run values.

Cause 3 — cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected:
  simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on.
  Raised on the first cloudfront-keyvaluestore DescribeKeyValueStore(KvsARN=<arn returned by CreateKeyValueStore>), so the cross-plane ETag assertions never run.

Cause 4 — cloudfront.list-domain-conflicts-detects-collision:
  Expected (AWS): (400, 'InvalidArgument', 'The request contains an invalid domain name.')
  Actual (emulator): (400, 'InvalidArgument', "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or doesn't include a valid certificate chain.")
  for CreateDistributionTenant(DistributionId=<multi-tenant distribution>, Domains=[{Domain: <never-validated domain>}], Customizations={Certificate:{Arn: <self-signed certificate imported into us-east-1 for that exact domain>}}). The code matched; only the message is the wrong one of AWS's two sentences. Both sentences are entirely fixed text.

Cause 5 — cloudfront.update-function-association-to-missing-kvs-rejected:
  AssertionError: after the refused update the function answered 'threw:Error', expected no store to read — i.e. expected 'threw:InternalError'.
  Observed via TestFunction on a cloudfront-js-2.0 function whose body sets a response header to 'threw:' + e.name when `await cf.kvs().exists('locale-default')` raises.

## Steps to Reproduce
Build and boot the emulator from this checkout, then:

Cause 1: CreateDistribution with two origins where the second origin's <S3OriginConfig> element is present but contains no <OriginAccessIdentity> child. Read the 400 body's <Code> and <Message>; the message must begin "1 validation error detected: Value null at '".

Cause 2: CreateDistribution with a tenant-only (multi-tenant) configuration, then CreateDistributionTenant for a domain; read the tenant's ConnectionGroupId and GetConnectionGroup(Id=<that id>).RoutingEndpoint. It must be a DNS host name (dot-separated labels), not an "<ip>:<port>" authority.

Cause 3: cloudfront CreateKeyValueStore(Name=<name>), wait for READY, take KeyValueStore.ARN, then call cloudfront-keyvaluestore DescribeKeyValueStore(KvsARN=<arn>) with a stock SDK. The SDK derives host "<accountId>.<endpoint authority>"; the emulator must answer on it. Then exercise the cross-plane ETag contract: PutKey with the CloudFront control-plane ETag must be refused ValidationException "Pre-Condition failed during update of Key-Value-Store" and UpdateKeyValueStore with the data-plane ETag must be refused InvalidIfMatchVersion "The If-Match version is missing or not valid for the resource.", while each API accepts its own ETag.

Cause 4: Generate a self-signed certificate covering <domain> and ACM ImportCertificate it in us-east-1. CreateDistribution with a multi-tenant configuration. CreateDistributionTenant(DistributionId=<id>, Name=<name>, Domains=[{Domain: <domain>}], Enabled=false, Customizations={Certificate:{Arn:<imported arn>}}) and read (code, message): expect InvalidArgument "The request contains an invalid domain name.", not the SSL-certificate sentence. Then GetDistributionTenantByDomain(Domain=<domain>) must answer EntityNotFound "The specified distribution tenant doesn't exist."

Cause 5: CreateKeyValueStore and wait for READY. CreateFunction(Runtime=cloudfront-js-2.0) with a body that catches the exception from `await cf.kvs().exists('locale-default')` and writes 'threw:' + e.name into a request header. UpdateFunction naming a well-formed but never-created key-value-store ARN (expect the InvalidArgument refusal, unchanged ETag, no associations). Then TestFunction the DEVELOPMENT version with a viewer-request event and read that header: it must be 'threw:InternalError'. Associating the real store and re-testing must yield 'has-key:false'.

Or replay the check ids listed in trace_ids.
