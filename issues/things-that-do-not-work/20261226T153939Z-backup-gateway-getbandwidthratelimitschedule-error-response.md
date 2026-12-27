Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 51160e809aaef2013d7d2fe12df024efb810de46

# Three gateway handlers still say a record-less GatewayArn is refused "the way every other gateway operation of this service refuses one", the scope GATEWAY_NOT_FOUND's own doc disclaims and TestHypervisorConfiguration contradicts

_Filed: 2026-12-26T15:39:39Z_
_Operation: GetBandwidthRateLimitSchedule | Class: error-response_

> _Note: this issue was identified against the code base at commit `51160e809aaef2013d7d2fe12df024efb810de46`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate keeps the missing-gateway refusal in ONE place (`crate::state::GATEWAY_NOT_FOUND` / `crate::state::MissingResource::Gateway`), and that one place carries an explicit CARVE-OUT: the refusal is the answer of the operations that ACT ON the gateway, not of every member that carries a gateway ARN. `TestHypervisorConfiguration` is the carved-out operation — it resolves a `GatewayArn` against the gateway map and answers a record-less one with `ValidationException` / `ErrorCode` `InvalidParameter`, never with `GatewayNotFound`.

Three gateway handlers still state the UNQUALIFIED total claim that the store disclaims. `get_bandwidth_rate_limit_schedule` says a gateway that is absent is "refused the way every other gateway operation of this service refuses one"; `put_bandwidth_rate_limit_schedule` says the same twice — once in its `@op` module doc, the headline description of the operation, and once in the handler body; and `put_maintenance_start_time`'s `## Errors` census says the refusal is "the same answer — status, `ErrorCode` and sentence alike — every other gateway operation of this service gives". `TestHypervisorConfiguration` is a gateway operation of this service by the crate's own reckoning (it carries a required `GatewayArn`, resolves it through the shared `resolve_resource_arn` with `&[MintedResource::Gateway]`, and looks the record up in the gateway map), and it refuses a record-less gateway ARN a different way on purpose — so the three sentences above are false of this crate as it stands.

Nothing about the wire behaviour is wrong: the two bandwidth operations and the maintenance put all answer `GatewayNotFound` correctly, and the connection test answers `InvalidParameter` correctly, which `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs` pins on both sides. What is wrong is that a per-operation census/comment is the contract a maintainer reads for "which refusal must an operation that resolves a gateway answer?", and these copies survived the correction already applied to the single source they point at (`GATEWAY_NOT_FOUND`'s own doc now carries the carve-out). The crate therefore states one refusal's scope two incompatible ways, and the same defect was already corrected once for the HYPERVISOR arm of the same enum. The fix is to qualify the three sentences the way `GATEWAY_NOT_FOUND`'s doc does (the gateway is the resource the call ACTS ON), leaving every response and every existing test unchanged.

## Evidence

The single source, already carrying the carve-out — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:360-371`:
```
/// Read like [`HYPERVISOR_NOT_FOUND`]: it is `ResourceNotFoundException$ErrorCode` — "a
/// description of which resource wasn't found" — for every operation of this service that
/// resolves a gateway ARN in order to READ, WRITE or act on the gateway it names, the one
/// whose model declares that shape nowhere included, so one condition is named one way and
/// answered in one shape.
///
/// An operation that resolves such an ARN as one PARAMETER of something the caller asked
/// this service to judge, rather than as the resource the call is about, refuses the whole
/// request instead ([`invalid_request_parameters`], stated at [`INVALID_PARAMETER`]) — so
/// this is the answer of the operations that act on the gateway, not of every member that
/// carries a gateway ARN.
pub const GATEWAY_NOT_FOUND: &str = "GatewayNotFound";
```

Surviving total claim #1 — `src/ops/get_bandwidth_rate_limit_schedule.rs:200-204`:
```
        // `GatewayArn`'s length and pattern are refused by the boundary validator before
        // `handle` runs, so reaching here means the ARN is well formed; whether it names a
        // gateway is a fact of the STORE. A gateway that was never created, or one already
        // deleted, is simply absent — refused the way every other gateway operation of
        // this service refuses one.
```

Surviving total claim #2, in an `@op` module doc — `src/ops/put_bandwidth_rate_limit_schedule.rs:3-7`:
```
//! @op PutBandwidthRateLimitSchedule
//! SETS the bandwidth rate-limit schedule PERSISTED on the gateway its `GatewayArn` names
//! ([`crate::state::StoredGateway::bandwidth_rate_limit_intervals`]), and refuses an ARN
//! the store holds no gateway under the way every other gateway operation of this service
//! refuses one.
```
and restated in its handler — same file `:265-269`:
```
        // One guard spans the lookup and the write, so the record resolved is the record
        // the schedule is written to. What is left is a fact of the STORE: whether that ARN
        // names a gateway. One that was never created, or one already deleted, is simply
        // absent — refused the way every other gateway operation of this service refuses
        // one, with nothing written.
```

Surviving total claim #3 — `src/ops/put_maintenance_start_time.rs:90-95`:
```
//!   [`crate::state::GATEWAY_NOT_FOUND_MESSAGE`], which carries no part of the request:
//!   all three parts of it are read off [`crate::state::MissingResource`], the one place
//!   this service chooses how it refuses an ARN it holds no record under, so this is the
//!   same answer — status, `ErrorCode` and sentence alike — every other gateway operation
//!   of this service gives (`get_gateway`, `delete_gateway`,
//!   `update_gateway_information`).
```

The gateway operation that falsifies all three — `src/ops/test_hypervisor_configuration.rs:37-44`:
```
//! The two lookups are refused in two different ways, because they are two different
//! conditions: a `GatewayArn` naming no gateway makes the configuration under test an
//! invalid REQUEST (`ValidationException` with [`crate::state::INVALID_PARAMETER`],
//! composed by [`crate::state::invalid_request_parameters`]), while a `Host` no record of
//! this service names is the missing HYPERVISOR this service
//! refuses one way everywhere ([`crate::state::MissingResource::Hypervisor`]);
```
its own `## Errors` census — same file `:126-130`:
```
//!   resource type is not a gateway — and with `ErrorCode`
//!   [`crate::state::INVALID_PARAMETER`] for a CONFIGURATION this service will not act on:
//!   a `GatewayArn` of this region naming no gateway, and credentials none of the
//!   configurations this endpoint holds for the `Host` accepts
//!   ([`crate::state::invalid_request_parameters`]).
```
and the handler really does resolve the gateway ARN against the gateway map before answering that way — same file `:234-239` and `:273-277`:
```
        crate::state::resolve_resource_arn(
            &input.gateway_arn,
            &[crate::state::MintedResource::Gateway],
            ctx.parts(),
            TestHypervisorConfigurationErrorModeled::ValidationException,
        )?;
```
```
        if store.gateway(&input.gateway_arn).is_none() {
            return Err(crate::state::invalid_request_parameters(
                TestHypervisorConfigurationErrorModeled::ValidationException,
            ));
        }
```

Test coverage, which pins the BEHAVIOUR on both sides (so the fix is doc-only and changes no response and no test) — `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs:7-22`:
```
//! * Where the ARN names the resource the call reads, writes or acts on, the gateway is a
//!   resource the operation looked for and missed: the modelled `ResourceNotFoundException`
//!   at HTTP 400 with `ErrorCode` `GatewayNotFound` ...
//! * Where the ARN is one PARAMETER of something the caller asked this service to judge —
//!   `TestHypervisorConfiguration`, whose whole request is the configuration under test —
//!   the ARN resolving to nothing makes the REQUEST one this service will not act on: the
//!   common `ValidationException` at HTTP 400 with `ErrorCode` `InvalidParameter` ...
//!
//! So the two answers are never swapped: no operation that acts on the gateway re-tells a
//! missing resource as an invalid parameter, and the connection test is not routed through
//! the missing-gateway refusal the rest of the service gives.
```
`tests/all/error_census_states_what_the_handler_answers.rs:104-108` only checks that each census ENTRY says whether its OWN handler constructs the shape, so a cross-operation scope claim inside an entry is unchecked — which is why these three copies survived.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/state.rs:360-371` and read the carve-out on `GATEWAY_NOT_FOUND`: the code is "the answer of the operations that act on the gateway, not of every member that carries a gateway ARN", because an operation that resolves such an ARN as one PARAMETER refuses the whole request through `invalid_request_parameters` instead.
2. Open `src/ops/get_bandwidth_rate_limit_schedule.rs:200-204` and read the unqualified claim: an absent gateway is "refused the way every other gateway operation of this service refuses one".
3. Open `src/ops/put_bandwidth_rate_limit_schedule.rs:3-7` (the `@op` module doc) and `:265-269` and read the same unqualified claim twice.
4. Open `src/ops/put_maintenance_start_time.rs:90-95` and read "the same answer — status, `ErrorCode` and sentence alike — every other gateway operation of this service gives".
5. Open `src/ops/test_hypervisor_configuration.rs:37-44` and `:126-130`: that operation answers a `GatewayArn` of this region naming no gateway with `ValidationException` / `InvalidParameter`, not with `GatewayNotFound`.
6. Confirm it is a gateway operation that really resolves the gateway ARN: `src/ops/test_hypervisor_configuration.rs:234-239` (`resolve_resource_arn(.., &[MintedResource::Gateway], ..)`) and `:273-277` (`store.gateway(&input.gateway_arn).is_none()`).
7. Run `grep -rn 'MissingResource::Gateway' src/ops/test_hypervisor_configuration.rs` — no match, so the arm the three sentences claim every gateway operation answers is never constructed there.
8. Read `tests/all/gateway_arn_refusal_depends_on_what_it_names.rs:7-22`: the suite pins both answers and states outright that "the connection test is not routed through the missing-gateway refusal the rest of the service gives" — so the three sentences, not the behaviour, are what is wrong.
