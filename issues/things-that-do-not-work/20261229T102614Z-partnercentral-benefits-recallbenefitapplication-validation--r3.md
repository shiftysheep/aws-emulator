Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: 7515cf1a9ebd97b6b0ae8516f5ff3bf19fcbbb7e

# The stored ClientToken is accounted in BYTES but bounded in CHARACTERS, so a recall token can be four times the documented size

_Filed: 2026-12-29T10:26:14Z_
_Operation: RecallBenefitApplication | Class: validation_

> _Note: this issue was identified against the code base at commit `7515cf1a9ebd97b6b0ae8516f5ff3bf19fcbbb7e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SpentToken` — the record `RecallBenefitApplication` writes its idempotency token into — documents the stored token as "at most MAX_CLIENT_TOKEN_LEN bytes", and `MAX_CLIENT_TOKEN_LEN` itself says it "bounds the bytes one record holds for it" and that on the recall path "the handler applies this bound itself with length_clause". But `length_clause` is this crate's single length check and counts CHARACTERS, not bytes, and `RecallBenefitApplicationInput$ClientToken` is the one `ClientToken` of this service the model gives neither a `@length` nor an ASCII `@pattern` — every other one carries `^[!-~]{1,64}$` or `^[a-zA-Z0-9-]{1,64}$`, which makes bytes and characters the same number there. So on the only path where the handler is the enforcement point, a 64-character non-ASCII token is accepted and persisted at up to 256 bytes, four times the figure the store's own accounting states. The crate states the character/byte relation correctly for the other value it bounds in characters (`MAX_DETAILS_TEXT_LEN`: "A character costs at most four bytes in UTF-8, so one stored document holds at most four times this many bytes of text"), so the two accounting sentences disagree about the same unit convention.

## Evidence

state.rs:1186-1190 (the record the recall writes): `pub struct SpentToken {` / `    /// The request's `ClientToken`, at most [`MAX_CLIENT_TOKEN_LEN`] bytes.` / `    pub client_token: String,`

state.rs:407-418 (the constant): "The applied-write record keeps the token, so this bounds the bytes one record holds for it." and "`RecallBenefitApplicationInput$ClientToken` is modelled as a bare `String` (`smithy_query(query=\"operation\",operation=\"RecallBenefitApplication\")`), so there the centralized walk refuses nothing and the handler applies this bound itself with [`length_clause`]; the token the store holds is bounded either way."

state.rs:4047-4058 (the only check that bound reaches): "the length is counted in CHARACTERS, as the walk counts a `@length` on a string" / `pub fn length_clause(value: &str, min: usize, max: usize) -> Option<String> { count_length_clause(value.chars().count(), min, max) }`

ops/recall_benefit_application.rs:311-319: `if let Some(client_token) = input.client_token.as_deref() { if let Some(clause) = crate::state::length_clause(client_token, crate::state::MIN_CLIENT_TOKEN_LEN, crate::state::MAX_CLIENT_TOKEN_LEN) { return Err(refused("clientToken", &clause)); } }` — and ops/recall_benefit_application.rs:333-338 stores it: `application.recall_client_token = input.client_token.map(|client_token| crate::state::SpentToken { client_token, request_fingerprint: fingerprint })`.

Smithy model, `RecallBenefitApplication` input: `"ClientToken": "String"` — no `length`, no `pattern` (contrast `CreateBenefitApplication`: `"ClientToken": {"target": "String", "length": {"min": 1, "max": 64}, "pattern": "^[!-~]{1,64}$"}`).

The crate's own correct statement of the same relation, state.rs:518-521: "A character costs at most four bytes in UTF-8, so one stored document holds at most four times this many bytes of text: the store stays bounded whatever script the caller's text is written in."

Test coverage: tests/all/persisted_string_bounds.rs and tests/all/handler_enforced_length_wording.rs exercise the handler-enforced bounds; neither pins a byte figure for the stored token.

## Steps to Reproduce

1. Create and submit a benefit application so it is recallable.
2. Call RecallBenefitApplication with a 64-character ClientToken made of multi-byte characters (e.g. 64 × '€') and a valid Reason.
3. The handler's `length_clause(client_token, MIN_CLIENT_TOKEN_LEN, MAX_CLIENT_TOKEN_LEN)` counts 64 characters, so the request is accepted and the token is persisted in `BenefitApplication::recall_client_token`.
4. The persisted `SpentToken::client_token` now holds 192 bytes, while state.rs:1187 states that member is "at most MAX_CLIENT_TOKEN_LEN bytes" (64).
