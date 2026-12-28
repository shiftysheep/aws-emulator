Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: 2b1bd61057dadadb9118e925d61a5bed7507526a

# The crate README's state-access snippet prescribes the plain `service_state` accessor that the handler, `state.rs` and the crate's own test all say is the fail-open mistake

_Filed: 2026-12-12T05:07:59Z_
_Operation: GetRevocationStatus | Class: maintainability_

> _Note: this issue was identified against the code base at commit `2b1bd61057dadadb9118e925d61a5bed7507526a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the rule "how GetRevocationStatus reaches the revocation records" in two places, and the two have drifted into saying opposite things.

The handler and `src/state.rs` both state that the read MUST go through the Signer control plane's `mounted_service_state`, and that the plain `service_state` is specifically the accessor that cannot be used here, because the engine creates a service's store on first touch: on an engine the control plane was never mounted on, `service_state` hands back a fresh, empty store and the read then reports "nothing is revoked" out of records nobody wrote. The handler's code does exactly that, and the crate's own end-to-end test pins the resulting 500.

The crate README's "## State" section prescribes the opposite. Its copy-this-pattern snippet calls `signer_revocations::service_state(&*self.engine)`, and its `else` arm is commented "mounted on an engine that holds no records: a modelled server error" — a condition that accessor cannot detect, since on the shared in-memory engine it always answers `Some`. The prose below the snippet repeats it: the records are read "through that service's own `service_state`".

That is the exact defect a FIXED issue was already filed against this operation for (`20261204T173206Z-signer-data-getrevocationstatus-error-response--r2`: "The only server-error guard tests a condition it cannot detect: an engine without the Signer control-plane store answers 200 with an empty revokedEntities"). The handler was corrected; the README was not, so the crate still ships a snippet whose stated outcome is impossible and whose use reintroduces the fail-open answer on a revocation check. Correcting the README (to name `mounted_service_state`, as the handler's own `ignore` block already does) changes no response and no test.

## Evidence

The README prescribes the plain accessor, with an `else` arm promising a condition it cannot reach — `services/service-com-amazonaws-signerdata-signerdataplane/README.md:87-99`:
```
```rust
async fn handle(
    &self,
    input: Self::Input,
    ctx: &smithy_server_runtime::OperationContext<'_>,
) -> Result<Self::Output, Self::Error> {
    let Some(state) = signer_revocations::service_state(&*self.engine) else {
        return Err(/* mounted on an engine that holds no records: a modelled server error */);
    };
    // A LOCKABLE handle, not the value — read through the guard:
    let answer = state.lock().revoked_entities(/* ... */);
}
```
```
and says so again in prose — `README.md:107-108`:
```
State lives in the SINGLE shared engine, keyed by type, which is what lets this endpoint
read the records the control plane wrote through that service's own `service_state`.
```

The handler states the opposite rule, in its own copy-this-pattern block — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:46-57`:
```
//! ```ignore
//!     let state = signer_revocations::mounted_service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     let answer = state.lock().revoked_entities(/* ... */);
//! ```
//!
//! That accessor is the one that answers for an engine the owning service was never
//! built on, which a plain `service_state` cannot: the engine creates a service's store
//! on first touch, so the records of a service nobody mounted read as a store holding
//! nothing — and on a revocation check, reporting "nothing is revoked" out of records
//! this read itself brought into existence is the fail-open answer the design exists to
//! prevent.
```
and again over the constant that names the records — `src/ops/get_revocation_status.rs:137-141`:
```
/// Reached through `mounted_service_state`, the accessor that answers whether that service
/// is mounted on this engine at all: this endpoint writes no revocation and keeps none, so
/// ... a plain `service_state` would hand this read an empty store nobody wrote and let it
/// report that nothing is revoked — the same fail-open answer, from the other direction.
```
and the code does that — `src/ops/get_revocation_status.rs:375-376`:
```
        let state = signer_revocations::mounted_service_state(&*self.engine)
            .ok_or_else(|| server_error(crate::state::NO_REVOCATION_RECORDS))?;
```

The crate's state module states the same rule a third time — `src/state.rs:31-34`:
```
/// records its one operation reports live in the Signer control plane's store, which
/// that operation reads through the control plane's own `mounted_service_state` — the
/// accessor that answers whether that service is mounted on this engine at all, since
/// the records of a service nobody mounted are absent rather than empty.
```

Why the README's `else` arm cannot fire: the plain accessor always answers `Some` on the shared in-memory engine, and only the mounted one can answer `None` — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:2906-2912` and `:2938-2944`:
```
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSignerWallabyserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsSignerWallabyserviceState>)
}
...
pub fn mounted_service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsSignerWallabyserviceState>> {
    let state = service_state(engine)?;
    let mounted = state.lock().service_mounted;
    mounted.then_some(state)
}
```

Test coverage that must stay unchanged: `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/revocation_status.rs:1912-1926` pins the behaviour the handler (not the README) implements —
```
/// RULE: what this read reports are the records of ANOTHER service — the one whose
/// operations write them — so on an engine that service is not mounted on there are no
/// such records to report: the read answers the modelled `InternalServiceErrorException`
/// (HTTP 500) saying it could not reach them, and never a 200 reporting that nothing the
/// request named is revoked, which would be an answer about records nobody holds.
...
async fn the_records_of_an_unmounted_control_plane_are_absent_not_empty() {
```
and `tests/all/revocation_status.rs:2252-2260` asserts the `500 InternalServiceErrorException` row for the request the route admits on `NoControlPlane`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-signerdata-signerdataplane/README.md:87-99` and `:107-108`: the crate's own state-access instructions tell a handler author to reach the revocation records through `signer_revocations::service_state(&*self.engine)`, and promise that its `None` arm means "mounted on an engine that holds no records".
2. Read `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:2906-2912`: `service_state` downcasts the engine and calls `InMemoryEngine::state::<...>()`, which creates the store on first touch — so on the shared engine it answers `Some` unconditionally and the README's `else` arm is unreachable.
3. Read `src/ops/get_revocation_status.rs:46-57`, `:137-141` and `:375-376`, plus `src/state.rs:31-34`: three places in this crate state that the read must use `mounted_service_state` and that a plain `service_state` here is the fail-open answer "the design exists to prevent".
4. Run `cargo test -p service-com-amazonaws-signerdata-signerdataplane the_records_of_an_unmounted_control_plane_are_absent_not_empty`: it passes against the handler's `mounted_service_state`, and documents the 500 the README's snippet could never produce.
5. Conclude that the README states the store-access rule a second time and the two copies contradict: a contributor following the README reintroduces the defect fixed issue `20261204T173206Z-signer-data-getrevocationstatus-error-response--r2` was filed for. Correcting the README to name `mounted_service_state` leaves every response and every existing test unchanged.
