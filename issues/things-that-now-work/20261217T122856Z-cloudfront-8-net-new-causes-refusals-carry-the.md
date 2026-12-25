Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront.cache-behavior-realtime-log-config-by-name-rejected-arn-attaches cloudfront.deleted-published-connection-function-refused-in-both-stages cloudfront.distribution-disabled-logging-discards-bucket-and-prefix cloudfront.function-kvs-swap-to-missing-store-rejected cloudfront.key-value-store-arn-names-account-and-uuid-and-binds-a-function cloudfront.update-function-association-to-missing-kvs-rejected cloudfront.function-update-without-code-rejected cloudfront.get-public-key-returns-each-created-member cloudfront.distribution-tenant-allow-takeover-moves-active-domain cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected
Issue-Key: cloudfront.cache-behavior-realtime-log-config-by-name-rejected-arn-attaches|run#28|AssertionError|assert (code, message) == ("InvalidArgument", (
Issue-Key: cloudfront.deleted-published-connection-function-refused-in-both-stages|run#15|AssertionError|assert republish == ("EntityNotFound", _GONE), f"publish of the deleted function: {republish!r}"
Issue-Key: cloudfront.distribution-disabled-logging-discards-bucket-and-prefix|run#18|AssertionError|assert logging["Bucket"] == "", f"Logging.Bucket read back {logging['Bucket']!r}, expected ''"
Issue-Key: cloudfront.function-kvs-swap-to-missing-store-rejected|run#11|AssertionError|assert got == (
Issue-Key: cloudfront.key-value-store-arn-names-account-and-uuid-and-binds-a-function|run#25|AssertionError|assert got == want, f"a function naming a store that does not exist was refused with {got!r}"
Issue-Key: cloudfront.update-function-association-to-missing-kvs-rejected|run#16|AssertionError|assert refusal == (
Issue-Key: cloudfront.function-update-without-code-rejected|run#8|AssertionError|assert (code, message) == (
Issue-Key: cloudfront.get-public-key-returns-each-created-member|run#11|AssertionError|assert whole["PublicKeyConfig"].get(member) == sent, (
Issue-Key: cloudfront.distribution-tenant-allow-takeover-moves-active-domain|run#20|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused|run#21|AssertionError|assert _ROUTE_HOST.match(route_host), f"unexpected RoutingEndpoint form: {route_host!r}"
Issue-Key: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected|run#8|EgressRefused|data = kvs.describe_key_value_store(KvsARN=arn)
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.cloudfrontkeyvaluestore#CloudFrontKeyValueStore
Issue-Commit: bc483ce7861669408562360f07004edd83f75a05

# cloudfront: 8 net-new causes — refusals carry the wrong code/wording and reads publish values AWS does not (realtime-log ARN, deleted connection function, disabled Logging, KVS association ARN, functionCode null, EncodedKey newline, RoutingEndpoint form, KVS data-plane host)

> _Note: this issue was identified against the code base at commit `bc483ce7861669408562360f07004edd83f75a05`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateFunction

## Description
Eight independent causes in which the emulator answers the right-ish outcome with the wrong error class/message, or reads a stored value back in a form AWS never publishes. Open issues 20261217T014318Z-cloudfront-argument-refusals-answer-the-wrong-error-code.md and 20261029T175823Z-cloudfront-s3-an-oac-protected-s3-origin-never.md describe neighbouring symptoms but carry none of these replay keys; no check below is marked owned.

Cause 1 of 8: a cache behavior whose RealtimeLogConfigArn holds a configuration NAME draws the wrong refusal.
AWS: Smithy: CreateDistributionWithTags/CreateDistribution model both InvalidArgument (400) and NoSuchRealtimeLogConfig (404). A RealtimeLogConfigArn that is not an ARN at all (a bare configuration name) fails the argument check: 400 / InvalidArgument / "The parameter RealtimeLogConfigArn is invalid or does not exist." (fixed text, no variable part); the equivalent request naming the configuration's real ARN is accepted and attaches.
Emulator: answers NoSuchRealtimeLogConfig / "The specified real-time log configuration does not exist." — the not-found class for a well-formed-but-absent ARN, selected for a malformed one.
Why: a client distinguishing "you passed something that is not an ARN" (fix the request) from "that configuration does not exist" (create it) is told the wrong thing, and sees 404 where AWS returns 400.
Fix: the distribution-create validation that resolves RealtimeLogConfigArn — classify a non-ARN value as InvalidArgument before the registry lookup.
Traces: cloudfront.cache-behavior-realtime-log-config-by-name-rejected-arn-attaches

Cause 2 of 8: publishing a DELETED connection function is refused as a version conflict.
AWS: recorded behavior only. After DeleteConnectionFunction, a publish of that function is refused with EntityNotFound / "The specified connection function does not exist." (fixed text) in both stages — the existence check precedes the If-Match/version check.
Emulator: answers InvalidIfMatchVersion / "The If-Match version is missing or not valid for the resource."
Why: the client cannot tell a deleted function from a stale ETag, so retry logic re-reads an ETag that will never exist instead of recreating the function. This is the same precedence bug already filed for Anycast IP lists (20261215T084917Z, 20261216T050141Z), in the connection-function handler.
Fix: the connection-function publish handler — resolve the function first and answer EntityNotFound before validating If-Match.
Traces: cloudfront.deleted-published-connection-function-refused-in-both-stages

Cause 3 of 8: a disabled Logging block keeps its Bucket and Prefix.
AWS: Smithy LoggingConfig doc: "If you specify false for Enabled but you specify values for Bucket and prefix, the values are automatically deleted." So after a write with Logging.Enabled=false, GetDistribution/GetDistributionConfig read Bucket "" and Prefix "".
Emulator: Logging.Bucket reads back the submitted bucket authority (e.g. "<bucket>.s3.amazonaws.com") instead of "".
Why: a client reading the config back believes logs are being written to that bucket, and a round-trip (read-modify-write) re-submits a bucket AWS had discarded. Open issue 20261029T175823Z-cloudfront-s3-an-oac-protected-s3-origin-never.md names this symptom for the cloudfront__s3 suite; it does not carry this check.
Fix: the distribution create/update state writer — normalise LoggingConfig to empty Bucket/Prefix when Enabled is false.
Traces: cloudfront.distribution-disabled-logging-discards-bucket-and-prefix

Cause 4 of 8: the KeyValueStoreAssociationArn not-found refusal is emulator-authored prose.
AWS: Smithy: CreateFunction/UpdateFunction model InvalidArgument (400). Naming a key-value-store ARN of the account's own form that no store carries is refused 400 / InvalidArgument / "The parameter KeyValueStoreAssociationArn is invalid; <arn> was not found." — fixed text with the submitted ARN as its only variable part — and the function/association is unchanged (same ETag, same stored associations).
Emulator: answers InvalidArgument with "An argument is invalid: the key value store <arn> does not exist".
Why: the code matches but the message does not; clients and operators parsing/logging AWS's sentence see non-AWS prose, and the member name the sentence must name (KeyValueStoreAssociationArn) is absent. The fixed issue 20261213T103207Z-cloudfront-a-cloudformation-rename-of-a-kvs-associated.md touched this same sentence; this is a wording divergence on a refusal AWS also makes, not a call left refused.
Fix: the shared KVS-association validation used by CreateFunction and UpdateFunction — emit AWS's parameter sentence.
Traces: cloudfront.function-kvs-swap-to-missing-store-rejected, cloudfront.key-value-store-arn-names-account-and-uuid-and-binds-a-function, cloudfront.update-function-association-to-missing-kvs-rejected

Cause 5 of 8: UpdateFunction without FunctionCode words the null-member violation its own way.
AWS: Smithy: UpdateFunction.FunctionCode is required (blob, length 1..40960). Omitting it is refused with MalformedXML / "1 validation error detected: Value at 'functionCode' failed to satisfy constraint: Member must not be null" — the member path 'functionCode' is the variable part, the rest fixed — and the stored code/ETag are untouched.
Emulator: answers MalformedXML with "1 validation error detected: Value null at 'functionCode' failed to satisfy constraint: Member must not be null" — an extra "null" after "Value".
Why: AWS words a MISSING member as "Value at '<member>'" and only renders "Value <x> at" when a value was supplied; clients asserting on the AWS sentence (and humans diffing it) see a message AWS never produces.
Fix: the request-validation message formatter shared by the function handlers — omit the value token for an absent member.
Traces: cloudfront.function-update-without-code-rejected

Cause 6 of 8: GetPublicKey reads EncodedKey back without the submitted trailing newline.
AWS: Smithy: GetPublicKey returns PublicKey.PublicKeyConfig.EncodedKey; AWS stores and returns the PEM text verbatim, so every member of the created PublicKeyConfig reads back byte-for-byte as sent, including the final newline after "-----END PUBLIC KEY-----".
Emulator: the read-back EncodedKey is the submitted PEM with the trailing "\n" stripped.
Why: a client that hashes, signs over, or re-submits the stored key gets a different byte string than it created; PEM parsers that require the terminating newline reject the value.
Fix: the public-key create/read path — store and serialize EncodedKey verbatim (no trim).
Traces: cloudfront.get-public-key-returns-each-created-member

Cause 7 of 8: ConnectionGroup.RoutingEndpoint is published as an IP:port literal.
AWS: Smithy doc for ConnectionGroup.RoutingEndpoint: "The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net." It is always a dotted DNS host name (lowercase labels, at least one dot) and never carries a port.
Emulator: CreateConnectionGroup returns RoutingEndpoint as a host:port authority with no dots in the host label sense (an IPv4 literal plus ":<port>"), e.g. "127.0.0.1:36797".
Why: RoutingEndpoint is what a customer puts in DNS as the CNAME/alias target for a tenant's domain; a value that is not a DNS name cannot be used that way, and any client validating/parsing it fails. The environment's actual host and port are not the issue — the FORM is: a DNS name, not an address:port. Sibling issues already filed for DomainName (20261114T142904Z, 20261213T235154Z-cloudfront-3-net-new-causes) do not cover RoutingEndpoint.
Fix: the connection-group creation path's endpoint synthesis (and the tenant read paths that echo it) — mint a DNS-form routing endpoint for the group.
Traces: cloudfront.distribution-tenant-allow-takeover-moves-active-domain, cloudfront.distribution-tenant-reject-takeover-of-active-domain-refused

Cause 8 of 8: the KeyValueStore data plane is announced on an account-id-prefixed host the emulator does not serve.
AWS: recorded behavior only. A client derives the cloudfront-keyvaluestore data-plane host from the store ARN; in a recording the control-plane ETag and the data-plane ETag are both obtainable, and the check's point is that they are NOT interchangeable (each plane refuses the other's version token).
Emulator: the derived host is "<accountId>.<control-plane host>" (e.g. 000000000000.127.0.0.1) and the run is refused before any request is sent: "egress refused: '000000000000.127.0.0.1' is not the endpoint under test" — the emulator announces an address other than the endpoint it is reached on, so the whole ETag-interchange contract is unobservable.
Why: no KVS data-plane call can be made from an SDK client at all; the control/data-plane version-token contract cannot be exercised. Open issues 20261117T143723Z-cloudfront-cloudfront-keyvaluestore-s3-the-cloudfront-keyvaluestore-data.md and 20261207T021836Z-cloudfront-reopens-the-cloudfront-keyvaluestore-data-plane-is-still.md describe the same host defect for other checks but do not carry this one.
Fix: the KVS endpoint/ARN synthesis and data-plane routing — publish a data-plane authority the emulator answers on, and accept it for the <accountId>-prefixed form a client derives.
Traces: cloudfront.key-value-store-control-and-data-plane-etags-not-interchangeable-rejected

## Evidence
Replay output, one line per cause:
1. cache-behavior-realtime-log-config-by-name-rejected-arn-attaches: "a configuration name in RealtimeLogConfigArn was refused 'NoSuchRealtimeLogConfig' 'The specified real-time log configuration does not exist.'"; expected ('InvalidArgument', 'The parameter RealtimeLogConfigArn is invalid or does not exist.').
2. deleted-published-connection-function-refused-in-both-stages: "publish of the deleted function: ('InvalidIfMatchVersion', 'The If-Match version is missing or not valid for the resource.')"; expected ('EntityNotFound', 'The specified connection function does not exist.').
3. distribution-disabled-logging-discards-bucket-and-prefix: "Logging.Bucket read back 'sim2real-cflog-<token>.s3.amazonaws.com', expected ''".
4. function-kvs-swap-to-missing-store-rejected / key-value-store-arn-names-account-and-uuid-and-binds-a-function / update-function-association-to-missing-kvs-rejected: all three report ('InvalidArgument', 'An argument is invalid: the key value store arn:aws:cloudfront::<account>:key-value-store/<uuid> does not exist'); expected ('InvalidArgument', 'The parameter KeyValueStoreAssociationArn is invalid; arn:aws:cloudfront::<account>:key-value-store/<uuid> was not found.').
5. function-update-without-code-rejected: ('MalformedXML', "1 validation error detected: Value null at 'functionCode' failed to satisfy constraint: Member must not be null"); expected ('MalformedXML', "1 validation error detected: Value at 'functionCode' failed to satisfy constraint: Member must not be null").
6. get-public-key-returns-each-created-member: "GetPublicKey EncodedKey: sent '-----BEGIN PUBLIC KEY-----\n...\n-----END PUBLIC KEY-----\n', got '...-----END PUBLIC KEY-----'" (trailing newline dropped).
7. distribution-tenant-allow-takeover-moves-active-domain and distribution-tenant-reject-takeover-of-active-domain-refused: "unexpected RoutingEndpoint form: '127.0.0.1:36797'" / "'127.0.0.1:39051'" against the required dotted-DNS form ^[a-z0-9]+(\.[a-z0-9-]+)+$.
8. key-value-store-control-and-data-plane-etags-not-interchangeable-rejected: "CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1 ... simparity.egress.EgressRefused: '000000000000.127.0.0.1' is not the endpoint under test".

## Steps to Reproduce
Replay the checks in trace_ids. Per cause: (1) CreateDistributionWithTags with DefaultCacheBehavior.RealtimeLogConfigArn set to a real-time log configuration's NAME, then with its ARN. (2) CreateConnectionFunction, DeleteConnectionFunction, then publish the deleted function. (3) CreateDistribution/UpdateDistribution with Logging {Enabled: false, Bucket: <bucket>.s3.amazonaws.com, Prefix: p/} and read the config back. (4) CreateFunction/UpdateFunction with KeyValueStoreAssociations naming an account-form key-value-store ARN that no store carries. (5) UpdateFunction with Name+IfMatch+FunctionConfig and no FunctionCode (raw client). (6) CreatePublicKey with a PEM ending in a newline, then GetPublicKey. (7) CreateConnectionGroup and inspect RoutingEndpoint. (8) DescribeKeyValueStore, then any cloudfront-keyvaluestore data-plane call built from the store ARN.
