Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.credentialbroker#AWSTesseraDataPlane
Issue-Commit: 4af530aac95e74a467046df38b14b57bab4c77b0

# Refusal bodies state the submitted customParameters value verbatim, although the model marks it @sensitive and this crate withholds its other @sensitive member

_Filed: 2026-12-29T02:46:26Z_
_Operation: StartOAuthSession | Class: error-response_

> _Note: this issue was identified against the code base at commit `4af530aac95e74a467046df38b14b57bab4c77b0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`withholds_submitted_value` in src/service.rs is this crate's one implementation of the rule "a value the model marks `@sensitive` is not restated in a refusal body". Its own doc comment names `customState` and cites the trait as the reason ("which the model marks `@sensitive` … the model saying the same thing"). The model marks a second value the same way: `CustomParameters`' value target, `CustomParameterValue`, is `sensitive: true` with `length 1..2048` — and `customParameters` is an input member of both `StartOAuthSession` and `GetOAuthToken`.

That second value is not withheld. A `customParameters` entry whose value breaks its 1..2048 length bound produces a framework violation whose path is `customParameters.<the caller's map key>` (map entries contribute the client-chosen key as the path segment). `withholds_submitted_value` reduces the path to its LAST segment (`member_path.rsplit('.').next()`), which for a map value is that caller-chosen key — never `sessionUri` or `customState` — so the function answers `false` and the 400 body restates the sensitive value verbatim: `1 validation error detected: Value '<the @sensitive customParameter value>' at 'customParameters.<key>' failed to satisfy constraint: Member must have length less than or equal to 2048`.

The shared helper this seam calls documents that supplying the model's `@sensitive` members is the service's job precisely because the runtime schemas do not carry the trait, so nothing downstream compensates. The same stored value is also rendered in cleartext by `OAuthSession`'s hand-written `Debug` (state.rs:281, `.field("custom_parameters", &self.custom_parameters)`), the same impl that redacts `access_token` two lines below — i.e. both of this crate's redaction points miss this member.

## Evidence

Model — smithy_query(query="shape", shape="CustomParameters"):
```
"CustomParameters": {"type": "map", "length": {"max": 20},
  "key": {"target": "CustomParameterKey", ...},
  "value": {"target": "CustomParameterValue", "length": {"min": 1, "max": 2048}, "sensitive": true}}
```

Side 1 — the rule this crate states, services/service-com-amazonaws-credentialbroker-awstesseradataplane/src/service.rs:164-178:
```
/// Whether a refusal about the input member `member_path` states the value the request carried
/// there.
///
/// The value is withheld for the members whose value is CREDENTIAL material, because an error
/// body — and every log and trace that body reaches — is no place for one:
...
/// * `customState`, which the model marks `@sensitive`
///   (`smithy_query(query="operation", operation="StartOAuthSession")`) — the model saying the
///   same thing about the value the caller round-trips through the consent flow.
```

Side 2 — the code under it, src/service.rs:179-184:
```
fn withholds_submitted_value(member_path: &str) -> bool {
    // A path names the member inside the structures that hold it, so the member itself is its
    // last step.
    let member = member_path.rsplit('.').next().unwrap_or(member_path);
    matches!(member, "sessionUri" | "customState")
}
```
`customParameters`' equally-`@sensitive` value is absent, and for a map value the "last step" is the caller's key, not the member name.

What the shared helper expects of the service — services/common/src/validation_message.rs:2122-2125:
```
/// A service passes the members its own model marks `@sensitive`, which the runtime schemas
/// do not carry. Everything else — which refusals are restated, the code, the envelope, the
/// member paths, the `@pattern` rendering and every other requirement — is the same body
/// [`aws_validation_refusal`] runs, so the two cannot drift.
```
(wired in at src/service.rs:129-132 via `aws_validation_refusal_withholding(refusal, withholds_submitted_value)`).

The path a map-value violation carries — vendor/smithy-schema-server/src/constraints.rs:34-36:
```
//! contribute a `<1-based-index>.member` segment (`keySchema.1.member.keyType`);
//! map entries contribute the string key as a segment.
```
and its own test, vendor/smithy-schema-server/src/constraints.rs:2277-2283:
```
    fn map_value_pattern_reports_key_path() {
...
        assert_eq!(violations[0].path, "tags.env");
```

The same member in the other redaction point — src/state.rs:270-287:
```
/// Redacts the token rather than deriving `Debug`: `AccessToken` is `@sensitive`.
impl std::fmt::Debug for OAuthSession {
...
            .field("custom_parameters", &self.custom_parameters)
...
                &self.access_token.as_ref().map(|_| "<redacted>"),
```

Test coverage: tests/all/session_handle_refusals.rs:58-307 pins the withheld members (`sessionUri`, `customState`) and tests/all/session_handle_refusals.rs:314-373 pins that a NON-credential member keeps its value; no test sends a `customParameters` value outside 1..2048, so withholding it changes no existing assertion. tests/all/consent_flow.rs:777-784 only sends in-bounds parameters ("prompt"/"consent", "login_hint"/"someone").

## Steps to Reproduce

1. POST /StartOAuthSession with a valid credentialProviderArn, an allowed sessionBindingUrl, and {"customParameters": {"tenant": "<a 2049-character secret value>"}}.
2. Observe HTTP 400 whose message is `1 validation error detected: Value '<the 2049-character secret value>' at 'customParameters.tenant' failed to satisfy constraint: Member must have length less than or equal to 2048` — the @sensitive value echoed back in full.
3. Compare with the same request carrying an over-long customState: src/service.rs:179-184 withholds that value, stating only the path, because "the model marks @sensitive".
4. Check the model: smithy_query(query="shape", shape="CustomParameters") shows the value target CustomParameterValue is `"sensitive": true`, exactly like CustomState.
5. Store an in-bounds customParameters entry and format the session with {:?} (state::service_state(..).lock().session(&session_uri)): the sensitive value is printed in cleartext beside `access_token: Some("<redacted>")`.
