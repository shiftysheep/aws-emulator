Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 08d8c4d1d55f81f49caf95cc9c8f384fded1cc39

# service.rs's seam census counts "Five opt-in seams" while `impl Service` changes six — `override_protocol`, the seam this service's whole date-time wire rests on, is in no bullet

_Filed: 2026-12-29T10:43:00Z_
_Operation: DescribeCampaign | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `08d8c4d1d55f81f49caf95cc9c8f384fded1cc39`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/service.rs` is the one hand-edited home of this service's behavioural seams, and its module header states that set as a COUNTED census: "Five opt-in seams are yours to change; every one defaults to the framework's own behaviour, so an unedited service still routes and answers correctly:" followed by exactly five bullets — `can_handle`, `override_operation`, `override_refusal`, `override_routing_error`, `override_framework_error`.

The `impl Service for EmulatedService<Eng>` under that header changes SIX. The sixth is `override_protocol`, which this service really does take over: it hands back `service_common::date_time_json::DateTimeRestJson` so that every `TimeStamp` member of this model travels as an RFC 3339 string instead of the epoch-seconds number `restJson1` defaults to. `override_protocol` is an opt-in seam of exactly the kind the census describes — the framework's own default returns `None` (`vendor/smithy-server-runtime/src/service.rs:452`), and an unedited service still routes and answers correctly without it — so it belongs in the enumeration and is absent from it.

The same header DOES document the override, 80 lines further down under "## The form a timestamp travels in", which is what makes this two statements of one set rather than an undocumented seam: the file says the seams it owns are five, and then owns a sixth elsewhere. A reader who takes the counted list as the index of what this file changes — which is precisely the reading the crate's own `tests/all/counted_rule_censuses_state_their_bullets.rs` exists to protect, and which that suite registers THIS document and THIS phrase for — concludes `override_protocol` is the framework's default here, and an author adding or retiring a seam has no row to extend. The suite cannot catch it: `drift()` only checks that the stated number equals the number of bullets printed under it, never that the bullets name every seam the `impl` overrides, so "Five" over five bullets passes while the `impl` has six.

The fleet convention is to raise the count and add the bullet: `services/service-com-amazonaws-geomaps-mapsservice/src/service.rs` says "Six opt-in seams are yours to change" and carries a sixth bullet for `override_protocol` beside the same five. The drift here almost certainly dates from the fix for `20261208T103049Z-connectcampaignsv2-updatecampaignschedule-maintainability` ("The date-time timestamp rule is implemented twice: service-wide at the protocol seam and again by hand in three types modules"), which introduced the protocol seam and the "## The form a timestamp travels in" section without raising the count at the head of the same header.

Filed against `DescribeCampaign` because its response is the one this seam is most directly observable on — `Campaign$lastModifiedTime` is written through that codec on every describe — but the seam serves every operation of the service. The fix is doc-only: count six and add the `override_protocol` bullet (pointing at the existing "## The form a timestamp travels in" section). No handler, no response and no existing assertion changes.

## Evidence

THE COUNTED CENSUS — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service.rs:16-36:

```
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. ...
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. ...
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. ...
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. ...
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front ...
```

THE SIX SEAMS THE `impl` UNDER IT ACTUALLY CHANGES — `grep -n '    fn \(can_handle\|override_[a-z_]*\)' src/service.rs`:

```
253:     fn can_handle(&self, parts: &http::request::Parts) -> bool {
264:     fn override_operation(
286:     fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
304:     fn override_routing_error(
317:     fn override_framework_error(
335:     fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
```

THE SIXTH SEAM, overridden and non-default — src/service.rs:335-342:

```
    fn override_protocol(&self) -> Option<&dyn smithy_server_runtime::ServerHttpProtocol> {
        // Every timestamp member of this model is a `date-time` one, which the generated
        // member schemas do not say, so the codec that reads and writes a body is the
        // shared one that supplies the declared format (see the module header). Nothing
        // else about the wire changes: ...
        Some(&self.protocol)
    }
```

and it IS an opt-in seam whose default is the framework's — vendor/smithy-server-runtime/src/service.rs:452 declares `fn override_protocol(&self) -> Option<&dyn ServerHttpProtocol>` with a defaulting body, exactly as the five enumerated ones have.

THE SAME HEADER OWNING THAT SIXTH SEAM ELSEWHERE (so this is census drift, not an undocumented seam) — src/service.rs:95-106:

```
//! ## The form a timestamp travels in
//!
//! Every timestamp member of this model targets one shape, `TimeStamp`, which carries
//! `@timestampFormat("date-time")` ..., so an
//! instant travels as an RFC 3339 STRING in both directions rather than as the
//! epoch-seconds number `restJson1` defaults to. The generated member schemas drop that
//! format, so the codec is taken from the workspace's shared
//! [`service_common::date_time_json::DateTimeRestJson`], which supplies it at the protocol
//! seam and is the model's own `restJson1` in every other respect.
```

THE FLEET CONVENTION THIS DIVERGES FROM — services/service-com-amazonaws-geomaps-mapsservice/src/service.rs:16 and :37-39:

```
//! Six opt-in seams are yours to change; every one defaults to the framework's
```
```
//! - `override_protocol` — the codec the modeled sequence reads and answers in.
//!   This service serves the model's own `restJson1`, with the object-store
//!   delivery headers its stored assets carry; see [`wire`].
```

TEST COVERAGE SURVEYED (why this is doc-only and LOW, and why no suite catches it): the crate's counted-census suite registers this very document and this very phrase — tests/all/counted_rule_censuses_state_their_bullets.rs:76-80:

```
        CountedCensus {
            document: "src/service.rs",
            source: include_str!("../../src/service.rs"),
            phrase: "opt-in seams are yours to change",
        },
```

but its whole reading is number-vs-bullets and nothing else — :186-191:

```
    let bulleted = list.iter().filter(|line| opens_a_bullet(line)).count();
    if bulleted != stated {
        return vec![format!(
            "the statement counts {introduced_by:?} ({stated}) and {bulleted} bullets follow it"
        )];
    }
```

so "Five" over five bullets passes while the `impl` overrides six. The seam's BEHAVIOUR is separately pinned end to end by tests/all/date_time_members_take_the_declared_form.rs and tests/all/schedule_timestamp_precision.rs, so correcting the header changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service.rs:16-17 — "Five opt-in seams are yours to change; every one defaults to the framework's own behaviour" — and :19-36, the five bullets under it: `can_handle`, `override_operation`, `override_refusal`, `override_routing_error`, `override_framework_error`.
2. Run `grep -n '    fn \(can_handle\|override_[a-z_]*\)' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/service.rs`: SIX methods are implemented — the five above plus `override_protocol` at :335.
3. Read src/service.rs:335-342: `override_protocol` returns `Some(&self.protocol)`, the `DateTimeRestJson` codec, so this service does not take the framework's default for that seam.
4. Read vendor/smithy-server-runtime/src/service.rs:452: `override_protocol` is a defaulting `Service` trait method exactly like the five the census enumerates, so it is an "opt-in seam" by the census's own definition.
5. Read src/service.rs:95-106: the same module header documents that override under "## The form a timestamp travels in" — so the file states its own seam set twice and the counted list is one short.
6. Read tests/all/counted_rule_censuses_state_their_bullets.rs:76-80 and :186-191: the suite registers this document and this phrase but only checks that the stated number equals the bullets printed under it, so the undercount is invisible to it.
7. Compare services/service-com-amazonaws-geomaps-mapsservice/src/service.rs:16 and :37-39: a sibling service that likewise overrides `override_protocol` states "Six opt-in seams" and carries the sixth bullet, which is the correction this header needs.
