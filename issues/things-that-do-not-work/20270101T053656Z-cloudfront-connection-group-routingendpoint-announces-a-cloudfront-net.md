Issue-Source: trace-sweep-divergence
Issue-Trace: cfetag-connection-group-etag-chain
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfetag-connection-group-etag-chain cloudfront-connection-group-errors cloudfront-connection-group-lifecycle cloudfront-resource-policy-lifecycle-on-connection-group
Issue-Shape-Id: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Key: cloudfront|CreateConnectionGroup|2xx->2xx|$.ConnectionGroup.RoutingEndpoint
Issue-Key: cloudfront|UpdateConnectionGroup|2xx->2xx|$.ConnectionGroup.RoutingEndpoint
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 0e18530f820458aa691d2c801577df72218241f5

# CloudFront connection group RoutingEndpoint announces a cloudfront.net host the emulator does not serve

> _Note: this issue was identified against the code base at commit `0e18530f820458aa691d2c801577df72218241f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnectionGroup

## Description
Two causes, one shared fault: ConnectionGroup.RoutingEndpoint is published as a generated *.cloudfront.net DNS name that the emulator is not reachable at, so the value fails the recorded host assertion with verdict host_not_own - the emulator announces an address other than the one it is reached on.

This is the complement of the DomainName fault carried by the open issue 20261114T142904Z-cloudfront-reopens-generated-identifiers-and-published-domain-names.md (there a distribution publishes an IP:port where AWS publishes a cloudfront.net name; that issue's own note records that the emulator must also ANSWER on the name it publishes). Neither that issue nor the open edge-unreachability issues carry the two ConnectionGroup replay keys below, and the replay marks both clusters unowned.

Cause 1 of 2: CreateConnectionGroup publishes a routing endpoint the emulator does not answer on.
AWS: 201 whose ConnectionGroup.RoutingEndpoint is the DNS name assigned to the connection group, which AWS actually serves (Smithy: ConnectionGroup.RoutingEndpoint, 'The routing endpoint (also known as the DNS name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net'; http {POST, /2020-05-31/connection-group, 201}). The fixture asserts the member's form AND that the announced host is one the responder serves (expected is recorded as '<shaped-not-asserted>', i.e. the literal string is not the assertion).
Emulator: returns a freshly generated '<14-char label>.cloudfront.net' name - a name that resolves nowhere in the replay environment and that the emulator's own data listener does not answer on - and the step diverges with verdict host_not_own on $.ConnectionGroup.RoutingEndpoint.
Why: RoutingEndpoint is what a client puts in a Host header, a CNAME target or TLS SNI to send distribution-tenant traffic through the connection group. A client that takes the announced name and connects to it reaches nothing, so the whole connection-group-then-serve-traffic workflow is untestable; the member must be a cloudfront.net-form name that the emulator also serves (one requirement, not two alternatives).
Fix: the connection-group routing-endpoint derivation in cloudfront state, plus CreateConnectionGroup's response construction - derive a name the emulator's listener answers on.
Traces: cfetag-connection-group-etag-chain#task#1 (4 affected steps, incl. cloudfront-connection-group-lifecycle#task#1 and cloudfront-resource-policy-lifecycle-on-connection-group#setup#1).

Cause 2 of 2: UpdateConnectionGroup republishes the same unreachable endpoint.
AWS: 200 whose ConnectionGroup.RoutingEndpoint is the same served DNS name the create returned (Smithy: UpdateConnectionGroup, http {PUT, /2020-05-31/connection-group/{Id}, 200}, output ConnectionGroup httpPayload).
Emulator: the stored generated cloudfront.net name, again not a host it answers on - verdict host_not_own on the same key. The pair of clusters is what shows the fault is in the shared routing-endpoint derivation/state rather than in one handler's projection.
Why/Fix: as cause 1, on UpdateConnectionGroup's readback projection.
Traces: cloudfront-connection-group-errors#teardown#6.

The concrete labels quoted below are per-run generated values and are not requirements; the requirement is that RoutingEndpoint be a DNS name of the documented cloudfront.net form that the emulator actually serves.

## Evidence
Replay of simparity-wire-aws-v1 (emulator_up=true, /__admin/health answered 200 and the data listener accepts; 1942 steps, 1884 passed, score 97.0%). Two unowned mismatch clusters (stub_path empty, owned_by empty):
1. CreateConnectionGroup 201->201 - cfetag-connection-group-etag-chain#task#1: $.ConnectionGroup.RoutingEndpoint host_not_own, expected '<shaped-not-asserted>', got 'dqiao40zvvjyb2.cloudfront.net'. affected_count=4: cfetag-connection-group-etag-chain#task#1, cloudfront-connection-group-errors#task#1, cloudfront-connection-group-lifecycle#task#1, cloudfront-resource-policy-lifecycle-on-connection-group#setup#1.
2. UpdateConnectionGroup 200->200 - cloudfront-connection-group-errors#teardown#6: same key, same expected, got 'dt6rjxf97x3283.cloudfront.net'.
Both announced hosts are outside the emulator: the replay reached it on the :36861 data listener, and neither cloudfront.net label resolves to or is served by that listener, which is exactly what the host_not_own verdict records.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from that checkout; replay the wire corpus (trace set simparity-wire-aws-v1).
2. Representative step: fixture cfetag-connection-group-etag-chain, step task#1 - POST /2020-05-31/connection-group and read ConnectionGroup.RoutingEndpoint; it is a generated <label>.cloudfront.net name.
3. Try to address the connection group at the announced name (resolve it / send a request with it as Host): nothing answers - the emulator serves only the address the replay reached it on.
4. cloudfront-connection-group-errors#teardown#6 - PUT /2020-05-31/connection-group/{Id} and read ConnectionGroup.RoutingEndpoint: the same stored unreachable name is republished on the update path.
