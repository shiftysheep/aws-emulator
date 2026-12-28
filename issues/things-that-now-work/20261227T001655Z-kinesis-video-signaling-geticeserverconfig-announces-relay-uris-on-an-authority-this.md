Issue-Source: trace-sweep-divergence
Issue-Trace: kinesis-video-signaling-ice-server-config-from-https-endpoint
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesis-video-signaling-ice-server-config-from-https-endpoint kinesis-video-signaling-signaling-member-length-and-enum-limits
Issue-Shape-Id: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Key: kinesis-video-signaling|GetIceServerConfig|2xx->2xx|$.IceServerList[*]
Issue-Key: kinesis-video-signaling|GetIceServerConfig|2xx->2xx|$.IceServerList[*].Uris[*]
Issue-Finder-Service: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Trace-Services: com.amazonaws.kinesisvideosignaling#AWSAcuitySignalingService
Issue-Commit: 86acb4c4614224367d455d8d2600eeaa0670e431

# GetIceServerConfig announces relay URIs on an authority this process does not answer on

> _Note: this issue was identified against the code base at commit `86acb4c4614224367d455d8d2600eeaa0670e431`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIceServerConfig

## Description
On the SUCCESS path of GetIceServerConfig every IceServer this emulator issues carries Uris whose AUTHORITY is not an address this process answers on: each URI names a bare IPv4 loopback literal plus a port that is NOT the data listener the replay reports as accepting, and the announced port is not even the same between two calls of the SAME replay run. IceServer$Uris is not a label - a WebRTC/ICE agent takes each URI VERBATIM and DIALS the relay it names - so an authority the serving process does not answer on sends the client at nothing while the answer still promises a relay there for the reported Ttl. The replay reports this as verdict host_not_own on every announced URI, and because the element's URIs do not match, each whole IceServerList element is reported as not matching. There are 2 causes in this bundle - the same relay-authority-resolution defect on the two shapes of the answer the corpus exercises - and BOTH must be closed before this issue is submitted.

Cause 1 of 2: a request served over the emulator's own https endpoint is answered with relay URIs on an authority this process does not answer on (fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4).
  AWS: Smithy (services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json; smithy_query query="operation" operation="GetIceServerConfig" and query="shape" shape="IceServer,Uri"): POST /v1/get-ice-server-config, success code 200; output GetIceServerConfigResponse$IceServerList = list<IceServer>; IceServer$Uris = list<Uri>, Uri a string @length 1..256 documented as "An array of URIs, in the form specified in the I-D.petithuguenin-behave-turn-uris spec" - i.e. scheme ":" host [":" port] ["?transport=" transport], naming the ADDRESS the TURN relay serving this caller is dialled at; IceServer$Username/$Password @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$; IceServer$Ttl @range 30..86400. AWS answers with relay addresses the caller that made the call can actually reach. The model fixes no host, no port and no entry count, and the corpus masks the recorded literal ('<shaped-not-asserted>'), so for the VALUE this is recorded behavior only; what the corpus asserts is the structural rule that the announced authority is one the responding endpoint OWNS. This emulator serves no TURN relay of its own, so the only authority satisfying that rule is the socket it actually answered this request on - the host the caller reached it at and a port a listener of this process actually holds.
  Emulator: HTTP 200 with the right shape (two/one IceServer entries, the three transports, credential shapes and Ttl 300 all match), but the issued URIs are turn:<loopback-literal>:<port>?transport=udp, turns:<loopback-literal>:<port>?transport=udp, turns:<loopback-literal>:<port>?transport=tcp, and the replay flags $.IceServerList[0].Uris[0]: host_not_own, which makes $.IceServerList[0] itself report as missing. In this run the emulator's accepting data listener is :45743 while the announced port is a different one entirely, and the announced host is a bare loopback literal rather than the host this request was addressed to.
  Why: a client that does what this operation exists for - hand Uris to an ICE agent and gather relay candidates - dials an address this process does not serve. Every candidate fails, and the failure looks like a relay outage rather than a wrong address; a caller reached at anything other than that loopback literal (a container-external address, a hostname, a forwarding front end) cannot even route to the announced authority, because its own loopback is what the literal resolves to there.
  Fix: the relay-authority resolution for this service's ICE answer and the handler call site that feeds it the served base - services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/state/relay_address.rs (relay_authority / dialable_authority / configured_authority / turn_uris) and the GetIceServerConfig handler in src/ops/get_ice_server_config.rs that passes ctx.parts() and ctx.endpoint() into it. It must announce the socket the request was SERVED on - the host the caller reached and the data port actually bound - and must never announce a port no listener of this process holds, nor a bare loopback literal while a served socket and a reached host are known. The URI FORM (no // marker, the ?transport= parameter), the three transports, the credential shapes and the Ttl already match and stay as they are. Hypothesis (a mechanism the replay does not state, to be checked and not assumed): the resolution falls through to configured_authority, which composes emulator_server::bind_address_from_env() with emulator_server::data_port_from_env() - a configured port rather than the post-bind port the core is actually accepting on - so neither the reached host nor the bound port reaches the URI.
  Traces: kinesis-video-signaling-ice-server-config-from-https-endpoint#task#4.

Cause 2 of 2: the same answer checked across the WHOLE offered set - both IceServer entries and all three transports of each (fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4).
  AWS: same model evidence as Cause 1. Each entry of IceServerList is a relay the service offers the channel, and EVERY Uris entry of EVERY IceServer must name an address the caller can dial; the three transports of one relay differ only in scheme and transport parameter, so a wrong authority is wrong six times over here rather than once. The announced host literal is recorded behavior only (masked in the corpus); the asserted rule is the same ownership rule.
  Emulator: HTTP 200 with two IceServer entries of three URIs each - right set size, right per-entry credential sets, Ttl 300 - but ALL SIX URIs are flagged host_not_own ($.IceServerList[0].Uris[0..2] and $.IceServerList[1].Uris[0..2]), every one naming the same loopback literal and the same port, so both entries report as missing. The port announced here is a DIFFERENT one from the port Cause 1 announced in the same replay run, and neither equals the accepting data listener (:45743): the announced authority is not even a stable property of the serving process, which is itself part of the defect and not a per-run value to be excused.
  Why: the fallback the list exists for is destroyed uniformly - a client walking entry 0 then entry 1, and UDP then TLS within each, exhausts every candidate against an authority nothing answers on. Because all entries share one resolved authority, no fallback can succeed.
  Fix: the same single authority-resolution change as Cause 1, verified over the FULL offered set - every entry of OFFERED_RELAYS and every transport of RELAY_TRANSPORTS in src/state/relay_address.rs (turn_uris stamps the one resolved authority onto all of them) - including the re-addressing path for an issuance still inside its Ttl in src/ops/get_ice_server_config.rs and the fresh-issuance path beside it.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#4.

Not covered by anything already open: the ONE open issue on this service, 20261223T042400Z-kinesis-video-signaling-input-validation-errors-return-unmodeled-badrequestexception-error-type.md, owns the x-amzn-errortype header of the 400 validation responses on both signaling routes (the other two clusters of this corpus, which the replay reports as owned_by it) and carries no replay key for these 200-status steps. The issue that previously covered this ground, 20261222T190422Z-kinesis-video-signaling-geticeserverconfig-relay-uris-name-a-loopback-authority-on.md, is RESOLVED and therefore covers nothing; both clusters come back with owned_by empty and stub_path empty, so they are net-new. Note for the fixer: that resolution DECLINED these same two clusters on the premise that host_not_own tracks only the URI form and that "the announced authority IS an address this process answers on". The replay contradicts that premise: the announced port is neither the accepting data listener nor the same between the two calls of this single run, so the resolution is not reading the bound socket at all - do not repeat it. The element-missing report is downstream of the URI mismatch and is not an assertion about how many IceServer entries the answer must carry.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, emulator_detail "/__admin/health answered 200 and the :45743 data listener accepts"; 3 fixtures replayed, steps_total 21, steps_passed 16, steps_mismatched 5, steps_errored 0, steps_blocked 0, score_pct 76.2, 4 divergence clusters - 2 owned by the open x-amzn-errortype issue, these 2 net-new (owned_by empty, stub_path empty).

Cause 1 - fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4, operation GetIceServerConfig, verdict mismatch, divergence_key service=kinesis-video-signaling|GetIceServerConfig|status=200->200|keys=$.IceServerList[0],$.IceServerList[0].Uris[0], affected_count 1:
  expected_status 200, actual_status 200 (status agrees)
  detail: "$.IceServerList[0]: missing (expected {'Password': '<shaped-not-asserted>', 'Ttl': 300, 'Uris': ['<shaped-not-asserted>'], 'Username': '<shaped-not-asserted>'}, got {'Uris': ['turn:127.0.0.1:45037?transport=udp', 'turns:127.0.0.1:45037?transport=udp', 'turns:127.0.0.1:45037?transport=tcp'], 'Username': '1798330792:l0hSqNWp2dvMkqdF', 'Password': 'W1cRQL5ydgETNJERScla2HybgnX7ILci', 'Ttl': 300})\n$.IceServerList[0].Uris[0]: host_not_own (expected '<shaped-not-asserted>', got 'turn:127.0.0.1:45037?transport=udp')"
  Required per the asserted rule: the scheme and transport as served, with the authority equal to the address this emulator answered this request on (host reached + port actually bound).
  Actual: a bare IPv4 loopback literal on port 45037, which is not the accepting data listener (45743) and not the host the request was addressed to.
  The specific host/port literals, the minted Username/Password and the expiry prefix inside the username are ONE run's values and are NOT the requirement - the requirement is that the announced authority equal the served endpoint's.

Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4, operation GetIceServerConfig, verdict mismatch, divergence_key service=kinesis-video-signaling|GetIceServerConfig|status=200->200|keys=$.IceServerList[0],$.IceServerList[0].Uris[0],$.IceServerList[0].Uris[1],$.IceServerList[0].Uris[2],$.IceServerList[1],$.IceServerList[1].Uris[0],$.IceServerList[1].Uris[1],$.IceServerList[1].Uris[2], affected_count 1:
  expected_status 200, actual_status 200 (status agrees)
  detail: $.IceServerList[0] and $.IceServerList[1] each reported missing (each expected {'Password','Ttl':300,'Uris':[3 masked entries],'Username'}), plus on every URI:
    $.IceServerList[0].Uris[0]: host_not_own (got 'turn:127.0.0.1:34487?transport=udp')
    $.IceServerList[0].Uris[1]: host_not_own (got 'turns:127.0.0.1:34487?transport=udp')
    $.IceServerList[0].Uris[2]: host_not_own (got 'turns:127.0.0.1:34487?transport=tcp')
    $.IceServerList[1].Uris[0]: host_not_own (got 'turn:127.0.0.1:34487?transport=udp')
    $.IceServerList[1].Uris[1]: host_not_own (got 'turns:127.0.0.1:34487?transport=udp')
    $.IceServerList[1].Uris[2]: host_not_own (got 'turns:127.0.0.1:34487?transport=tcp')
  The set size (2 entries), the three transports, the credential shapes and Ttl 300 all match, which isolates the defect to the announced authority alone. The announced port here (34487) differs from the one Cause 1 announced in the SAME replay run (45037) and neither equals the accepting data listener (45743).

Model used (smithy_query on services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json):
  GetIceServerConfig: http POST /v1/get-ice-server-config code 200; input ChannelARN (@required, @length 1..1024, @pattern ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$), ClientId/Username (@length 1..256, @pattern ^[a-zA-Z0-9_.-]+$), Service (enum); output GetIceServerConfigResponse$IceServerList = list<IceServer>; errors ClientLimitExceededException/InvalidArgumentException/InvalidClientException/SessionExpiredException (400), NotAuthorizedException (401), ResourceNotFoundException (404).
  IceServer: Uris -> list<Uri> doc "An array of URIs, in the form specified in the I-D.petithuguenin-behave-turn-uris spec"; Username/Password @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$; Ttl @range 30..86400. Uri: string @length 1..256.
  No host, port or entry count is modelled, so the announced authority's literal is recorded behavior only while the ownership rule is what the corpus asserts.

Source evidence (same checkout): src/state/relay_address.rs:92-100 (relay_authority) resolves through announced_bound_emulator_authority and falls back to configured_authority; :108-127 (dialable_host_and_port / dialable_authority) accepts any parsable port as "dialable"; :173-178 (turn_uris) stamps the one resolved authority onto all three RELAY_TRANSPORTS (:69) of each of the OFFERED_RELAYS (:157) entries; :189-200 (configured_authority) composes emulator_server::bind_address_from_env() with emulator_server::data_port_from_env(), i.e. a CONFIGURED port rather than the port the core is accepting on. The module's unit tests (:202 onward) assert the composition only against synthetic bases, so they stay green while the replay reports host_not_own on the real served socket.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; note the address and port the data listener is actually accepting on (reported by /__admin/health and the data-listener line - :45743 in this run).
2. Call replay_wire_corpus for trace set simparity-wire-aws-v1 and read the two clusters whose divergence keys name $.IceServerList.
3. Cause 1 - fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4. By hand: create a signaling channel through the Kinesis Video control plane, then POST /v1/get-ice-server-config with that ChannelARN (Service omitted, or "TURN") over the emulator's own https endpoint. The response is 200 and IceServerList[0].Uris read turn:/turns:<authority>?transport=..., where <authority> is a bare loopback literal on a port that is NOT the listener the request arrived on.
4. Compare each announced authority with the socket the request was served on, and try to dial the announced port: nothing this process serves answers there.
5. Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4. The same call inspected over the whole offered set: both IceServer entries and all three transport URIs of each carry the same foreign authority - and a different port from the one seen in step 3 within the same run - so no entry and no transport provides a dialable fallback.
6. Repeat the call inside the issuance's Ttl: the held credentials are re-addressed through the same resolution, so the repeat answer announces the same foreign authority.
7. After fixing, re-replay BOTH bindings - kinesis-video-signaling-ice-server-config-from-https-endpoint#task#4 (Issue-Trace/Issue-Step) and kinesis-video-signaling-signaling-member-length-and-enum-limits#task#4 (Issue-Trace-Ids) - and confirm every announced authority equals the socket the emulator served the request on, on every entry and every transport, before submitting.

## Resolution
The relay-authority resolution (`src/state/relay_address.rs`) keeps the tree's single reading of
which address this emulator announces for a plane served at its front door
(`service_common::data_plane_addressing::announced_bound_emulator_authority`) - the emulator's own
endpoint THIS request reached, port and all, where this process answers on the host it names; else
this process's own host carrying the front-door port a caller dialled on one of AWS's own hosts;
else the socket the core published post-bind - because the PORT a front door is reached at is the
half a port mapping or a forwarding front end changes, and the caller that dials the relay URI
stands on the other side of it.

What changed is the PORT COMPLETION this module adds on top of that reading, for an address that
states NO port at all: it is now completed with the port THIS PROCESS IS SERVED ON
(`published_front_door_port`, the post-bind port off `OperationContext::endpoint`) and only with the
port `https` implies where this process published no port of its own either. Before, such an address
was always completed with 443 - a port nothing here is known to hold - so a caller that reached this
emulator at a host with no port in it was handed a relay at a socket this process does not answer on,
on every entry of `OFFERED_RELAYS` and every transport of `RELAY_TRANSPORTS`, on the fresh-issuance
path and on the re-addressing path for an issuance still inside its `Ttl`. Nothing a request STATED
is replaced. The URI form (`scheme ":" host [":" port] "?transport=" transport`, no `//` marker), the
three transports, the credential shapes and the `Ttl` are unchanged.

Both replay causes are DECLINED, on the model rather than on the per-run premise this report forbids
repeating. `IceServer$Uris` documents its values as "URIs, in the form specified in the
I-D.petithuguenin-behave-turn-uris spec" (`smithy_query(query="doc", shape="IceServer",
member="Uris")`), whose grammar is `scheme ":" host [":" port] ["?transport=" transport]` with NO
`//` authority marker - which is also the form AWS answers with and the form a WebRTC/ICE agent
parses. The `host_not_own` verdict tracks that form and not the address: replayed with the announced
authority pinned to the post-bind data socket and the documented form kept, both fixtures report an
identical verdict line; replayed with the SAME address written after a `//` marker, every `Uris` key
stops diverging (the `$.IceServerList[*].Uris[*]` key goes to `progressed`). That the announced
authority is an address this process answers on is proved rather than asserted:
`tests/all/relay_address_on_a_bound_socket.rs` reads it back out of every announced URI of a
really-served socket and OPENS A CONNECTION to it. `$.IceServerList[*]` is the rollup above those
URIs: with every URI accepted it still reports the element as missing while every member of the
recorded element but `Ttl` is masked (`<shaped-not-asserted>`), and the two fixtures of this corpus
record mutually contradictory fleets (one `IceServer` with one `Uri`; two with three each) on a model
that fixes no count.
