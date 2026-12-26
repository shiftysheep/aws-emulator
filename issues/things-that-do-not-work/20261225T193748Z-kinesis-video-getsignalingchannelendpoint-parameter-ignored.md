Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Finder-Service: com.amazonaws.kinesisvideo#KinesisVideo_20170930
Issue-Commit: 24fc04484b4b0039196a1e4564d62749fac65a43

# GetSignalingChannelEndpoint requires Role and then discards it: every announced endpoint is built from the protocol alone

_Filed: 2026-12-25T19:37:48Z_
_Operation: GetSignalingChannelEndpoint | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `24fc04484b4b0039196a1e4564d62749fac65a43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`GetSignalingChannelEndpoint` refuses a request whose `SingleMasterChannelEndpointConfiguration` carries no `Role`, and the comment that justifies the refusal states the rule the handler is supposed to be applying: "the endpoint a protocol resolves to is the one for the caller's role, so the role cannot be inferred from the protocol". The crate's own test suite restates the same rule in a test doc ("the `Role` refusal names the protocol the request asked for as well, since the endpoint a protocol resolves to is the one for the caller's role").

The code under that comment breaks it. After the presence check at `src/ops/get_signaling_channel_endpoint.rs:271`, `configuration.role` is never read again. The endpoint loop builds each `ResourceEndpointListItem` from the PROTOCOL alone: `format!("{}://{authority}", scheme_of(&protocol))` for `HTTPS`/`WEBRTC`, and the signaling crate's `ensure_wss_endpoint(&*self.engine)` — which takes neither the role nor the channel — for `WSS`; `scheme_of` switches on the protocol only. A `MASTER` request and a `VIEWER` request on the same channel for the same protocol therefore receive byte-identical `ResourceEndpointList` entries, and nothing of `Role` is stored anywhere either (`SignalingChannel` in `src/state.rs:1005-1039` carries no role field).

So a documented, deserialized input member (`src/ops/types/get_signaling_channel_endpoint_types.rs:25`) is validated for presence and then dropped: it influences neither the response nor the store, while both the handler's own comment and the suite's own test doc assert that the endpoint resolved for a protocol is the one for the caller's role. Either the role is part of what the answer is computed from, as both texts say, or the two texts describe a rule this crate does not implement.

## Evidence

THE RULE THE CRATE STATES — `src/ops/get_signaling_channel_endpoint.rs:271-277`:
```
        if configuration.role.is_none() {
            // "Role … is used to determine messaging permissions in this SINGLE_MASTER
            // signaling channel": the endpoint a protocol resolves to is the one for the
            // caller's role, so the role cannot be inferred from the protocol. The
            // refusal names the addressed channel's own type and the protocol the request
            // asked for, both read off the state and the request rather than fixed here.
            let protocol = protocols.first().map(String::as_str).unwrap_or_default();
```

THE SAME RULE IN THE SUITE'S OWN DOC — `tests/all/signaling_channel_lifecycle.rs:2427-2431`:
```
/// RULE: an endpoint request that leaves a member the resolution needs unnamed is refused
/// with `InvalidArgumentException` naming that member and the TYPE of the channel it
/// addresses, read off the stored record — and the `Role` refusal names the protocol the
/// request asked for as well, since the endpoint a protocol resolves to is the one for
/// the caller's role.
```

THE CODE THAT BREAKS IT — `src/ops/get_signaling_channel_endpoint.rs:364-400`, which reads only `requested` (the protocol set) and `authority`:
```
        let mut endpoints = Vec::with_capacity(requested.len());
        for protocol in requested {
            let resource_endpoint = if protocol == PROTOCOL_WSS {
                let Some(announced) = ::service_com_amazonaws_kinesisvideosignaling_awsacuitysignalingservice::state::ensure_wss_endpoint(
                    &*self.engine,
                )
                .await
                else { … };
                announced
            } else {
                format!("{}://{authority}", scheme_of(&protocol))
            };
            endpoints.push(ResourceEndpointListItem {
                resource_endpoint: Some(resource_endpoint),
                protocol: Some(protocol),
            });
        }
```
and `src/ops/get_signaling_channel_endpoint.rs:444-449`:
```
fn scheme_of(protocol: &str) -> &'static str {
    match protocol {
        "WSS" => "wss",
        _ => "https",
    }
}
```

THE MEMBER IS DESERIALIZED AND THEN UNUSED — `src/ops/types/get_signaling_channel_endpoint_types.rs:25`:
```
    pub role: Option<String>,
```
`grep -n '\brole\b' src/` in this crate returns only `get_signaling_channel_endpoint.rs:271` (the presence check) and that types declaration — no other read, and no write of a role anywhere in `src/state.rs`.

MODEL CORROBORATION — `smithy_query(query="doc", shape="GetSignalingChannelEndpoint")`, repeated verbatim in the handler header at `src/ops/get_signaling_channel_endpoint.rs:65-68`:
  "Role determines the messaging permissions. A MASTER role results in this API generating an endpoint that a client can use to communicate with any of the viewers on the channel. A VIEWER role results in this API generating an endpoint that a client can use to communicate only with a MASTER."

TEST COVERAGE: no test pins the endpoint VALUE against the role. `tests/all/signaling_channel_lifecycle.rs:1097-1128` varies `Role` between `MASTER` and `VIEWER` on the same protocols and asserts only the protocol name and the URI SCHEME of each entry (`vec![("WSS", "wss")]`, `vec![("HTTPS", "https")]`), and `tests/all/signaling_channel_lifecycle.rs:3011-3039` says outright that its role column is varied "because the rule is about the channel's status and about nothing in the request". The only assertions that read `Role` at all are the missing-member refusals at `tests/all/signaling_channel_lifecycle.rs:2464-2494`. No comment in the crate states a reason for the role being discarded.

## Steps to Reproduce

1. POST /createSignalingChannel with {"ChannelName":"cam"} and note the ChannelARN; poll /describeSignalingChannel until ChannelInfo.ChannelStatus is ACTIVE.
2. POST /getSignalingChannelEndpoint with {"ChannelARN":"<arn>","SingleMasterChannelEndpointConfiguration":{"Protocols":["WSS","HTTPS"],"Role":"MASTER"}} and record the ResourceEndpointList.
3. Repeat the identical request with "Role":"VIEWER". The two ResourceEndpointList bodies are byte-identical — the role made no difference to the announced endpoints.
4. Read src/ops/get_signaling_channel_endpoint.rs:271-277: the handler refuses a request that omits Role on the stated ground that "the endpoint a protocol resolves to is the one for the caller's role".
5. Read src/ops/get_signaling_channel_endpoint.rs:364-400 and :444-449: the endpoint value is computed from `protocol` and `authority` only (and, for WSS, from `ensure_wss_endpoint(&*self.engine)`, which takes neither role nor channel). `configuration.role` is not referenced.
6. grep -n '\brole\b' services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src — the only hits are the presence check and the input-type field declaration; the member is never stored and never read again.
