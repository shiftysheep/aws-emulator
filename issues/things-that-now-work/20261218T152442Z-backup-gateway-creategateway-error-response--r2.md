Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: efc710c70bcfd4fa003b33cc061197eafa83ddb5

# CreateGateway's `## Errors` census states the set it lists is "the errors this SERVICE models for every one of them … and the set `extra_errors` below", then lists one of the two — `InternalServerException`, which the handler 90 lines below constructs, gets no entry in any of this crate's 25 censuses

_Filed: 2026-12-18T15:24:42Z_
_Operation: CreateGateway | Class: error-response_

> _Note: this issue was identified against the code base at commit `efc710c70bcfd4fa003b33cc061197eafa83ddb5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler of this crate carries a generated `## Errors` census in its module doc, and the crate has a rule about what those entries must say: `tests/all/error_census_states_what_the_handler_answers.rs` asserts that an entry for a shape the handler constructs must state what it is answered for, and an entry for a shape no path constructs must state that the operation never answers it.

`create_gateway.rs` opens its census by naming exactly which set it enumerates — "the errors this SERVICE models for every one of them … the set `smithy_query(…)` reports by merging the service-common errors in, and the set `extra_errors` below widens the generated enum with" — and then lists ONE bullet, `ValidationException`. The `extra_errors` attribute 25 lines further down names TWO: `["ValidationException", "InternalServerException"]`, and the handler's very first statement constructs `CreateGatewayErrorModeled::InternalServerException` for a request that reaches an engine holding no state. So the section's own preamble defines a set of two and the section lists one of them; a reader of the contract is told `CreateGateway` has exactly one failure mode, while the handler under it can answer an HTTP 500 shape.

This is not a case of the crate treating a 500 as outside the contract, and not a case of the service-common merge being left implicit: `src/ops/types/shared_types.rs:41-42` says `InternalServerException` is "widened in the same way as [`ValidationException`]" — the shape that DOES get an entry in 24 of the 25 censuses — and three handlers name `InternalServerException` inside their `ValidationException` entry as part of the very set the census enumerates (`put_hypervisor_property_mappings.rs:114-117`, `put_maintenance_start_time.rs:100`, `put_bandwidth_rate_limit_schedule.rs:102`) while still giving it no entry of its own.

The omission is crate-wide and uniform: all 25 handlers construct `<Operation>ErrorModeled::InternalServerException`, and `grep '^//! \* `[A-Za-z]*Exception`' src/ops/*.rs` returns no `InternalServerException` bullet in any of them. The crate's own census test cannot catch it, because it iterates the entries a census HAS (`for entry in error_census(&source)`) and never asks whether a constructed shape is missing an entry altogether — which is exactly how a shape every handler answers can be absent from every contract doc.

## Evidence

The census preamble that defines the set it lists — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/create_gateway.rs:76-92`:
```
//! ## Errors
//!
//! The OPERATION shape declares none, so what this operation answers are the errors this
//! SERVICE models for every one of them — the set
//! `smithy_query(query="operation",operation="CreateGateway")` reports by merging the
//! service-common errors in, and the set `extra_errors` below widens the generated enum
//! with.
//!
//! * `ValidationException` (HTTP 400) — the refusal for an `ActivationKey` that names no
//!   activation this service issued for the region the request was addressed to and has not
//!   yet redeemed, `ErrorCode` [`crate::state::ACTIVATION_KEY_NOT_FOUND`]. …
```
That is the whole list: one bullet.

The `extra_errors` set the preamble points at — `src/ops/create_gateway.rs:112-120`:
```
#[smithy_macros::operation_error(
    "com.amazonaws.backupgateway#CreateGateway",
    extra_errors = ["ValidationException", "InternalServerException"]
)]
#[derive(Debug)]
pub enum CreateGatewayErrorModeled {
    ValidationException(ValidationException),
    InternalServerException(InternalServerException),
}
```

The handler in that same file constructing the shape the census omits — `src/ops/create_gateway.rs:173-178`:
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            CreateGatewayErrorModeled::InternalServerException(InternalServerException {
                error_code: None,
                message: Some("Backup gateway state is unavailable on this engine.".to_string()),
            })
        })?;
```

The crate's own statement that the two shapes are widened alike — `src/ops/types/shared_types.rs:28-48`:
```
/// The service's common `ValidationException` (HTTP 400).
///
/// `smithy_query(query="service_info")` lists it in `common_errors`, so it is declared
/// for EVERY operation even though no operation repeats it in its own `errors` list —
/// which is why each handler widens it in with
/// `#[operation_error(..., extra_errors = ["ValidationException"])]`.
…
/// The service's common `InternalServerException` (HTTP 500). A service-level error,
/// widened in the same way as [`ValidationException`].
```

A sibling census naming the shape as part of the set while giving it no entry — `src/ops/put_hypervisor_property_mappings.rs:112-118`:
```
//! * `ValidationException` (HTTP 400) — the refusal for a hypervisor this store HOLDS that
//!   no gateway is associated with, `ErrorCode` [`crate::state::GATEWAY_OUT_OF_DATE`]. One of the errors
//!   this SERVICE models for every operation, which
//!   `smithy_query(query="operation",operation="PutHypervisorPropertyMappings")` therefore
//!   lists for this one (beside `InternalServerException` and `ThrottlingException`) even
//!   though the operation shape itself does not — hence `extra_errors` below.
```

The model's own merged error set for this operation, for completeness — `smithy_query(query="operation",operation="ImportHypervisorConfiguration")` style output for `AssociateGatewayToServer` shows the same merge: `{"shape": "InternalServerException", "errorKind": "server", "httpError": 500}` is listed for every operation of this service.

The rule the crate states for a census entry, and why this omission slips past it — `tests/all/error_census_states_what_the_handler_answers.rs:6-13`:
```
//! The rule under test: a census entry is the operation's own contract for the shape it
//! names, so it has to state what THAT handler really answers it for — the condition, the
//! status this service answers at and the `ErrorCode` the answer carries — or state that the
//! operation never answers it. The generated line restating the model's documentation is not
//! that statement …
```
and the loop that enforces it, `tests/all/error_census_states_what_the_handler_answers.rs:96-123`, which walks `for entry in error_census(&source)` and checks `text.contains(&format!("Modeled::{shape}"))` per ENTRY — so a constructed shape with no entry at all is never visited. That is the coverage gap: no test reads the censuses for completeness, which is why `InternalServerException` is absent from all 25 of them while `grep -c 'Modeled::InternalServerException' src/ops/*.rs` finds it constructed in all 25.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/create_gateway.rs:76-82` and read what the `## Errors` section says it enumerates: "the errors this SERVICE models for every one of them … and the set `extra_errors` below widens the generated enum with".
2. Read the bullets that follow (`:84-92`): there is exactly one, `ValidationException`.
3. Read `src/ops/create_gateway.rs:112-120`: `extra_errors = ["ValidationException", "InternalServerException"]`, and the enum declares both variants.
4. Read `src/ops/create_gateway.rs:173-178`: the handler's first statement constructs `CreateGatewayErrorModeled::InternalServerException` when `crate::state::service_state` resolves no store — a failure mode the census above does not mention at all.
5. Confirm the crate does not treat the shape as outside the contract: `src/ops/types/shared_types.rs:41-42` says it is "widened in the same way as [`ValidationException`]", and `src/ops/put_hypervisor_property_mappings.rs:114-117` names it as part of the set the census lists.
6. Run `grep -n '^//! \* `[A-Za-z]*Exception`' src/ops/*.rs` — no handler carries an `InternalServerException` bullet — then `grep -ln 'Modeled::InternalServerException' src/ops/*.rs` — all 25 handlers construct it.
7. Confirm the crate's census test cannot see the omission: `tests/all/error_census_states_what_the_handler_answers.rs:99` iterates `for entry in error_census(&source)`, so only shapes that already HAVE an entry are checked.
