Issue-Source: trace-sweep-divergence
Issue-Trace: elb-proxy-internal-proxy-attribute-configuration-network-updates
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: elb-proxy-internal-proxy-attribute-configuration-network-updates elb-proxy-internal-proxy-cbor-lifecycle elb-proxy-internal-proxy-tag-round-trip
Issue-Shape-Id: com.amazonaws.elbproxy#ELBProxy
Issue-Key: elb-proxy|CreateProxy|2xx->2xx|$.dnsName
Issue-Key: elb-proxy|GetProxy|2xx->2xx|$.dnsName
Issue-Key: elb-proxy|UpdateProxyNetworkConfiguration|2xx->2xx|$.dnsName
Issue-Key: elb-proxy|ListProxies|2xx->2xx|$.items[*].dnsName
Issue-Finder-Service: com.amazonaws.elbproxy#ELBProxy
Issue-Trace-Services: com.amazonaws.elbproxy#ELBProxy
Issue-Commit: 2d47e9239144864fbe110db1808d1ff41dbdd183

# elb-proxy publishes dnsName in a .localhost zone the emulator does not answer on (4 ops)

> _Note: this issue was identified against the code base at commit `2d47e9239144864fbe110db1808d1ff41dbdd183`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProxy

## Description
Every operation of this service that reports a proxy's `dnsName` publishes the name inside the pseudo-zone `.localhost` instead of a zone the responder is actually reachable in, so the replay flags each one `host_not_own`. The four causes below are the same defect surfaced by the four operations that render the member; they share one derivation site (`state/published_dns_name.rs`).

Cause 1 of 4: CreateProxy$dnsName.
AWS: `CreateProxyResponse$dnsName` is documented only as "The DNS name of the proxy" (Smithy: CreateProxyResponse.dnsName, ELB Proxy / rpcv2Cbor). Recorded behavior: the name is a resolvable regional name of the form `[internal-]<proxy-name>-<id>.elb-proxy.<region>.on.aws` — the `internal-` prefix, the proxy's own name and ARN id, the service label `elb-proxy` and the region are taken from the request and the stored record; the trailing zone is the responder's own, which for the recording is AWS's regional zone. The status is 200 and the shape of the member is otherwise correct.
Emulator: answers 200 and returns the correctly structured first labels but in the zone `localhost` (recorded example shape: `internal-<name>-<id>.elb-proxy.us-west-2.localhost`), a zone the emulator does not answer in — the replay verdict is `host_not_own` on `$.dnsName`.
Why: `dnsName` is the one value a client uses to reach the proxy. A client that takes the published name and resolves it gets either NXDOMAIN or, where a resolver maps `*.localhost`, a loopback address on which nothing of this emulator listens — so every client that drives the control plane and then dials the proxy fails, and the failure is indistinguishable from the proxy never coming up. Clients that merely parse the name for region/scheme also read a zone that names no endpoint.
Fix: the derivation of the announced zone and the composed name — `announced_zone` / `proxy_dns_name` in the service's published-dns-name state module — must announce the authority this emulator is actually served at, not a synthesized `.localhost` zone, so that the name it publishes is a name it answers on.
Traces: fixture `elb-proxy-internal-proxy-attribute-configuration-network-updates`, step `task#8`; same cluster also at `elb-proxy-internal-proxy-cbor-lifecycle#task#8` and `elb-proxy-internal-proxy-tag-round-trip#task#9`.

Cause 2 of 4: GetProxy$dnsName.
AWS: `GetProxyResponse$dnsName` reports the SAME name the create reported, in the responder's own zone (Smithy: GetProxy -> GetProxyResponse.dnsName; recorded behavior only for the zone).
Emulator: 200 with `$.dnsName` in the `.localhost` zone; verdict `host_not_own`.
Why: a client that re-reads the proxy to pick up its endpoint gets the same unreachable name as the create, so retrying the read never recovers a usable address.
Fix: same derivation site as Cause 1 — GetProxy renders from the shared helper, so it is fixed with it, not separately.
Traces: fixture `elb-proxy-internal-proxy-attribute-configuration-network-updates`, step `task#9`; cluster also at `...network-updates#task#19`, `elb-proxy-internal-proxy-cbor-lifecycle#task#9`, `elb-proxy-internal-proxy-tag-round-trip#task#10`.

Cause 3 of 4: UpdateProxyNetworkConfiguration$dnsName.
AWS: the network-configuration update echoes the proxy's published name unchanged (Smithy: UpdateProxyNetworkConfiguration -> UpdateProxyNetworkConfigurationResponse.dnsName; recorded behavior only for the zone).
Emulator: 200 with `$.dnsName` in the `.localhost` zone; verdict `host_not_own`.
Why: a caller that changes subnets and reads the response to confirm its endpoint is unchanged is handed an unreachable name, so it cannot verify the proxy is still addressable after the update.
Fix: same derivation site as Cause 1.
Traces: fixture `elb-proxy-internal-proxy-attribute-configuration-network-updates`, step `task#18`.

Cause 4 of 4: ListProxies$items[].dnsName.
AWS: each `ProxySummary` in the listing carries the same published name as a direct read of that proxy (Smithy: ListProxies -> ListProxiesResponse.items / ProxySummary.dnsName). This step asserts the value, and the recording's name ends in `.elb-proxy.<region>.on.aws`.
Emulator: 200, with the item's name identical through the region label but with the zone replaced by `localhost`, so the asserted value does not match and the verdict is `host_not_own`.
Why: a client that enumerates proxies and dials them from the listing gets an unreachable name for every proxy at once, and the listing no longer agrees with any zone this emulator serves.
Fix: same derivation site as Cause 1 — the summary projection uses the shared helper.
Traces: fixture `elb-proxy-internal-proxy-cbor-lifecycle`, step `task#10`.

No open elb-proxy issue covers this: the open ones are the CreateProxy IP-addressability validation issue and the GetProxyAttributes / ListCertificateAssociations / DisassociateCertificate / GetProxyUpdate stubs.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200, data listener :39087).

Cause 1 — service=elb-proxy|CreateProxy|status=200->200|keys=$.dnsName, expected 200 / actual 200:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-sim2real-probe-envoy-56422e23-c9d8031cf570b025.elb-proxy.us-west-2.localhost')
  affected: elb-proxy-internal-proxy-attribute-configuration-network-updates#task#8, elb-proxy-internal-proxy-cbor-lifecycle#task#8, elb-proxy-internal-proxy-tag-round-trip#task#9

Cause 2 — service=elb-proxy|GetProxy|status=200->200|keys=$.dnsName, expected 200 / actual 200:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-...elb-proxy.us-west-2.localhost')
  affected: ...network-updates#task#9, ...network-updates#task#19, elb-proxy-internal-proxy-cbor-lifecycle#task#9, elb-proxy-internal-proxy-tag-round-trip#task#10

Cause 3 — service=elb-proxy|UpdateProxyNetworkConfiguration|status=200->200|keys=$.dnsName, expected 200 / actual 200:
  $.dnsName: host_not_own (expected '<shaped-not-asserted>', got 'internal-...elb-proxy.us-west-2.localhost')
  affected: ...network-updates#task#18

Cause 4 — service=elb-proxy|ListProxies|status=200->200|keys=$.items[0].dnsName, expected 200 / actual 200:
  $.items[0].dnsName: host_not_own (expected 'internal-sim2real-probe-px-5e24ad36-237b222e8771935a.elb-proxy.us-west-2.on.aws', got 'internal-sim2real-probe-px-5e24ad36-237b222e8771935a.elb-proxy.us-west-2.localhost')
  affected: elb-proxy-internal-proxy-cbor-lifecycle#task#10

Expected (all four): a `dnsName` whose zone is one the responder answers in — the recorded AWS form is `[internal-]<name>-<id>.elb-proxy.<region>.on.aws`, with only the trailing zone environment-specific.
Actual (all four): the same labels with the zone `localhost`, which this emulator does not serve.

Derivation site in the checkout: services/service-com-amazonaws-elbproxy-elbproxy/src/state/published_dns_name.rs lines 60-84 (`announced_zone` falls back to the loopback zone; `proxy_dns_name` composes `<label>.elb-proxy.<region>.<zone>`).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1.
3. Cause 1: fixture elb-proxy-internal-proxy-attribute-configuration-network-updates, step task#8 (CreateProxy for an internal proxy) — inspect $.dnsName in the response.
4. Cause 2: same fixture, step task#9 (GetProxy on the created proxy) — inspect $.dnsName.
5. Cause 3: same fixture, step task#18 (UpdateProxyNetworkConfiguration) — inspect $.dnsName.
6. Cause 4: fixture elb-proxy-internal-proxy-cbor-lifecycle, step task#10 (ListProxies) — inspect $.items[0].dnsName.
7. In each case the published name ends in `.elb-proxy.<region>.localhost`, a zone the emulator does not answer in, instead of a zone it serves.
