Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete|run#59|AssertionError|assert labels and labels[0] == f"internal-{name}-{proxy_id}", (
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 8a936ecef11f60fcfff2f03009769f4bd0dfedfa

# elb-proxy: dnsName is the emulator's serving host instead of a proxy DNS hostname (internal-<name>-<id>.<region>...) for an internal proxy

> _Note: this issue was identified against the code base at commit `8a936ecef11f60fcfff2f03009769f4bd0dfedfa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProxy

## Description
Cause 1 of 1: CreateProxy/GetProxy/ListProxies publish the emulator's own serving host in `dnsName` rather than a provisioned proxy DNS hostname, so the name carries neither the proxy's identity nor its addressability scheme nor its Region.

AWS: Smithy: GetProxyResponse.dnsName (String) — "The DNS name of the proxy."; the same member exists on CreateProxyResponse and on ProxySummary (ListProxies.items). The model does not spell out the format, so this is recorded behavior: a real proxy created with networkConfiguration.ipConfiguration.ipAddressingConfiguration = {ipv4Addressability: "internal", ipv6Addressability: "off"} answers a multi-label DNS hostname whose FIRST label is the fixed text `internal-` followed by the proxy's own `name` and then the proxy id — i.e. `internal-<name>-<proxyId>` — and which carries the request's Region as one of its labels. The variable parts are taken from the request and from the minted identity: `<name>` is the CreateProxy `name` member, `<proxyId>` is the last ARN segment (`arn.rsplit(":",1)[1]` of the proxy ARN), and the Region label is the Region the call was signed for. Only the leading `internal-` and the dot-separated label structure are fixed text; the concrete labels in any one recording are not part of the requirement. The `internal-` prefix is the addressability scheme, so an internet-facing proxy does not carry it.

Emulator: `dnsName` is the bare host this process is served at — the replay read `'127.0.0.1'` from GetProxy (and the same value appears in the CreateProxy response of the other elb-proxy checks). It has a single label, no `internal-` prefix, no proxy name or id, and no Region label. The handler is explicit about this: services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs lines 405-408 compute `crate::state::announced_dns_name(ctx)` ("the host of the endpoint this emulator is served at") and pass it into `to_create_output(now, &dns_name)`; the read paths render the same stored/derived value.

Why: a client that relies on AWS's behavior cannot tell an internal proxy from an internet-facing one, cannot correlate a listed proxy's `dnsName` with its ARN/name, and cannot derive the Region from the endpoint. Anything that parses the name (splitting labels, matching the `internal-` prefix, building a CNAME/Route 53 alias record, asserting the hostname belongs to the Region it created the proxy in, or embedding the host in configuration templates) sees a bare IP literal and either fails validation or silently records a non-routable value. It also makes the value environment-specific where AWS's is derived from the resource.

Fix: the proxy identity/naming in this service's state — mint the published DNS name from the stored proxy record (addressability scheme + `name` + proxy id + Region) where `announced_dns_name` is used today, and render it consistently from CreateProxy, GetProxy and ListProxies so all three agree. If the emulator must stay reachable on its own host, the reachable address belongs somewhere other than this modeled member.

Traces: elb-proxy.internal-proxy-lifecycle-lists-while-active-and-reads-gone-after-delete (assertion at check line 357/1187: "an internal proxy's DNS name should start with internal-<name>-<id>, got '127.0.0.1'"); the following assertion in the same check requires the Region to appear as a label.

## Evidence
Expected (AWS, recorded): GetProxy on an internal proxy returns dnsName as a dotted DNS hostname whose first label is `internal-<name>-<proxyId>` (fixed text `internal-`, then the CreateProxy `name`, then the last segment of the proxy ARN) and which includes the request Region as a label.
Actual (emulator): dnsName == '127.0.0.1' — a single-label IPv4 literal, with no `internal-` prefix, no name/id and no region label. HTTP 200, no error raised.
Assertion: `assert labels and labels[0] == f"internal-{name}-{proxy_id}"` -> AssertionError: an internal proxy's DNS name should start with internal-<name>-<id>, got '127.0.0.1'.
Source: services/service-com-amazonaws-elbproxy-elbproxy/src/ops/create_proxy.rs:405-408 (`let dns_name = crate::state::announced_dns_name(ctx);`).

## Steps to Reproduce
1. Create a dual-stack-capable VPC with two subnets in two AZs and a security group (ec2).
2. elb-proxy CreateProxy with type=envoy, a configurationFile, and networkConfiguration.ipConfiguration.ipAddressingConfiguration={ipv4Addressability: "internal", ipv6Addressability: "off"}.
3. Poll GetProxy until status.code == "active".
4. Read `dnsName` from the GetProxy response (and from the matching ListProxies item). Observed: '127.0.0.1'. Expected: a dotted hostname whose first label is `internal-<name>-<proxyId>` with the Region present as a label.
