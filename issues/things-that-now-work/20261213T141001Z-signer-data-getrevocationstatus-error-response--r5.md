Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: 80704792b5304446fc806b5730a757565192ca3d

# A platformId outside the published character class loses its clause at the control-plane endpoint when another published constraint is violated beside it, so the two endpoints of /revocations refuse one request differently

_Filed: 2026-12-13T14:10:01Z_
_Operation: GetRevocationStatus | Class: error-response_

> _Note: this issue was identified against the code base at commit `80704792b5304446fc806b5730a757565192ca3d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate's handler states that every constraint the route's published contract declares is refused at the SAME point at either endpoint of `GET /revocations`, so one request reads the same whichever endpoint answers it. That holds for each published constraint on its own, and for two constraints the control plane's copy of the model omits (its handler takes both of those in ONE envelope). It does NOT hold when a constraint the control plane's model OMITS is violated together with one its model CARRIES.

Concretely, for `platformId=Not.A.Platform` (outside this model's `@pattern`) sent beside `jobArn=arn:aws:signer:us-e` (19 characters, under this model's `@length(20, 2048)`):

- At this endpoint both constraints are this model's own, so the framework's boundary walk collects both violations and the refusal carries TWO clauses — the `platformId` pattern clause and the `jobArn` length clause — in one envelope.
- At the control plane's endpoint the `platformId` `@pattern` is not in its copy of the model; it is re-implemented INSIDE its handler (`omitted_published_constraint_refusal`, the first statement of `handle`). The `jobArn` `@length` IS in its copy, so the boundary walk refuses that one before any handler of the route runs — and the handler, where the pattern would have been taken, never executes. The refusal therefore carries ONE clause and never mentions `platformId` at all.

So the caller is told about the malformed `platformId` at one endpoint of the route and not at the other, which is exactly what both crates' comments say cannot happen ("one request is refused for the same member at either endpoint of the route"). The cross-endpoint table in this crate's suite has rows for an omitted constraint beside the OTHER omitted constraint and for an omitted constraint beside a rule the handler takes, but no row where an omitted constraint is violated beside a constraint the control plane's model carries — which is why the divergence is unpinned.

## Evidence

This crate's handler states the rule — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:21-28`:
```
//! revoked. Each of them is judged here exactly as the control plane's endpoint judges
//! it, and in the same order, so one request is answered one way at either endpoint of
//! the route. Ahead of every one of them sit the constraints the route's published
//! contract declares — this model's `@pattern` on `platformId`, `@length` on the two
//! ARNs and `@length` on a `certificateHashes` ENTRY, plus the required query
//! parameters — which the framework's boundary walk refuses before this handler runs:
//! the control plane's endpoint takes the ones its own copy of the model omits at that
//! same point, so they preempt the rules below at either endpoint.
```
and again in the handler body — `src/ops/get_revocation_status.rs:253-266`:
```
        // ... is refused by the boundary walk before this
        // handler runs at all, so it preempts each of the rules below ... The control plane's endpoint takes them
        // at that same point — the TWO published constraints its own copy of the model
        // omits, the `platformId` class and the length of an entry, are taken at the top
        // of its handler, where the boundary walk would have taken them — so a request
        // that violates one of them beside a value a rule below judges
        // is refused for the constraint at either endpoint ...
```

The model facts: this model carries BOTH constraints — `smithy_query(query="closure", operation="GetRevocationStatus")` gives `"platformId": {"target": "PlatformId", ... "pattern": "^[a-zA-Z0-9_-]+$"}` and `"jobArn": {"target": "Arn", ... "length": {"min": 20, "max": 2048}}`.

The control plane's copy omits the pattern but carries the ARN length — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:2224-2233`:
```
/// Source: the `@pattern` the model of the signer DATA PLANE — which publishes
/// the contract of that route — declares on `PlatformId` ... This service serves that
/// route (it holds the revocation records that answer it) while its own copy of
/// the operation omits the trait, so the published expression is stated here
```
and `smithy_query(query="operation", operation="GetRevocationStatus", model_path="services/service-com-amazonaws-signer-wallabyservice/smithy-model/com-amazonaws-signer-wallabyservice.json")` shows `"platformId": {"target": "PlatformId", "httpQuery": "platformId", "required": true}` (no pattern) next to `"jobArn": {... "length": {"min": 20, "max": 2048}}`.

The omitted constraint is taken INSIDE the control plane's handler, which the boundary walk preempts — `services/service-com-amazonaws-signer-wallabyservice/src/ops/get_revocation_status.rs:212-235`:
```
        // FIRST, before anything this handler decides: a constraint the ROUTE's
        // published contract declares on a member is refused by the framework's
        // boundary walk, which runs before any handler of that route — so it
        // preempts every rule a handler takes ...
        if let Some(message) = crate::state::omitted_published_constraint_refusal(
            PLATFORM_ID_QUERY,
            &input.platform_id,
            CERTIFICATE_HASHES_QUERY,
            &input.certificate_hashes,
        ) {
            return Err(validation(message));
        }
```
The claim that is falsified by the combination — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:2421-2432`:
```
/// A constraint the ROUTE's published contract declares is refused by the
/// framework's boundary walk before any handler of the route runs, so it preempts
/// every rule a handler takes. The endpoint whose own copy of the model carries
/// the constraint has that walk take it; this endpoint's copy carries neither of
/// these two, so both are taken HERE, at that same point — before anything the
/// handler decides — and one request is refused for the same member at either
/// endpoint of the route.
///
/// Stated as ONE refusal: that walk reports every violation of a request in a
/// single envelope, in the order the model declares the members ...
```

Proof that this endpoint's walk DOES report a `platformId` pattern clause together with another member's clause (so the two-clause envelope above is what this endpoint answers) — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:2596-2608`, a row of `the_published_entry_length_is_refused_alike_at_both_endpoints` (`:2489-2490`):
```
        (
            "an over-long entry beside a platformId outside the published class".to_string(),
            base_instant(),
            unpublished_class,
            vec![far_past_the_ceiling.clone()],
            Some(constraint_envelope(&[
                format!(
                    "Value '{unpublished_class}' at 'platformId' failed to satisfy constraint: \
                     Member must satisfy regular expression pattern: ^[a-zA-Z0-9_-]+$"
                ),
                entry_length_clause(1, &far_past_the_ceiling, &too_long),
            ])),
        ),
```
That row agrees across endpoints only because its second violation is the OTHER omitted constraint, which the control plane's handler states in the same envelope. Test coverage of the carried-constraint combination: none — `a_value_outside_a_modelled_constraint_is_a_validation_error` (`tests/all/revocation_status.rs:1086`) varies ONE parameter per row and asserts only `message.contains("failed to satisfy constraint")` at this endpoint, and `the_platform_rule_takes_its_place_in_the_order_the_model_declares_the_members` (`:2356-2405`) pairs the unpublished platform with ARNs of 68 characters (`let not_an_arn = "a".repeat(68);`), i.e. inside the published `@length`, so no row ever violates a carried constraint beside an omitted one.

## Steps to Reproduce

1. Build a `GET /revocations` request carrying all five required query parameters, with `platformId=Not.A.Platform` (outside this model's `@pattern(^[a-zA-Z0-9_-]+$)`) and `jobArn=arn:aws:signer:us-e` (19 characters, one under this model's `@length(20, 2048)`); the other three parameters well formed (as `params(...)` in `tests/all/revocation_status.rs` builds them).
2. Send it to this service's endpoint (`emulator.get(&request)`): the framework's boundary walk carries both of this model's constraints, so the 400 `ValidationException` message is the two-clause envelope — the `platformId` pattern clause and the `jobArn` length clause.
3. Send the identical request to the control plane's endpoint of the same route (`emulator.get_at_control_plane(&request)`): its model carries the `jobArn` `@length`, so its boundary walk refuses that alone and `handle` — whose FIRST statement is `omitted_published_constraint_refusal` (`services/service-com-amazonaws-signer-wallabyservice/src/ops/get_revocation_status.rs:228`) — never runs, so the message is the one-clause envelope and never names `platformId`.
4. Compare the two messages the way every cross-endpoint row in `tests/all/revocation_status.rs` does (`assert_eq!((other_status, other_code, other_message), (status, code, message))`): they differ, although `src/ops/get_revocation_status.rs:21-28` states that a published constraint is refused at that same point at either endpoint and `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:2421-2427` states that one request is refused for the same member at either endpoint.
