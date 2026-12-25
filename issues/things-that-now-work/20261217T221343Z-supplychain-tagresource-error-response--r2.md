Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.supplychain#GalaxyPublicAPIGateway
Issue-Commit: b18eaf52cd216ca0b2dd14b5820732c4f42570a6

# TagResource words the TagMap @length refusal itself instead of the crate's single constraint envelope, so one modelled bound answers two different sentences

_Filed: 2026-12-17T22:13:43Z_
_Operation: TagResource | Class: error-response_

> _Note: this issue was identified against the code base at commit `b18eaf52cd216ca0b2dd14b5820732c4f42570a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::validation` is this crate's single statement of how a refused input is worded: the module states that it is "the wording for every modelled input constraint of this service: one formatter ... so no operation can word a constraint refusal its own way", and it exposes `one_violation_message` precisely so that a HANDLER enforcing a constraint the boundary walk did not reach states "the same clause and the same envelope as a refusal the walk produced". Every other handler-level constraint of this crate goes through it: the published page-size minimum (`validation::page_size` -> `one_violation_message`) and the held-back resource NAME labels (`instance_authorization::resource_name_refusal` -> `validation::envelope`, "the one envelope every constraint refusal of this service is carried in").

`TagResource` is the one handler that does not. It enforces `MAX_TAGS_PER_RESOURCE`, which `src/state.rs` documents as *the modelled bound* — `TagMap`'s own `@length(min: 0, max: 200)`, the very constraint the boundary walk already refuses for a single over-sized request — and refuses past it with a sentence formatted inline in the handler ("the number of tags on this resource has reached the quota of 200").

The consequence is that ONE modelled constraint answers two unrelated bodies, which is exactly what the validation module says cannot happen: a caller that sends 201 tags in one call gets the counted envelope (`1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200`), while a caller that grows the same resource past the same 200-entry bound across two calls gets the handler's own prose, with no clause, no member path, no count and a different number rendering. A client that parses or asserts on this service's one validation envelope cannot recognise the second refusal as a `tags` constraint failure at all.

Note this is NOT one of the crate's emulator-own quota bounds: those (instances, namespaces, datasets, flows, events) are documented as "the emulator's own bound, not a published AWS value" and answer `ServiceQuotaExceededException`, so they sit outside the validation module by design. The tag cap is documented as the modelled bound and answers `ValidationException` — the class the validation module owns.

## Evidence

The rule, services/service-com-amazonaws-supplychain-galaxypublicapigateway/src/service/validation.rs:7-10:
```
//! model records it. This module is that wording for every modelled input constraint of
//! this service: one formatter, reached by every operation's boundary validation, so no
//! operation can word a constraint refusal its own way.
```
and the seam it provides for exactly this situation, src/service/validation.rs:204-211:
```
/// The message a HANDLER refuses one violation with, when the constraint it enforces is
/// one the model does not express (or understates) and so never reaches the boundary walk.
///
/// The same clause and the same envelope as a refusal the walk produced, so this service
/// states ONE wording for a rejected input whatever established it, and a handler cannot
/// word a constraint its own way. `path` is the member path the violation sits at, as the
/// request spells the member.
pub(crate) fn one_violation_message(path: &str, kind: ViolationKind) -> String {
```

That the tag cap IS the modelled constraint, src/state.rs:1698-1707:
```
/// How many tags one resource of this service carries in this store.
///
/// The number is the modelled bound, not the emulator's own: `TagMap`'s own `@length`
/// (`min: 0, max: 200`) is what the model admits in ONE request, so a resource cannot be
/// made to hold more than the model would let a caller send in a single call. ... it is enforced at that one write site,
/// which refuses past the cap with the `ValidationException` (HTTP 400) `TagResource`
/// declares for an input the service cannot satisfy.
pub const MAX_TAGS_PER_RESOURCE: usize = 200;
```
confirmed by the model: `smithy_query(query="operation", operation="TagResource")` gives `tags` (map<string,string>, len 0..200, required).

The handler breaking the rule, src/ops/tag_resource.rs:227-237:
```
        if tags.len() + grown > crate::state::MAX_TAGS_PER_RESOURCE {
            return Err(TagResourceErrorModeled::ValidationException(
                ValidationException {
                    message: Some(format!(
                        "the number of tags on this resource has reached the quota of {}",
                        crate::state::MAX_TAGS_PER_RESOURCE
                    )),
                },
            )
            .into());
        }
```

The siblings that obey it — src/service/validation.rs:98-110 (the published page-size minimum, another constraint the walk does not reach):
```
pub(crate) fn page_size(max_results: i32) -> Result<usize, String> {
    if max_results < PUBLISHED_MIN_MAX_RESULTS {
        return Err(one_violation_message(
            MAX_RESULTS,
            ViolationKind::MinValue(PUBLISHED_MIN_MAX_RESULTS.to_string()),
        ));
```
and src/service/instance_authorization.rs:232-234 (the held-back name labels):
```
/// counts them the same way ([`super::validation::envelope`], the one envelope every
/// constraint refusal of this service is carried in).
```

Test coverage: the envelope itself is pinned in tests/all/constraint_refusal_wording.rs:216 (`format!("1 validation error detected: {clause}")`) and in tests/all/instance_lifecycle.rs:639, tests/all/data_lake_datasets.rs:908,1772 and tests/all/flow_executions.rs:1078,1192-1195. A grep of tests/ for `quota of|reached the quota|MAX_TAGS` returns NOTHING, so no test pins the handler's inline sentence — the cumulative tag-cap refusal is untested, and nothing pins the divergence this issue reports.

## Steps to Reproduce

1. POST /api/instance and poll GET /api/instance/{instanceId} until `state` is `Active`; note the instance ARN arn:aws:scn:us-east-1:<account>:instance/<instanceId>.
2. POST /api/tags/arn:aws:scn:us-east-1:<account>:instance/<instanceId> with a `tags` map of 201 entries -> 400 ValidationException with the crate's single envelope: "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 200" (the boundary walk, worded by src/service/validation.rs).
3. POST the same path with a `tags` map of exactly 200 entries -> 200, and GET /api/tags/<arn> reports all 200.
4. POST the same path again with a `tags` map of 1 entry whose key the resource does not already carry -> 400 ValidationException, but the body is "the number of tags on this resource has reached the quota of 200" — a second, clause-less, count-less wording for the very same `TagMap` @length(max: 200) bound that step 2 answered in the service's one envelope, contradicting src/service/validation.rs:7-10 and :204-211.
