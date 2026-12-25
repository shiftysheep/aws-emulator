Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: c2e5adcf129f973f0be75c750ed9ee92a53024fa

# A request that omits a required query parameter is never checked against the modelled constraints of the parameters it DID supply, so a violated @length/@pattern goes unreported at this endpoint only

_Filed: 2026-12-24T08:43:55Z_
_Operation: GetRevocationStatus | Class: validation_

> _Note: this issue was identified against the code base at commit `c2e5adcf129f973f0be75c750ed9ee92a53024fa`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

At this endpoint a `GET /revocations` that leaves out any of the five `@required` `@httpQuery` members never reaches the framework's boundary walk at all: the route lookup withholds the only route this model binds, the request is claimed anyway, and `Service::override_routing_error` builds the whole refusal from the names the query string did NOT carry. The values the request DID carry are never examined, so a value that breaks a constraint this model declares — `@length(20, 2048)` on `profileVersionArn`/`jobArn`, `@pattern(^[a-zA-Z0-9_-]+$)` on `platformId`, `@length(1, 2048)` on a `certificateHashes` entry — is silently unjudged whenever another required parameter is absent beside it.

Two statements in this crate say that cannot happen:

1. The handler's own header states that the published constraints of this route — naming `@length` on the two ARNs and `@pattern` on `platformId` — are "refused by the framework's boundary walk before this handler runs", listing them together with "the required query parameters" as one set that preempts everything else. On the request above no walk runs at all, so the ARN-length clause the model declares is never stated.
2. `missing_required_query_parameters` states the reason a present-but-invalid value is not its business: "the route then matches and the boundary validator refuses the value itself". That premise is false in exactly the case this function handles — when a required NAME is absent the route does NOT match, and nothing else ever looks at the value.

The consequence is also a cross-endpoint divergence of the one route, the thing the handler's header says is impossible ("one request is answered one way at either endpoint of the route"): the control plane's endpoint of `/revocations` does not answer such a request from a routing seam at all. Its `override_operation` catches the failed route lookup, resolves the operation through a probe that supplies the absent parameters, and then serves the ORIGINAL request through the operation — so its boundary walk sees both the absent member and the out-of-bound value and reports both clauses in one envelope, while this endpoint reports only the absent member.

No test pins the combination: the suite's missing-parameter table drops one parameter from an otherwise VALID request (and never asks the control plane the same question), and the modelled-constraint table always supplies all five parameters.

## Evidence

The handler states that this route's published constraints are taken by the boundary walk for every request on the route, and that one request reads the same at either endpoint — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:21-28`:
```
//! revoked. Each of them is judged here exactly as the control plane's endpoint judges
//! it, and in the same order, so one request is answered one way at either endpoint of
//! the route. Ahead of every one of them sit the constraints the route's published
//! contract declares — this model's `@pattern` on `platformId`, `@length` on the two
//! ARNs and `@length` on a `certificateHashes` ENTRY, plus the required query
//! parameters — which the framework's boundary walk refuses before this handler runs:
```

The model declares those constraints — `smithy_query(query="closure", operation="GetRevocationStatus")`: `"jobArn": {"target": "Arn", "httpQuery": "jobArn", "required": true, "length": {"min": 20, "max": 2048}}` and `"platformId": {... "pattern": "^[a-zA-Z0-9_-]+$"}`.

But a request missing a required parameter is answered by the routing seam, before any walk — `services/service-com-amazonaws-signerdata-signerdataplane/src/service.rs:160-166`:
```
        // The route's QUERY bindings are deliberately NOT part of the claim. The
        // framework's route LOOKUP withholds this route from a request that left one of
        // the operation's five `@required` `@httpQuery` members out, yet such a request
        // addresses exactly the method and path this model publishes: it is a
        // GetRevocationStatus missing a required parameter, so it is claimed here and
        // refused for that member ([`Self::override_routing_error`]) rather than told that
        // this endpoint does not serve `/revocations`.
```
and the refusal is built from the ABSENT NAMES alone — `src/service.rs:252-261`:
```
        let missing = missing_required_query_parameters(req)?;
        let violations: Vec<Violation> = missing
            .into_iter()
            .map(|member| Violation {
                path: member.to_string(),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            })
            .collect();
```

The premise that is false in that case — `src/service.rs:462-464`:
```
/// which parameters a request supplied. A present-but-invalid value is not this
/// function's business: the route then matches and the boundary validator refuses the
/// value itself.
```
(`missing_required_query_parameters` itself only reads NAMES: `src/service.rs:484-492`, `.map(|pair| pair.split_once('=').map_or(pair, |(name, _)| name))` then `required_query_parameters().filter(|required| !supplied.contains(required))`.)

The other endpoint of the same route answers such a request through the OPERATION, so its walk sees every violation — `services/service-com-amazonaws-signer-wallabyservice/src/service.rs:931-943`:
```
            // The request named no operation. One class of such request addresses an
            // operation this service serves: see
            // [`EmulatedService::operation_addressed_without_a_required_parameter`].
            Err(_) => {
                let operation = self.operation_addressed_without_a_required_parameter(req)?;
                // Served through the same wrappers: the request this names an operation
                // for leaves a `@required` member out, so the walk refuses it before the
                // handler — and that refusal is one whose clause the restoring layer owns,
                // just as it owns every other refusal of this service.
                self.served
                    .get(operation)
```
with the probe that only resolves the KEY (the original request, missing its parameter, is what is served) — `services/service-com-amazonaws-signer-wallabyservice/src/service.rs:879-883`:
```
        OPERATION_INPUTS.iter().find_map(|(operation, input)| {
            let probe = with_query_parameters_supplied(req, input)?;
            let resolved = self.entry.protocol().routing_key(&probe).ok()?;
            (resolved == *operation).then_some(*operation)
        })
```

Test coverage of the combination: none. `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:1028-1035` drops ONE parameter from a request whose other four values are well formed (`let partial: Vec<(&str, String)> = complete.iter().filter(|(name, _)| *name != omitted)`), and asserts only `message.contains(omitted)` at this endpoint — it never calls `get_at_control_plane`. `a_value_outside_a_modelled_constraint_is_a_validation_error` (`tests/all/revocation_status.rs:1086`) varies ONE value per row with all five parameters supplied, so no row ever omits a parameter beside an out-of-bound value.

## Steps to Reproduce

1. Build the complete five-parameter query the suite builds (`params(base_instant(), PLATFORM, &profile_version_arn(..), &job_arn(..), &[hash])` in `tests/all/revocation_status.rs`) and confirm it answers 200.
2. Drop the `platformId` pair from it AND replace the `jobArn` value with `arn:aws:signer:us-e` (19 characters, one under the model's `@length(min: 20)` — the same value `tests/all/revocation_status.rs:1103` uses to exercise that bound).
3. Send it to this endpoint (`emulator.get(&request)`): the route lookup fails for the absent `platformId`, so `Service::override_routing_error` (`src/service.rs:252-261`) synthesizes a single `MissingRequiredMember` violation and the 400 message names `platformId` only — the `jobArn` length violation the model declares is never detected, although `src/ops/get_revocation_status.rs:23-26` says that constraint is refused by the boundary walk before the handler runs.
4. Send the identical request to the control plane's endpoint of the same route (`emulator.get_at_control_plane(&request)`): `override_operation`'s `Err(_)` arm (`services/service-com-amazonaws-signer-wallabyservice/src/service.rs:934-942`) resolves the operation from a probe and serves the ORIGINAL request, so the boundary walk collects both the absent-member violation and the `jobArn` length violation and the refusal states both clauses.
5. Compare the two messages: one request is refused for two members at one endpoint of the route and for one member at the other, contradicting `src/ops/get_revocation_status.rs:21-23` ("one request is answered one way at either endpoint of the route") and the stated reason in `src/service.rs:462-464`.
