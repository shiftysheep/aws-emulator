Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.freetier#AWSFreeTierService
Issue-Commit: f753cdd385812d919309601a3df8950f06f0d451

# service.rs's seam census misstates the answer this awsJson service gives a request naming no modelled operation (404) against the 501 NotImplemented its own suite pins, and miscounts the seams it enumerates

_Filed: 2026-12-31T14:16:39Z_
_Operation: GetAccountActivity | Class: error-response_

> _Note: this issue was identified against the code base at commit `f753cdd385812d919309601a3df8950f06f0d451`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` is the one file of this crate marked "EDIT THIS FILE. It is emitted once with working defaults and is never regenerated", and its header is the census a later author reads before touching any of the behavioural seams every operation of this service is served through (`StatedPerOperation`, the media-type re-announcement, the refusal wording). Three of that census's statements are contradicted by the crate itself.

1. **What an unroutable request is answered with.** The `override_routing_error` bullet tells the reader that, with the default kept, "the entry renders the protocol-correct default (query -> 400 InvalidAction, awsJson -> 404, …)". This service's model declares exactly one protocol family, `awsJson1_0` (see `announced_media_type.rs:7-8`), so the only branch of that parenthetical that applies here is the awsJson one — and the crate's own wire suite pins the opposite number for exactly that request: a request carrying `X-Amz-Target: AWSFreeTierService.NoSuchOperation` is answered **HTTP 501 with the error code `NotImplemented`**, not 404. Since `override_routing_error` deliberately keeps that rendering "word for word" and only re-announces the media type, the status a client reads for an unroutable request of this service is 501, and the one sentence in the crate that tells an author what that status is names 404.

2. **How many seams the file owns.** The header opens with "Five opt-in seams are yours to change; every one defaults to the framework's own behaviour" and then enumerates **six** bulleted seams (`can_handle`, `override_operation`, `override_refusal`, `override_routing_error`, `override_framework_error`, `override_protocol`), each described with its own default — so the count and the list under it disagree about the surface the file owns.

3. **How many seams the media type is re-announced at.** The header states "the three seams it is applied at are:" and then names **four** of them across its three bullets (`override_protocol`; `override_operation`; `override_routing_error` *and* `override_framework_error`), and the `impl Service` below applies `RESPONSE_MEDIA_TYPE.announce(..)` at all four.

Nothing on the wire changes: the implementations are right and the suite passes. The defect is in the census those implementations are maintained against — it tells the next author that an unroutable request of this service answers 404 when it answers 501, and it miscounts its own seam inventory twice. An author deciding whether to reword the routing error (the very thing that bullet exists to inform) would reason from the wrong status.

## Evidence

The claim about an unroutable request, services/service-com-amazonaws-freetier-awsfreetierservice/src/service.rs:32-36:
```
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …); this service keeps that rendering word for word and re-announces its
//!   media type.
```
the seam that keeps it, src/service.rs:422-433:
```
    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation ... The framework's protocol-correct default for
        // this service's envelope is kept word for word, status, code and body
        // alike; only the media type is re-announced ...
        Some(RESPONSE_MEDIA_TYPE.announce(self.entry.routing_error_response(req)))
    }
```
and the crate's own wire suite pinning what that actually answers — tests/all/refused_request_media_type.rs:239-246:
```
        // ---- a request that never names an operation of this service ----
        Case {
            name: "a target this service models no operation for",
            target: Some("AWSFreeTierService.NoSuchOperation"),
            body: "{}",
            expected_status: 501,
            expected_code: "NotImplemented",
        },
```
asserted status-for-status and code-for-code at tests/all/refused_request_media_type.rs:101-112 (`assert_eq!(status, case.expected_status, ..)` and `assert_eq!(error_code(&payload), case.expected_code, ..)`). The protocol that makes the awsJson branch the applicable one — src/service/announced_media_type.rs:7-8:
```
//! The model declares `aws.protocols#awsJson1_0`
```

The seam count, src/service.rs:16-17 followed by its six bullets at :18, :23, :29, :32, :37, :41:
```
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
...
//! - `can_handle` — which requests this service claims. ...
//! - `override_operation` — serve a request the model's routing key cannot name ...
//! - `override_refusal` — how this service words a request the framework refused ...
//! - `override_routing_error` — how this service words a request that reached it ...
//! - `override_framework_error` — how this service words a transport-level ...
//! - `override_protocol` — the codec this service's own responses are serialized ...
```

The media-type seam count, src/service.rs:58-59 followed by bullets naming four seams at :61, :69, :75-77:
```
//! [`RESPONSE_MEDIA_TYPE`](announced_media_type::RESPONSE_MEDIA_TYPE) is this
//! service's pair, and the three seams it is applied at are:
...
//! - `override_protocol` serves the awsJson `1.1` codec, ...
//! - `override_operation` hands back the shared ...
//! - `override_routing_error` and `override_framework_error` re-announce the other
//!   two framework-rendered responses, keeping their status, code and body word for
//!   word.
```
and the four applications in the `impl Service`: `override_protocol` (src/service.rs:411-420), `override_operation` (:364-388, through `StatedPerOperation`/`media_type`), `override_routing_error` (:433) and `override_framework_error` (:466-474).

Test coverage that must stay unchanged: `tests/all/refused_request_media_type.rs::every_refused_request_is_answered_in_the_services_media_type` (the 501 row above, plus the `no routing key at all` row pinning 400 `SerializationException`) and `src/service.rs`'s own `tests::every_modelled_operation_is_served_with_this_services_refusal_wording` (which re-derives the five-operation surface from the model). Correcting the three sentences changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-freetier-awsfreetierservice/src/service.rs:32-36 — with the default kept, "the entry renders the protocol-correct default (query -> 400 InvalidAction, awsJson -> 404, …)", and this service keeps that rendering "word for word".
2. Confirm the applicable branch: src/service/announced_media_type.rs:7-8 and `smithy_query(query="digest")` both report the model declares `awsJson1_0` as this service's only protocol, so the awsJson branch of that parenthetical is the one a client of this service reads.
3. Read tests/all/refused_request_media_type.rs:239-246: the row for `X-Amz-Target: AWSFreeTierService.NoSuchOperation` expects `expected_status: 501` and `expected_code: "NotImplemented"`, asserted at :101-112 — i.e. an unroutable request of this awsJson service is answered 501 NotImplemented, not 404.
4. Count the bullets under src/service.rs:16 ("Five opt-in seams are yours to change"): six seams are listed at :18, :23, :29, :32, :37 and :41.
5. Count the seams named under src/service.rs:59 ("the three seams it is applied at are:"): four are named across the three bullets at :61, :69 and :75-77, and the `impl Service` applies `RESPONSE_MEDIA_TYPE.announce(..)` at all four (:419 via `override_protocol`, :387 via `override_operation`, :433, :466).
