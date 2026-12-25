Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 370f1f4fa5876032dd691312e3970cab1b5898df

# GetGateway's `## Errors` census states ResourceNotFoundException is answered at HTTP 404, while the one place this crate chooses that status answers 400 — and a sibling handler annotates the very same override and names get_gateway as giving "the same answer — status ... alike"

_Filed: 2026-12-14T23:35:33Z_
_Operation: GetGateway | Class: error-response_

> _Note: this issue was identified against the code base at commit `370f1f4fa5876032dd691312e3970cab1b5898df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every handler of this crate carries a generated `## Errors` census in its module doc. `get_gateway.rs` states its one modelled failure as `` `ResourceNotFoundException` (HTTP 404) `` with no qualification. The handler 110 lines below answers that condition through `crate::state::MissingResource::Gateway.refusal(..)`, and `MissingResource::status()` is written to return 400 — its own doc saying in so many words that this is "NOT the one `ResourceNotFoundException`'s `@httpError` declares (404)". So the first thing a reader of `get_gateway.rs` learns about the operation's refusal is the one fact the code under it contradicts.

This is not a case of the crate merely restating a model trait and leaving the override implicit: the crate demonstrably knows how to annotate it. `put_maintenance_start_time.rs:85-94` keeps the generated `(HTTP 404)` heading and then writes "Answered at HTTP 400 with `ErrorCode` [`crate::state::GATEWAY_NOT_FOUND`] ... so this is the same answer — status, `ErrorCode` and sentence alike — every other gateway operation of this service gives (`get_gateway`, `delete_gateway`, `update_gateway_information`)". `put_hypervisor_property_mappings.rs:96-99` does the same, and `start_virtual_machines_metadata_sync.rs:91-96` annotates the analogous `AccessDeniedException` 403→400 override explicitly ("rather than at the 403 the shape's `@httpError` declares"). The two annotated files name `get_gateway` as the operation that gives the identical answer, while `get_gateway.rs` itself says 404.

The same unqualified `(HTTP 404)` line stands in seventeen other handlers that all answer 400 through the same one helper: `delete_gateway.rs:61`, `update_gateway_information.rs:66`, `update_gateway_software_now.rs:70`, `get_bandwidth_rate_limit_schedule.rs:76`, `get_hypervisor.rs:63`, `delete_hypervisor.rs:65`, `update_hypervisor.rs:80`, `get_hypervisor_property_mappings.rs:71`, `get_virtual_machine.rs:66`, `disassociate_gateway_from_server.rs:70`, `tag_resource.rs:74`, `untag_resource.rs:75`, `list_tags_for_resource.rs:66`, `put_bandwidth_rate_limit_schedule.rs:92`, `test_hypervisor_configuration.rs:106`. Several of those contradict themselves inside one file: `tag_resource.rs:9-10` says "answered at HTTP 400" and `tag_resource.rs:74` says "(HTTP 404)"; `untag_resource.rs:14` and `:75` likewise; `get_hypervisor.rs:63` says 404 while the handler comment at `:175-176` says "at HTTP 400"; `delete_hypervisor.rs:65` says 404 while `:174` says "at HTTP 400".

The 400 is the crate's deliberate, test-pinned answer, so the defect is the census sentence, not the wire. The hazard is concrete: a maintainer who trusts the census and "fixes" `MissingResource::status()` to 404 (or drops the `modeled_with_status` wrapper) changes the wire answer of eighteen operations and breaks the suites that pin 400, while a maintainer who trusts the code is left with eighteen contract docs that misstate the status of the only error most of these operations ever answer.

## Evidence

The census sentence — `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/get_gateway.rs:60-63`:
```
//! ## Errors
//!
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found.
```

The refusal the handler in that same file actually answers — `src/ops/get_gateway.rs:171-182`:
```
        let Some(gateway) = resolved else {
            // The refusal is not composed here: the status, the `ErrorCode` and the
            // sentence are all read off `crate::state::MissingResource`, the one place
            // this service chooses how it refuses an ARN it holds no record under, so
...
            return Err(crate::state::MissingResource::Gateway.refusal(
                GetGatewayErrorModeled::ResourceNotFoundException,
            ));
        };
```

The one place that status is chosen, saying the opposite of the census — `src/state.rs:3788-3797`:
```
    /// The status this service answers the refusal with, which is NOT the one
    /// `ResourceNotFoundException`'s `@httpError` declares (404).
    ///
    /// Every kind of resource this service names is answered 400: that is the status AWS
    /// is recorded giving these refusals, and it is one answer for the condition rather
    /// than one per operation or one per kind — this is the only place the status of such
    /// a refusal is decided, and it takes no kind into account.
    pub fn status(self) -> u16 {
        400
    }
```
and it is applied by `src/state.rs:3810-3821` (`MissingResource::refusal`) through `Scaffolded::modeled_with_status(.., self.status())`, which `src/scaffolded.rs:308-317` serves as `Self::ModeledWithStatus { status, .. } => *status`.

The sibling census that DOES annotate the override, and names this very operation — `src/ops/put_maintenance_start_time.rs:85-94`:
```
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found: the refusal for a well-formed `GatewayArn` the store holds no gateway
//!   under, whether it was never created or has been deleted. Answered at HTTP 400 with
//!   `ErrorCode` [`crate::state::GATEWAY_NOT_FOUND`] and the fixed sentence
//!   [`crate::state::GATEWAY_NOT_FOUND_MESSAGE`], which carries no part of the request:
//!   all three parts of it are read off [`crate::state::MissingResource`], the one place
//!   this service chooses how it refuses an ARN it holds no record under, so this is the
//!   same answer — status, `ErrorCode` and sentence alike — every other gateway operation
//!   of this service gives (`get_gateway`, `delete_gateway`,
//!   `update_gateway_information`).
```

That the crate annotates such an override where it cares — `src/ops/start_virtual_machines_metadata_sync.rs:91-96`:
```
//! * `AccessDeniedException` (HTTP 403) — The operation cannot proceed because you have
//!   insufficient permissions. The refusal for a `HypervisorArn` OF THIS REGION that this
//!   service holds no property mappings under, with `ErrorCode`
//!   [`crate::state::MAPPINGS_NOT_CONFIGURED`] — answered at
//!   [`crate::state::MAPPINGS_NOT_CONFIGURED_STATUS`], the status AWS is recorded stating
//!   it with, rather than at the 403 the shape's `@httpError` declares.
```

Same-file contradictions in two more handlers — `src/ops/tag_resource.rs:8-10` against `:74-75`:
```
//! An ARN of one of the three kinds this service names with no record behind it is refused
//! as the resource TYPE it names: the modelled `ResourceNotFoundException` shape, answered
//! at HTTP 400 carrying the `ErrorCode` that names which of this service's resource types
```
```
//! * `ResourceNotFoundException` (HTTP 404) — A resource that is required for the action
//!   wasn't found.
```
and `src/ops/get_hypervisor.rs:63` ("(HTTP 404)") against `src/ops/get_hypervisor.rs:173-178`:
```
            // This operation resolves exactly one resource type, so an ARN it cannot
            // resolve is a missing HYPERVISOR whatever else the ARN spells — and this
            // service answers that with the modelled `ResourceNotFoundException` at HTTP
            // 400 carrying `ErrorCode` `HypervisorNotFound`
```

The model's declared status, for completeness — `smithy_query(query="operation",operation="GetGateway")` -> `{"shape": "ResourceNotFoundException", "errorKind": "client", "httpError": 404}`.

Test coverage: the 400 is pinned by `tests/all/overridden_refusal_status_is_one_answer.rs` ("a resource it holds no record of, built by `MissingResource::refusal` and answered at `MissingResource::status`"), `tests/all/missing_resource_refusal_is_one_answer.rs` and `tests/all/refusals_name_the_condition.rs` (whose only not-found constructor hard-codes `status: 400`). No test reads the `## Errors` censuses, which is why the stale sentences can stand in eighteen files.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/get_gateway.rs:60-63` and read the operation's documented refusal: "`ResourceNotFoundException` (HTTP 404) — A resource that is required for the action wasn't found.", stated with no qualification.
2. Read the handler in the same file, `src/ops/get_gateway.rs:171-182`: an ARN the store holds no gateway under is refused through `crate::state::MissingResource::Gateway.refusal(..)`.
3. Follow that into `src/state.rs:3810-3821` (`refusal` wraps the error in `Scaffolded::modeled_with_status(.., self.status())`) and `src/state.rs:3788-3797` (`status()` returns `400`, documented as "NOT the one `ResourceNotFoundException`'s `@httpError` declares (404)"), then `src/scaffolded.rs:314` (`Self::ModeledWithStatus { status, .. } => *status`). The wire answer is 400, not the documented 404.
4. Compare with `src/ops/put_maintenance_start_time.rs:85-94`, which keeps the same generated `(HTTP 404)` heading but annotates it ("Answered at HTTP 400 ...") and explicitly names `get_gateway` as giving "the same answer — status, `ErrorCode` and sentence alike". The two files state different statuses for one condition.
5. Confirm the crate annotates such overrides where it chose to: `src/ops/start_virtual_machines_metadata_sync.rs:91-96` spells out the 403→400 override for `AccessDeniedException`.
6. Run `grep -n 'ResourceNotFoundException` (HTTP 404)' src/ops/*.rs` — eighteen handlers carry the unqualified line, and only `put_maintenance_start_time.rs` and `put_hypervisor_property_mappings.rs` annotate it; `tag_resource.rs:9-10` vs `:74`, `untag_resource.rs:14` vs `:75`, `get_hypervisor.rs:63` vs `:175-176` and `delete_hypervisor.rs:65` vs `:174` contradict themselves inside one file.
7. Confirm the 400 is intended and pinned, so the sentence is the stale half: `tests/all/overridden_refusal_status_is_one_answer.rs:8-13` and the `status: 400` not-found constructor in `tests/all/refusals_name_the_condition.rs:70-78`.
