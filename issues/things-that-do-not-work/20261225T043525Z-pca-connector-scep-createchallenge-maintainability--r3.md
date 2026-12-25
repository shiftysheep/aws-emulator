Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 94a7e18bff1b63d47cb8bfff88f3699100322621

# Mint identifiers and challenge passwords from the randomness crate the crate already depends on

_Filed: 2026-12-25T04:35:24Z_
_Operation: CreateChallenge | Class: maintainability_

> _Note: this issue was identified against the code base at commit `94a7e18bff1b63d47cb8bfff88f3699100322621`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::new_uuid()` is the single mint behind every identifier this service hands out — the connector id in `ConnectorArn`, the challenge id in `ChallengeArn`, and the challenge `Password` ("The SCEP challenge password, in UUID format"). It hand-rolls its own derivation of 16 unpredictable bytes: a process-wide `OnceLock<u64>` seed hashed out of `std::collections::hash_map::RandomState`, a second `RandomState` hasher built per call, an `AtomicU64` counter, the wall clock, all folded through a SHA-256 digest that is then truncated to 16 bytes. The `sha2` dependency exists in this crate's `Cargo.toml` for that span and nothing else.

The same crate already declares — and already uses, on its own request path — a maintained randomness provider: `aws-lc-rs`, whose own dependency comment names "the randomness they are minted from" as one of the reasons it is there, and which `src/service/scep/pki_message.rs` calls twice to fill byte buffers. So one crate now has two implementations of "produce N unpredictable bytes", and the hand-rolled one is the one that mints a secret (`Password`) and the ids that appear in every ARN.

The doc on the hand-rolled span justifies itself by the absence of such a crate ("with no RNG crate and no entropy of this crate's own invention"), and that justification is contradicted by the crate's own dependency list and by the two existing call sites. Replacing the derivation with a fill from the provider already in use leaves `uuid::Builder::from_random_bytes(...).into_uuid().hyphenated()` — the half that actually owns the version/variant nibbles and the canonical rendering — untouched, keeps every response shape identical (the values are random either way), and drops the `sha2` dependency and the two hand-written entropy helpers.

## Evidence

Hand-rolled span — `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1612-1637`:
```
pub fn new_uuid() -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let counter = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()...
    let mut hasher = ::std::collections::hash_map::RandomState::new().build_hasher();
    ...
    let digest = <::sha2::Sha256 as ::sha2::Digest>::digest(format!("{}:{per_call}:{counter}:{nanos}", id_seed()));
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    ::uuid::Builder::from_random_bytes(bytes)...
```
Its stated justification — `src/state.rs:1641-1643`:
```
/// Taken once through an operating-system-seeded `RandomState`, so every identifier in the
/// process shares one unpredictable root, with no RNG crate and no entropy of this crate's
/// own invention.
```
The crate DOES depend on an RNG crate — `Cargo.toml:51-54`:
```
# The cryptography the enrolment itself needs, from the same in-process provider the private
# CA signs with: the content-encryption key a device transports to the CA, the AES-CBC
# content encryption of both halves of the exchange, and the randomness they are minted from.
aws-lc-rs = "1.19"
```
and already uses it to fill random bytes on a request path — `src/service/scep/pki_message.rs:395` and `:519`:
```
::aws_lc_rs::rand::fill(&mut nonce).ok()?;
::aws_lc_rs::rand::fill(&mut key).ok()?;
```
The `sha2` dependency exists only for the hand-rolled span — `Cargo.toml:24-26`:
```
# Mixes the per-identifier counter and the clock into the UUID-format connector/challenge
# ids and the challenge passwords the ARN patterns and the `Password` member's doc require.
sha2 = { workspace = true }
```

Test coverage that must stay green and does: `tests/all/minted_identifier_form.rs` pins only the WIRE FORM and uniqueness of every mint — `uuid_form_violation` (lines 91-131) checks the five `8-4-4-4-12` lowercase-hex groups, `RANDOM_VERSION_NIBBLE: char = '4'` and `VARIANT_NIBBLES: [char; 4] = ['8','9','a','b']` (lines 36-39), and `check_minted` (lines 134-145) asserts `minted.insert(value.to_string())` — all of which `uuid::Builder::from_random_bytes` continues to supply. `tests/all/challenge_client_token.rs` and `tests/all/challenge_password_connector_state.rs` assert a stored password is read back unchanged, never a particular value.

## Steps to Reproduce

1. Open `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs` at line 1612 and read `new_uuid()` plus `id_seed()` (lines 1612-1652): 25 lines deriving 16 unpredictable bytes from `RandomState`, an `AtomicU64`, the clock and a SHA-256 digest.
2. Open `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/pki_message.rs` at lines 395 and 519: the same crate already obtains random bytes with `::aws_lc_rs::rand::fill(&mut …)`.
3. Compare with `src/state.rs:1641-1643`, which justifies the hand-rolled derivation by there being "no RNG crate", and with `Cargo.toml:54` (`aws-lc-rs = "1.19"`), which shows one is already a direct dependency declared partly for "the randomness they are minted from".
4. Observe that both `sha2` (`Cargo.toml:26`) and the two entropy helpers exist solely to serve the second implementation.
