Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 785c0cbd3a80962909ef865ab26cd392ba118d15

# The OAuthSession Debug impl renders the @sensitive customState in cleartext while redacting the other sensitive member

_Filed: 2026-12-27T19:52:28Z_
_Operation: StartOAuthSession | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `785c0cbd3a80962909ef865ab26cd392ba118d15`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartOAuthSessionRequest$customState` is marked `@sensitive` in the model, and this crate treats that trait as a rule: `service.rs` withholds the submitted `customState` from every refusal body specifically because "an error body - and every log and trace that body reaches - is no place for one", and `state.rs` hand-writes `Debug` for `OAuthSession`, `CachedToken` and `CredentialProvider` instead of deriving it, each with a doc comment saying the hand-written impl exists to keep an `@sensitive` value out of a record of the state.

The `OAuthSession` impl applies that rule to only one of the two sensitive values it holds: `access_token` is rendered as `"<redacted>"`, while `custom_state` - the other `@sensitive` member, stored by the StartOAuthSession handler straight off the request - is rendered verbatim one field above it. Because `ComAmazonawsCredentialbrokerAwstesseradataplaneState` derives `Debug` and owns the session map, any `{:?}` of the store (or of a single session) emits every caller's `customState` in cleartext, which is exactly what the sibling rule in `service.rs` was written to prevent.

No response body changes and no existing response assertion is affected: the defect is that the one hand-written redaction point for a stored consent session redacts one `@sensitive` member and prints the other.

## Evidence

Model (smithy_query query="operation" operation="StartOAuthSession"), input member:
  "customState": {"target": "CustomState", "length": {"min": 1, "max": 2048}, "sensitive": true}

Side 1 - the crate's stated rule, services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/service.rs:166-176:
```
/// The value is withheld for the members whose value is CREDENTIAL material, because an error
/// body - and every log and trace that body reaches - is no place for one:
...
/// * `customState`, which the model marks `@sensitive`
///   (`smithy_query(query="operation", operation="StartOAuthSession")`) - the model saying the
///   same thing about the value the caller round-trips through the consent flow.
```
(enforced for refusal bodies at service.rs:179-184: `matches!(member, "sessionUri" | "customState")`)

Side 2 - the hand-written redaction point that breaks it, services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/state.rs:270-288:
```
/// Redacts the token rather than deriving `Debug`: `AccessToken` is `@sensitive`.
impl std::fmt::Debug for OAuthSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OAuthSession")
...
            .field("custom_state", &self.custom_state)      // state.rs:282 - printed verbatim
            .field("state", &self.state)
            .field(
                "access_token",
                &self.access_token.as_ref().map(|_| "<redacted>"),   // state.rs:284-287 - redacted
            )
```
The value reaches that impl from the handler: src/ops/start_o_auth_session.rs:295-306 stores `input.custom_state.clone()` on the session via `.requesting(..)`, and state.rs:259 holds it as `pub custom_state: Option<String>`. The whole store is `#[derive(Debug, Default)]` at state.rs:428-431 with `sessions: BTreeMap<String, OAuthSession>` at state.rs:431, so one `{:?}` of the store renders every session's `customState`.

Test coverage: no test asserts the `Debug` rendering of a session; tests/all/consent_flow.rs and tests/all/token_cache.rs format sessions with `{session:?}` only inside assertion failure messages, so redacting `custom_state` leaves every existing assertion and every response body unchanged.

## Steps to Reproduce

1. POST /StartOAuthSession with a valid credentialProviderArn, an allowed sessionBindingUrl and customState set to a secret string (for example "tie-me-to-request-42").
2. Read the stored session back: `state::service_state(&engine).lock().session(&session_uri)` and format it with `{:?}` (or format the whole store, which derives Debug).
3. Observe `custom_state: Some("tie-me-to-request-42")` beside `access_token: Some("<redacted>")` in the same record, although the model marks `customState` `@sensitive` and src/service.rs:173-175 cites that trait as the reason the same value is kept out of error bodies, logs and traces.
