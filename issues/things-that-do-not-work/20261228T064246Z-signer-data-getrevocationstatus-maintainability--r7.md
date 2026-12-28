Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: 81ef0928e4a441717099b5431d7ab02cde929491

# The crate's state-access guidance names `crate::state::service_state`, an accessor this crate does not define, in the handler's own module docs and in the compiled state example

_Filed: 2026-12-28T06:42:46Z_
_Operation: GetRevocationStatus | Class: maintainability_

> _Note: this issue was identified against the code base at commit `81ef0928e4a441717099b5431d7ab02cde929491`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states "how a handler of this service reaches a store" in several places, and two of them point at `crate::state::service_state` — an item `src/state.rs` does not define and that nothing in the crate exports.

Every other scaffolded service crate's `state.rs` does publish that accessor (e.g. the Signer control plane's, and the kinesis-video-signaling crate's), which is where the two sentences come from. This crate's `state.rs` was deliberately written WITHOUT one, because the endpoint keeps no record of its own: "The state type below exists because the generated crate root publishes one per service; it holds nothing, and no handler reaches for it." The two sentences were never updated, so:

- `src/ops/get_revocation_status.rs:45` tells a reader that "The scaffold's pattern reaches THIS service's own store through `crate::state::service_state`" — a path that does not resolve in this crate.
- `tests/all/state_roundtrip.rs:29-30`, the file whose whole purpose is to be the copy-this-pattern example of the state contract ("The state contract, as a COMPILED example — copy this pattern into a handler"), prescribes `let Some(state) = crate::state::service_state(&*self.engine) else { return Err(..) };` as what "A handler does exactly this". A contributor who copies that line into this crate's handler does not compile; the only way to make it compile is to add a private, always-empty store of this crate's own — which `src/state.rs:16-21` and the handler's own docs say is precisely the fail-open mistake the design exists to prevent.

The crate already has ONE guard for this rule — `the_documented_state_access_is_the_accessor_this_read_is_decided_by` — whose stated rule is that "every place that names the accessor names that one", but its loop inspects `CRATE_README` only, so these two copies sit outside it. That is the same drift a FIXED issue (`20261212T050759Z-...-maintainability--r5`) corrected in the README; the fix's guard did not reach the handler's module docs or the compiled example, so the crate still ships state-access guidance naming a non-existent accessor.

Correcting the two sentences (and, if desired, widening the existing guard's loop beyond the README) changes no response and no existing test: both sites are comments.

## Evidence

The handler's own module docs name the accessor — `services/service-com-amazonaws-signerdata-signerdataplane/src/ops/get_revocation_status.rs:43-45`:
```
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. The scaffold's pattern
//! reaches THIS service's own store through `crate::state::service_state`; this endpoint
```

The compiled state example prescribes it as the pattern to copy — `services/service-com-amazonaws-signerdata-signerdataplane/tests/all/state_roundtrip.rs:3` and `:29-30`:
```
//! The state contract, as a COMPILED example — copy this pattern into a handler.
...
    // A handler does exactly this, via the engine held on `self` (`self.engine`):
    //     let Some(state) = crate::state::service_state(&*self.engine) else { return Err(..) };
```

But this crate's state module defines no such accessor — its ENTIRE public surface is a unit struct and one message constant, `services/service-com-amazonaws-signerdata-signerdataplane/src/state.rs:19-21` and `:35-42`:
```
//! ever write it — the model declares no write operation at all — so a read of it could only
//! ever answer that nothing is revoked, which on a revocation check is a fail-open
//! answer. The state type below exists because the generated crate root publishes one
//! per service; it holds nothing, and no handler reaches for it.
...
#[derive(Debug, Default)]
pub struct ComAmazonawsSignerdataSignerdataplaneState;
...
pub const NO_REVOCATION_RECORDS: &str =
    "the AWS Signer revocation records are not mounted on this engine";
```
(`grep -n "service_state" services/service-com-amazonaws-signerdata-signerdataplane/` returns only prose mentions plus the control plane's `mounted_service_state` call at `src/ops/get_revocation_status.rs:383`; no definition.)

That the sentences are inherited scaffold text rather than a fact about this crate is shown by the sibling crates that DO define it — `services/service-com-amazonaws-signer-wallabyservice/src/state.rs:3185`:
```
pub fn service_state<Eng: Send + Sync + 'static>(
```
and `services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/state.rs:724`:
```
pub fn service_state<Eng: Send + Sync + 'static>(
```

What the handler actually does, two lines after the sentence that names the plain accessor — `src/ops/get_revocation_status.rs:383-384`:
```
        let state = signer_revocations::mounted_service_state(&*self.engine)
            .ok_or_else(|| server_error(crate::state::NO_REVOCATION_RECORDS))?;
```

The crate's single guard for this rule covers only the README — `tests/all/revocation_status.rs:2243-2245` and `:2265-2274`:
```
/// RULE: this crate states ONCE which accessor reaches the revocation records — the one
/// that reports whether the service that WRITES them is mounted on this engine — and
/// every place that names the accessor names that one: a plain accessor cannot decide
...
    for (number, line) in CRATE_README.lines().enumerate() {
        for (offset, _) in line.match_indices("service_state") {
            assert!(
                line[..offset].ends_with("mounted_"),
```

Test coverage that must stay unchanged: `tests/all/revocation_status.rs:2255` (`the_documented_state_access_is_the_accessor_this_read_is_decided_by`, which pins the README wording and the 500 the handler answers through `mounted_service_state`) and `tests/all/state_roundtrip.rs:23` (`state_written_by_one_request_is_visible_to_the_next`, whose assertions touch only the probe type and are unaffected by the comment).

## Steps to Reproduce

1. Read `services/service-com-amazonaws-signerdata-signerdataplane/src/state.rs` in full: the module defines exactly `ComAmazonawsSignerdataSignerdataplaneState` and `NO_REVOCATION_RECORDS`, and says "no handler reaches for it" — there is no `service_state` function.
2. Run `grep -rn "pub fn service_state" services/service-com-amazonaws-signerdata-signerdataplane/`: no match. Run the same grep in `services/service-com-amazonaws-signer-wallabyservice/src/state.rs` (line 3185) and `services/service-com-amazonaws-kinesisvideosignaling-awsacuitysignalingservice/src/state.rs` (line 724): both define it, which is where this crate's two sentences came from.
3. Read `src/ops/get_revocation_status.rs:43-45`: the handler's module docs tell a reader the scaffold pattern reaches this service's own store "through `crate::state::service_state`".
4. Read `tests/all/state_roundtrip.rs:1-31`: the file announces itself as the compiled example to "copy this pattern into a handler" and the pattern it shows is `crate::state::service_state(&*self.engine)`. Paste that line into `handle` in `src/ops/get_revocation_status.rs` and build: it does not compile, because the path does not exist in this crate.
5. Read `tests/all/revocation_status.rs:2243-2274`: the crate's one guard for "every place that names the accessor names that one" iterates `CRATE_README.lines()` only, so neither site above is covered by it.
6. Conclude that the crate ships two copies of state-access guidance naming an accessor it does not define; correcting the comments (and widening the existing guard beyond the README) leaves every response and every existing test unchanged.
