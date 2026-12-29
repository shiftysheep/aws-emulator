Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: f5e54ec7c514f35696fd3d605b11145f854dad78

# DisassociateGatewayFromServer's error census claims this service states a status of its own for "the two below", but only one of the two is status-overridden — the ValidationException answers the 400 its own shape declares

_Filed: 2026-12-29T09:24:53Z_
_Operation: DisassociateGatewayFromServer | Class: error-response_

> _Note: this issue was identified against the code base at commit `f5e54ec7c514f35696fd3d605b11145f854dad78`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The `## Errors` census of `DisassociateGatewayFromServer` contrasts its `ConflictException` (answered at the 409 the shape's `@httpError` declares) with the entries that follow it, saying "this service states no status of its own for the condition, as it does for the two below". There are exactly two bullets below it: `ResourceNotFoundException` and `ValidationException`. Only the FIRST of those is answered at a status this service states of its own (HTTP 400 instead of the shape's 404, through `MissingResource::refusal` -> `Scaffolded::modeled_with_status`). The `ValidationException` this operation answers for an out-of-scope `GatewayArn` is composed by `resolve_resource_arn`, which returns a plain `Scaffolded::Modeled` and therefore answers at exactly the 400 that shape's own `@httpError` declares — the same case the `ConflictException` bullet is contrasting itself against.

The sibling operation that resolves the same conditions words the identical contrast correctly and in the singular: `AssociateGatewayToServer`'s `ConflictException` bullet says "as it does for the missing resource below", naming the one entry that really is status-overridden, even though it too has two bullets below it. So this crate states one rule — which conditions of this service answer at a status their modelled shape does not declare — two incompatible ways in two sibling handlers, and the Disassociate copy is the false one.

Nothing about the wire behaviour is wrong: the crate's own suite pins that `DisassociateGatewayFromServer`'s `InvalidResourceARN` refusal is NOT status-overridden. What is wrong is the per-operation census a maintainer reads to learn which refusals of this operation carry a service-stated status; it names one entry too many. The fix is to word the clause the way the sibling does ("as it does for the missing resource below"), leaving every response and every existing test unchanged.

## Evidence

The false census clause — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/disassociate_gateway_from_server.rs:68-80`:
```
//! * `ConflictException` (HTTP 409) — answered for a gateway that is associated with NO
//!   server, so there is no server this operation names, with `ErrorCode`
//!   [`crate::state::GATEWAY_NOT_ASSOCIATED`]. Answered at the 409 the shape's own
//!   `@httpError` declares: this service states no status of its own for the condition, as
//!   it does for the two below.
//! * `ResourceNotFoundException` (HTTP 400, not the 404 the shape declares) — answered for a
//!   `GatewayArn` this store holds no gateway under, with `ErrorCode`
//!   [`crate::state::GATEWAY_NOT_FOUND`]; the status and the sentence are the one answer
//!   [`crate::state::MissingResource`] states for a resource this service holds no record of.
//! * `ValidationException` (HTTP 400) — the service-common validation refusal, answered for
//!   a `GatewayArn` that identifies no gateway of this endpoint at all: one whose region
//!   segment is not this endpoint's, or whose resource type is not a gateway. `ErrorCode`
//!   [`crate::state::INVALID_RESOURCE_ARN`].
```

The sibling that words the same contrast in the singular — `src/ops/associate_gateway_to_server.rs:84-90`:
```
//! * `ConflictException` (HTTP 409) — answered for a gateway already associated with a
//!   DIFFERENT server, ...
//!   Answered at the 409 the shape's own `@httpError` declares: this service
//!   states no status of its own for the condition, as it does for the missing resource
//!   below.
```

The code: the ValidationException of an out-of-scope ARN is NOT status-overridden — `src/state.rs:4303-4308`:
```
    let refusal = |message: &str| {
        crate::scaffolded::Scaffolded::Modeled(into_modeled(ValidationException {
            error_code: Some(INVALID_RESOURCE_ARN.to_string()),
            message: Some(message.to_string()),
        }))
    };
```
where `Scaffolded::Modeled` keeps the model's status (`src/scaffolded.rs:310-311`: `Self::Modeled(e) => e.http_status(),`), while the missing-resource refusal really is overridden — `src/state.rs:4010-4012` and `:4029-4035`:
```
    pub fn status(self) -> u16 {
        400
    }
```
```
        crate::scaffolded::Scaffolded::modeled_with_status(
            into_modeled(ResourceNotFoundException { ... }),
            self.status(),
        )
```

The crate's own suite pins the behaviour (so the fix is doc-only) — `tests/all/refusal_status_follows_the_modelled_shape.rs:170-178`:
```
        Row {
            case: "a GatewayArn spelling a hypervisor resource",
            operation: "DisassociateGatewayFromServer",
            body: json!({ "GatewayArn": unserved.clone() }),
            shape: "ValidationException",
            error_code: INVALID_RESOURCE_ARN,
            modelled_status: MODELLED_VALIDATION_STATUS,
            service_states_the_status: false,
        },
```
and `tests/all/refusal_status_follows_the_modelled_shape.rs:65-71`, whose closed set of service-stated codes does not contain `INVALID_RESOURCE_ARN`:
```
const EVERY_SERVICE_STATED_CODE: [&str; 5] = [
    GATEWAY_NOT_FOUND,
    HYPERVISOR_NOT_FOUND,
    VIRTUAL_MACHINE_NOT_FOUND,
    MAPPINGS_NOT_FOUND,
    MAPPINGS_NOT_CONFIGURED,
];
```

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/disassociate_gateway_from_server.rs:68-72` and read the `ConflictException` bullet's trailing clause: "this service states no status of its own for the condition, as it does for the two below".
2. Count the bullets below it in the same census (`:73-80`): `ResourceNotFoundException` and `ValidationException` — two.
3. Read the `ValidationException` bullet at `:77-80`: it states HTTP 400, which is the status that shape's own `@httpError` declares, i.e. not a status this service states of its own.
4. Confirm in the code: `src/state.rs:4303-4308` composes that refusal with `Scaffolded::Modeled`, and `src/scaffolded.rs:310-311` shows `Modeled` takes the model's status, whereas `src/state.rs:4029-4035` composes the missing-resource refusal with `modeled_with_status(.., 400)`.
5. Compare with the sibling wording at `src/ops/associate_gateway_to_server.rs:88-90`, which names only "the missing resource below" despite also having two bullets below it.
6. Read `tests/all/refusal_status_follows_the_modelled_shape.rs:170-178` and `:65-71`: the suite asserts `DisassociateGatewayFromServer`'s `InvalidResourceARN` refusal is answered at its shape's own status and that only five codes are answered at a service-stated status — so the census sentence, not the behaviour, is what is wrong.
