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
Issue-Commit: 0d5e8c8a4144b858af22ac29505aa6b7bab5edff

# Issued ICE relay URIs still report host_not_own on the GetIceServerConfig success path

> _Note: this issue was identified against the code base at commit `0d5e8c8a4144b858af22ac29505aa6b7bab5edff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIceServerConfig

## Description
On the SUCCESS path of GetIceServerConfig every relay URI this emulator issues is still reported by the replay as naming an authority this process is not reached on (verdict host_not_own on every $.IceServerList[*].Uris[*] key), and because an element's URIs do not match, each whole IceServerList element is reported as not matching. IceServer$Uris is not a label: a WebRTC/ICE agent takes each URI VERBATIM and DIALS the relay it names, so an authority the serving process does not answer on sends the client at nothing while the answer still promises a relay there for the reported Ttl. There are 2 causes in this bundle - the same relay-authority defect on the two shapes of the answer the corpus exercises (a single-entry answer served over the emulator's own https endpoint, and the full two-entry/three-transport offered set) - and BOTH must be closed before this issue is submitted.

Cause 1 of 2: a request served over the emulator's own https endpoint is answered with relay URIs whose authority is not one this process answers on (fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4).
  AWS: Smithy (services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json; smithy_query query="operation" operation="GetIceServerConfig", query="doc" shape="IceServer" member="Uris"): POST /v1/get-ice-server-config, success code 200; output GetIceServerConfigResponse$IceServerList = list<IceServer>; IceServer$Uris is documented as "An array of URIs, in the form specified in the I-D.petithuguenin-behave-turn-uris spec. These URIs provide the different addresses and/or protocols that can be used to reach the TURN server" - i.e. the ADDRESS at which the relay serving THIS caller is dialled; IceServer$Username/$Password @length 1..256 @pattern ^[a-zA-Z0-9_.-]+$; IceServer$Ttl @range 30..86400; errors ClientLimitExceededException/InvalidArgumentException/InvalidClientException/SessionExpiredException 400, NotAuthorizedException 401, ResourceNotFoundException 404. AWS answers with relay addresses the caller that made the call can actually reach. The model fixes no host, no port and no entry count, and the corpus MASKS the recorded literal (expected '<shaped-not-asserted>' for Uris/Username/Password, Ttl 300 asserted), so the VALUE is recorded behavior only; what the corpus asserts is the structural rule that the announced authority is one the responding endpoint OWNS. This emulator serves no TURN relay of its own, so the only authority satisfying that rule is the socket it actually answered the request on - the host the caller reached it at and a port a listener of this process actually holds.
  Emulator: HTTP 200 with the right shape (entry count, the three transports, credential shapes and Ttl 300 all match), but the replay reports $.IceServerList[0].Uris[0]: host_not_own and, downstream of that, $.IceServerList[0]: missing. The issued values read turn:<host>:<port>?transport=udp, turns:<host>:<port>?transport=udp, turns:<host>:<port>?transport=tcp, written in the no-`//`-marker form, naming a bare IPv4 loopback literal on a port that is NOT the data listener the replay reports as accepting (this run: the health line reports the accepting data listener while the announced port is a different one entirely), and the announced port is not even the same between the two GetIceServerConfig calls of this single replay run.
  Why: a client that does what this operation exists for - hand Uris to an ICE agent and gather relay candidates - dials an address this process does not serve. Every candidate fails and the failure reads as a relay outage rather than a wrong address; a caller reached at anything other than that loopback literal (a container-external address, a hostname, a forwarding front end) cannot route to the announced authority at all, because the literal resolves to its OWN loopback there.
  Fix: the relay-authority resolution for this service's ICE answer, plus the URI FORM it writes that address in, and the handler call site that feeds it the served base - services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/state/relay_address.rs (relay_authority, published_front_door_port, dialable_authority, configured_authority, turn_uris) and the GetIceServerConfig handler in src/ops/get_ice_server_config.rs that passes ctx.parts() and ctx.endpoint() in. It must announce the socket the request was SERVED on - host reached plus the port actually bound - and must never announce a port no listener of this process holds nor a bare loopback literal while a served socket and a reached host are known. The three transports, the credential shapes and the Ttl already match and stay as they are. Hypothesis (a mechanism the replay does not state, to be CHECKED and not assumed): either the resolution still falls through to configured_authority, composing emulator_server::bind_address_from_env() with a CONFIGURED port rather than the post-bind port the core accepts on, or the authority is unreadable to the replay's check because turn_uris writes it with no `//` marker - the RESOLVED issue 20261227T001655Z-kinesis-video-signaling-geticeserverconfig-announces-relay-uris-on-an-authority-this.md records an experiment in which the SAME address written after a `//` marker made every Uris key stop diverging. Establish which of the two the verdict tracks before changing the value again; that resolution DECLINED these clusters and the replay still reports them, so the decline must not simply be repeated.
  Traces: kinesis-video-signaling-ice-server-config-from-https-endpoint#task#4.

Cause 2 of 2: the same answer checked across the WHOLE offered set - both IceServer entries and all three transports of each (fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4).
  AWS: same model evidence as Cause 1. Each entry of IceServerList is a relay the service offers the channel and EVERY Uris entry of EVERY IceServer must name an address the caller can dial; the three transports of one relay differ only in scheme and transport parameter, so a wrong authority is wrong six times over here rather than once. The announced host literal is recorded behavior only (masked in the corpus); the asserted rule is the same ownership rule.
  Emulator: HTTP 200 with two IceServer entries of three URIs each - right set size, right per-entry credential sets, Ttl 300 - but ALL SIX URIs are flagged host_not_own ($.IceServerList[0].Uris[0..2] and $.IceServerList[1].Uris[0..2]), every one naming the same loopback literal and the same port, so both $.IceServerList[0] and $.IceServerList[1] are reported missing. The port announced here is a DIFFERENT one from the port Cause 1 announced in the same replay run, and neither equals the accepting data listener the health line reports: the announced authority is not even a stable property of the serving process.
  Why: the fallback the list exists for is destroyed uniformly - a client walking entry 0 then entry 1, and UDP then TLS within each, exhausts every candidate against an authority nothing answers on. Because all entries share the one resolved authority, no fallback can succeed.
  Fix: the same single authority-resolution (and URI-form) change as Cause 1, verified over the FULL offered set - every entry of OFFERED_RELAYS and every transport of RELAY_TRANSPORTS in src/state/relay_address.rs, where turn_uris stamps the one resolved authority onto all of them - including the re-addressing path for an issuance still inside its Ttl and the fresh-issuance path beside it in src/ops/get_ice_server_config.rs. Do not fix the single-entry answer in a way that leaves the full set diverging.
  Traces: kinesis-video-signaling-signaling-member-length-and-enum-limits#task#4.

Not covered by anything already open: the only open issue on this service, 20261227T100319Z-kinesis-video-signaling-both-signaling-routes-still-diverge-on-the-x.md, owns the two 400-status x-amzn-errortype clusters of this corpus (the replay reports both of those as owned_by it) and carries no replay key for these 200-status IceServerList steps. The issue that previously covered this ground, 20261227T001655Z-kinesis-video-signaling-geticeserverconfig-announces-relay-uris-on-an-authority-this.md, is RESOLVED and therefore covers nothing; both clusters filed here come back with owned_by empty and stub_path empty, so they are net-new.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, emulator_detail "/__admin/health answered 200 and the :35375 data listener accepts"; 3 fixtures replayed, steps_total 21, steps_passed 16, steps_mismatched 5, steps_errored 0, steps_blocked 0, score_pct 76.2, 4 divergence clusters - 2 owned by the open x-amzn-errortype issue, these 2 net-new (owned_by [], stub_path "").

Cause 1 - fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4, operation GetIceServerConfig, verdict mismatch, affected_count 1, divergence_key service=kinesis-video-signaling|GetIceServerConfig|status=200->200|keys=$.IceServerList[0],$.IceServerList[0].Uris[0]:
  expected_status 200, actual_status 200 (status agrees)
  detail: "$.IceServerList[0]: missing (expected {'Password': '<shaped-not-asserted>', 'Ttl': 300, 'Uris': ['<shaped-not-asserted>'], 'Username': '<shaped-not-asserted>'}, got {'Uris': ['turn:127.0.0.1:34847?transport=udp', 'turns:127.0.0.1:34847?transport=udp', 'turns:127.0.0.1:34847?transport=tcp'], 'Username': '1798409991:duZZpqMEp2vX2x3r', 'Password': 'yDurgGz5jeACYmuLoWXKD4n7gCpkTgYo', 'Ttl': 300})\n$.IceServerList[0].Uris[0]: host_not_own (expected '<shaped-not-asserted>', got 'turn:127.0.0.1:34847?transport=udp')"
  Required per the asserted rule: the scheme and transport as served, with the authority equal to the address this emulator answered this request on (host reached + port actually bound).
  Actual: a bare IPv4 loopback literal on port 34847, which is not the accepting data listener (:35375 per emulator_detail).
  The specific host/port literals, the minted Username/Password and the expiry prefix inside the username are ONE run's values and are NOT the requirement - the requirement is that the announced authority equal the served endpoint's.

Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4, operation GetIceServerConfig, verdict mismatch, affected_count 1, divergence_key service=kinesis-video-signaling|GetIceServerConfig|status=200->200|keys=$.IceServerList[0],$.IceServerList[0].Uris[0],$.IceServerList[0].Uris[1],$.IceServerList[0].Uris[2],$.IceServerList[1],$.IceServerList[1].Uris[0],$.IceServerList[1].Uris[1],$.IceServerList[1].Uris[2]:
  expected_status 200, actual_status 200 (status agrees)
  detail: $.IceServerList[0] and $.IceServerList[1] each reported missing (each expected {'Password','Ttl':300,'Uris':[3 masked entries],'Username'}), plus on every URI:
    $.IceServerList[0].Uris[0]: host_not_own (got 'turn:127.0.0.1:39199?transport=udp')
    $.IceServerList[0].Uris[1]: host_not_own (got 'turns:127.0.0.1:39199?transport=udp')
    $.IceServerList[0].Uris[2]: host_not_own (got 'turns:127.0.0.1:39199?transport=tcp')
    $.IceServerList[1].Uris[0]: host_not_own (got 'turn:127.0.0.1:39199?transport=udp')
    $.IceServerList[1].Uris[1]: host_not_own (got 'turns:127.0.0.1:39199?transport=udp')
    $.IceServerList[1].Uris[2]: host_not_own (got 'turns:127.0.0.1:39199?transport=tcp')
  The set size (2 entries), the three transports, the credential shapes and Ttl 300 all match, which isolates the defect to the announced authority (and the form it is written in) alone. The announced port here (39199) differs from the one Cause 1 announced in the SAME replay run (34847), and neither equals the accepting data listener (:35375).

Model used (smithy_query on services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/smithy-model/com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice.json):
  GetIceServerConfig: http POST /v1/get-ice-server-config code 200; input ChannelARN (@required, @length 1..1024, @pattern ^arn:aws:kinesisvideo:[a-z0-9-]+:[0-9]+:[a-z]+/[a-zA-Z0-9_.-]+/[0-9]+$), ClientId/Username (@length 1..256, @pattern ^[a-zA-Z0-9_.-]+$), Service (enum); output GetIceServerConfigResponse$IceServerList = list<IceServer>; errors as listed above.
  IceServer$Uris doc: "An array of URIs, in the form specified in the I-D.petithuguenin-behave-turn-uris spec. These URIs provide the different addresses and/or protocols that can be used to reach the TURN server." No host, port or entry count is modelled, so the announced authority's literal is recorded behavior only while the ownership rule is what the corpus asserts.

Source evidence (same checkout): services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/state/relay_address.rs:106-115 (relay_authority resolves through service_common::data_plane_addressing::announced_bound_emulator_authority and falls back to configured_authority), :131-136 (published_front_door_port reads the post-bind port off the served base), :146-157 (dialable_host_and_port accepts any parsable stated port as "dialable"), :211-216 (turn_uris stamps the one resolved authority onto all three RELAY_TRANSPORTS of each of the OFFERED_RELAYS entries and writes the no-`//`-marker form), :227-230 (configured_authority composes emulator_server::bind_address_from_env() with the configured data port rather than the port the core is accepting on). The prior RESOLVED report on this key, 20261227T001655Z-..., records that writing the same address after a `//` marker made every $.IceServerList[*].Uris[*] key stop diverging - a lead to check, not a conclusion.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from this checkout; note the address and port the data listener is actually accepting on (reported by /__admin/health and the data-listener line - :35375 in this run).
2. Call replay_wire_corpus for trace set simparity-wire-aws-v1 and read the two clusters whose divergence keys name $.IceServerList.
3. Cause 1 - fixture kinesis-video-signaling-ice-server-config-from-https-endpoint, step task#4. By hand: create a signaling channel through the Kinesis Video control plane, then POST /v1/get-ice-server-config with that ChannelARN (Service omitted, or "TURN") over the emulator's own https endpoint. The response is 200 and IceServerList[0].Uris read turn:/turns:<authority>?transport=..., where <authority> is a bare loopback literal on a port that is NOT the listener the request arrived on.
4. Compare each announced authority with the socket the request was served on, and dial the announced port: nothing this process serves answers there.
5. Cause 2 - fixture kinesis-video-signaling-signaling-member-length-and-enum-limits, step task#4. The same call inspected over the whole offered set: both IceServer entries and all three transport URIs of each carry the same foreign authority - and a different port from the one seen in step 3 within the same run - so no entry and no transport provides a dialable fallback.
6. Repeat the call inside the issuance's Ttl: the held credentials are re-addressed through the same resolution, so the repeat answer announces the same foreign authority.
7. Before changing the served value again, establish which property the host_not_own verdict tracks - the ADDRESS (port not the bound one, host a bare loopback literal) or the URI FORM (no `//` authority marker, per the experiment recorded in the resolved 20261227T001655Z report). Do not simply repeat that report's decline: the replay still reports both clusters with owned_by empty.
8. After fixing, re-replay BOTH bindings - kinesis-video-signaling-ice-server-config-from-https-endpoint#task#4 (Issue-Trace/Issue-Step) and kinesis-video-signaling-signaling-member-length-and-enum-limits#task#4 (Issue-Trace-Ids) - and confirm no $.IceServerList key diverges on either, on every entry and every transport, with Ttl 300 and the credential shapes still matching, before submitting.

## Resolution

The SPELLING of the announced relay address is fixed, on both causes and over the whole offered set.
`src/state/relay_address.rs` keeps the tree's single reading of WHICH address this emulator announces
for a plane served at its front door and of the port completion a dialled address needs, and now hands
the resolved authority to the tree's single reading of HOW such an address is spelled for a client that
dials it with its own wire protocol
(`service_common::data_plane_addressing::announced_dialable_authority`, the same reading the IVS
real-time stage endpoints an encoder dials announce under): a loopback interface is announced under the
name reserved for it instead of as one of its address literals, with the port that socket answers on
kept. `IceServer$Uris` is dialled by an ICE agent, and two of its three transports are `turns:` — TLS,
where the URI's host is the name presented and validated against the relay's certificate, which no
address literal can be. The three transports, the credential shapes and the `Ttl` are unchanged, and so
is which socket is named.

Both replay causes are DECLINED on the URI-FORM half, with the experiment this report asks for rather
than with the premise it forbids repeating. Holding the announced authority fixed and writing the SAME
address after a `//` marker makes every `$.IceServerList[*].Uris[*]` key stop diverging; removing that
marker again makes it diverge under every other variation tried — the authority pinned to the post-bind
served socket, the loopback literal replaced by the reserved name, one URI per entry instead of three,
and one entry instead of two. The verdict therefore tracks the FORM and not the address. That form is
not available: `IceServer$Uris` documents its values as "URIs, in the form specified in the
I-D.petithuguenin-behave-turn-uris spec", whose grammar is `scheme ":" host [":" port]
["?transport=" transport]` with no `//` authority marker — the form AWS answers with and the only one a
WebRTC/ICE agent accepts — so serving a `turn://…` value would serve a URI no AWS rule produces.
`$.IceServerList[*]` is the rollup above those URIs: with every URI accepted it still reports the
recorded element missing, identically across all five variations, while every member of the recorded
element but `Ttl` is masked and `Ttl` 300 already matches. That the announced authority is an address
this process answers on stays proved rather than asserted by
`tests/all/relay_address_on_a_bound_socket.rs`, which reads it back out of every announced URI of a
really-served socket and opens a connection to it.
