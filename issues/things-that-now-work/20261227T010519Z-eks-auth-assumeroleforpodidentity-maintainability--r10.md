Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.eksauth#EKSAuthFrontend
Issue-Commit: 7d9e8e2b89a2c8f6015261f27449d8f03ad15607

# `parse_service_account_token` hand-rolls the compact-JWS read the shared `service_common::jwt` module already owns

_Filed: 2026-12-27T01:05:19Z_
_Operation: AssumeRoleForPodIdentity | Class: maintainability_

> _Note: this issue was identified against the code base at commit `7d9e8e2b89a2c8f6015261f27449d8f03ad15607`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::parse_service_account_token` is a second, hand-written reading of a compact JWS: it re-implements the byte-size guard, the three-non-empty-`.`-segment split, the base64url header-segment decode and the "is this a JSON object / does it carry a string `alg`" structural check that `services/common/src/jwt.rs` already holds as the workspace's single reading. The shared module names THIS function by name as a copy that is to be migrated onto it, and the crate already depends on that very module (`encode_jwt_segment`/`decode_jwt_segment` in `state.rs:72-84` delegate to `::service_common::jwt::encode_base64url`/`decode_base64url`), so the duplicated span sits directly on top of the shared one. The two copies also carry their own byte bound — `16 * 1024` here against the shared `8 * 1024` — so they can and already do disagree about what "too large to read" means.

Note for whoever fixes this: the responses must not change. This service deliberately reads ONLY the header segment and never the claim set (`state.rs:50-55`, and the suite `tests/all/token_claims_are_never_read.rs`), while `service_common::jwt::read`/`read_unsecured` return a `CompactJws` whose `claims` must decode to a JSON object (`FormDefect::Claims`, `services/common/src/jwt.rs:107-109`). A migration therefore has to share the form read without adopting the claim-set decode, and must keep the layered refusal order and every message pinned by `tests/all/token_header_layers.rs`, `tests/all/jose_segment_codec.rs`, `tests/all/blank_required_headers.rs`, `tests/all/cluster_label_and_claim_rejections.rs`, `tests/all/token_claims_are_never_read.rs` and `tests/all/rejection_errors.rs`.

## Evidence

The shared module names this exact function as a duplicate pending migration — `services/common/src/jwt.rs:3-4,39-43`:
```
//! The ONE reading of a compact JWS — a JSON Web Token — for every service that is handed
//! one as a caller-supplied string and has to decide whether it is a token at all.
...
//! Services with their own copy of this reading — `service/jwt.rs` in
//! `service-com-amazonaws-apigatewayv2-apigatewayv2` and `parse_service_account_token` in
//! `service-com-amazonaws-eksauth-eksauthfrontend` — are to be MIGRATED onto it, each in
//! the change that owns its service (the convention [`crate::iam_client`] records for the
//! same situation). Nothing new should read a token by hand.
```

The copy — `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:1085-1118`:
```
pub fn parse_service_account_token(token: &str) -> Result<JoseHeaders, TokenMalformation> {
    if token.len() > MAX_TOKEN_BYTES {
        return Err(TokenMalformation::Length);
    }
    let mut segments = token.split('.');
    let (Some(header), Some(claims), Some(signature), None) = (
        segments.next(), segments.next(), segments.next(), segments.next(),
    ) else {
        return Err(TokenMalformation::Segments);
    };
    if header.is_empty() || claims.is_empty() || signature.is_empty() {
        return Err(TokenMalformation::Segments);
    }
    let header = header_object(header)?;
    if !matches!(header.get(ALGORITHM_HEADER), Some(::serde_json::Value::String(_))) {
        return Err(TokenMalformation::NotJoseHeader);
    }
```
against the shared reading it duplicates, `services/common/src/jwt.rs:95-113` (`FormDefect::{TooLarge, Segments, Header, Algorithm}`) and `services/common/src/jwt.rs:340` (`pub fn read(presented: &str) -> Result<CompactJws, FormDefect>`).

The two bounds that have already drifted: `services/common/src/jwt.rs:79` `pub const MAX_TOKEN_BYTES: usize = 8 * 1024;` versus `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:129` `const MAX_TOKEN_BYTES: usize = 16 * 1024;`.

The crate already links the shared module — `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:72-74,82-84`:
```
pub fn encode_jwt_segment(bytes: impl AsRef<[u8]>) -> String {
    ::service_common::jwt::encode_base64url(bytes.as_ref())
}
...
pub fn decode_jwt_segment(segment: &str) -> Option<Vec<u8>> {
    ::service_common::jwt::decode_base64url(segment)
}
```

Tests covering the duplicated span: `tests/all/token_header_layers.rs`, `tests/all/jose_segment_codec.rs`, `tests/all/blank_required_headers.rs`, `tests/all/token_claims_are_never_read.rs`, `tests/all/cluster_label_and_claim_rejections.rs`, `tests/all/rejection_errors.rs`.

## Steps to Reproduce

1. Open `services/common/src/jwt.rs` and read lines 3-4 and 39-43: the module declares itself "The ONE reading of a compact JWS" and names `parse_service_account_token` in this crate as a copy "to be MIGRATED onto it".
2. Open `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:1085-1118` and compare the size guard, the segment split and the header-object/`alg` structural check against `services/common/src/jwt.rs:95-113` and `:340`.
3. Compare `services/common/src/jwt.rs:79` (`MAX_TOKEN_BYTES = 8 * 1024`) with `services/service-com-amazonaws-eksauth-eksauthfrontend/src/state.rs:129` (`MAX_TOKEN_BYTES = 16 * 1024`) — the same bound, two values.
4. Confirm the shared crate is already a dependency of this one at `state.rs:72-84`, so the duplicated span is not there for want of access to the shared reading.
