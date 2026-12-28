Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: c8361644a30e01c824f413d4f9e4bb903c738913

# An engine carrying no IAM store is answered AccessDeniedException(400) "target role cannot be assumed" instead of the crate's own InternalServerException for a store it cannot reach

_Filed: 2026-12-28T06:17:15Z_
_Operation: AssumeRoleForPodIdentity | Class: error-response_

> _Note: this issue was identified against the code base at commit `c8361644a30e01c824f413d4f9e4bb903c738913`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Inside one file, `role_session.rs`, the same condition — "a store this exchange needs is not carried by this engine" — is classified two different ways, and one of the two answers the caller a permission verdict that was never evaluated.

`chained_role` opens with `sts_store::iam_state(engine).ok_or(SessionRefusal::TargetRoleNotTrusted)?`. The adjacent `mint`, three dozen lines down, answers the very same shape of failure for the STS store with `SessionRefusal::Unvendable`, and the handler itself answers a missing EKS store with `internal_server_error("the EKS Auth state store is unavailable on this engine")` (HTTP 500).

The consequence is a wrong error CLASS and a false message: the handler maps `TargetRoleNotTrusted` to `target_role_not_trusted()`, an `AccessDeniedException` (400) whose body states "The target role of the EKS Pod Identity association cannot be assumed by the association's role with the association's external ID." — a statement about a trust policy that, on this path, was never read, because the store holding it was never reached. Neither `SessionRefusal`'s own doc comments nor the handler's module doc admit this trigger: both describe `TargetRoleNotTrusted` purely as a trust-policy verdict and `Unvendable` purely as "nothing could be minted at all". The trust-policy branch also logs (`::tracing::info!` naming the target role) while this branch logs nothing, so the refusal leaves no record at all of why it happened.

The defect is the classification, not the status a working path returns: an association that genuinely chains into an untrusted role must still get the 400.

## Evidence

The two sides, both in `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs`:

- line 208 — a missing IAM store becomes a PERMISSION verdict:
```
    let iam = sts_store::iam_state(engine).ok_or(SessionRefusal::TargetRoleNotTrusted)?;
```
- line 289 — the sibling function, same file, treats a missing store of the same engine as an infrastructure failure:
```
    let registry = sts_store::service_state(engine).ok_or(SessionRefusal::Unvendable)?;
```

The variant docs that both lines are judged against (role_session.rs:156-166):
```
/// Why no session could be vended for an exchange.
...
    /// Nothing could be minted at all: a `roleArn` that names no IAM role, or a bounded
    /// session registry with no room left.
    Unvendable,
    /// The association names a TARGET role its own role may not assume: the account holds
    /// no such role, or that role's trust policy does not admit the association's role
    /// with the external id the control plane generated for the chain.
    TargetRoleNotTrusted,
```
Neither sentence covers "the engine carries no IAM store".

What the caller is told, `services/service-com-amazonaws-eksauth-eksauthfrontend/src/ops/assume_role_for_pod_identity.rs:390-398`:
```
        .map_err(|refusal| match refusal {
            crate::state::SessionRefusal::TargetRoleNotTrusted => {
                refused(&caller_akid, &input.cluster_name, "AccessDeniedException");
                target_role_not_trusted()
            }
            crate::state::SessionRefusal::Unvendable => {
                internal_server_error("a session of the association's role could not be vended")
            }
        })?;
```
and the message that 400 carries (same file, 639-648):
```
fn target_role_not_trusted() -> AssumeRoleForPodIdentityError {
    AssumeRoleForPodIdentityErrorModeled::AccessDeniedException(AccessDeniedException {
        message: Some(
            "The target role of the EKS Pod Identity association cannot be assumed by the \
             association's role with the association's external ID."
```

The handler's own module doc restricting that error to a trust-policy verdict (same file, 63-67):
```
//! modelled `AccessDeniedException` (400) itself. The `AccessDeniedException` this file
//! constructs is the OTHER permission the exchange needs: the target role an association
//! chains into does not admit the association's own role, so no session of it may be
//! vended (step 6, [`target_role_not_trusted`]).
```

The crate's own answer for "a store this engine does not carry", same file, 244-246:
```
        let state = crate::state::service_state(&*self.engine).ok_or_else(|| {
            internal_server_error("the EKS Auth state store is unavailable on this engine")
        })?;
```

Test coverage: `tests/all/rejection_errors.rs:1064-1270` drives the chained-role refusal rows (trust policies with and without `sts:ExternalId`, rows at 1081-1137, programmed at 1259-1262) — every row runs on an engine that DOES carry the IAM store, so no test pins the `iam_state(engine) == None` branch at role_session.rs:208, and no test asserts that the 400 message is only served for a trust-policy verdict.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state/role_session.rs:208`: a `None` from `sts_store::iam_state(engine)` is turned into `SessionRefusal::TargetRoleNotTrusted`.
2. Read line 289 of the same file: a `None` from `sts_store::service_state(engine)` — the same 'this engine carries no such store' condition — is turned into `SessionRefusal::Unvendable` instead.
3. Read `src/ops/assume_role_for_pod_identity.rs:390-398`: `TargetRoleNotTrusted` becomes `target_role_not_trusted()` (AccessDeniedException, HTTP 400) and `Unvendable` becomes `internal_server_error(...)` (HTTP 500).
4. Read the message that 400 carries at lines 639-648 and compare it with the path that produced it: no trust policy was read, because the store holding it was unreachable.
5. Compare with the handler's own statement of when it constructs that error (lines 63-67) and with how the same handler answers an unreachable store at lines 244-246 (InternalServerException).
6. Mount this service on an engine that carries no IAM store and drive an exchange whose association names a `targetRoleArn`: the answer is 400 AccessDeniedException blaming the target role's trust policy, with no log line recorded, rather than the modelled 500.
