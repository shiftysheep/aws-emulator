Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 0fdc0f5e1e5f9e894858a73298a583e7a9758228

# The randomness census names a 32-byte AES-256 content-encryption key as a width this crate draws, while the only key it draws is the 16-byte AES-128 one its plane seals under

_Filed: 2026-12-28T17:47:48Z_
_Operation: CreateConnector | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0fdc0f5e1e5f9e894858a73298a583e7a9758228`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state/randomness.rs` is documented as "The one place this crate draws unpredictable bytes from", and its case table is introduced as "The widths this crate asks for, plus the degenerate ones around them". One of the widths it names as asked for is "the thirty-two an AES-256 content-encryption key carries", and the row carrying it is labelled `name: "a content-encryption key"`, `width: 32`.

No code path of this crate ever asks for 32 bytes. The content-encryption key the SCEP plane draws is drawn in `pki_message::sealed_envelope`, at the length of `ANSWER_CONTENT_ENCRYPTION`, which is `ID_AES_128_CBC` — i.e. `AES_128_KEY_LEN` = 16 bytes, the same width as an identifier and a sender nonce. `AES_256` appears in this crate only in `content_encryption_algorithm`, which is the reading of an algorithm a DEVICE chose for a request it sends; a key of that width arrives transported in the envelope and is never drawn here.

This is leftover from the repair that moved the answer's seal to AES-128 (fixed issue `20261208T111020Z-pca-connector-scep-createchallenge-wrong-behavior--r3`, "SCEP plane advertises only the AES capability (AES128-CBC) but seals its CertRep under aes256-CBC"): the seal moved, the census of drawn widths did not. The sibling unit test in `pki_message.rs` states exactly the rule this census breaks — it reads the width "through the plane's own reading of the algorithm it seals an answer under, rather than from a number written here" — while `randomness.rs` writes the number, and writes the wrong one. A maintainer reading the census is told this crate draws a 32-byte key for an answer, and would change the seal or the draw to agree with it.

The fix is prose plus (optionally) the row's label/width source; every response and every existing assertion stays exactly as it is.

## Evidence

The census naming a width this crate does not draw — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state/randomness.rs:39-42:
```
    /// The widths this crate asks for, plus the degenerate ones around them: the sixteen
    /// bytes an identifier and a SCEP sender nonce are laid out over, the thirty-two an
    /// AES-256 content-encryption key carries, and a draw of one byte and of none.
    fn cases() -> [Case; 4] {
```
and the row itself, randomness.rs:59-63:
```
            Case {
                name: "a content-encryption key",
                width: 32,
                distinct: true,
            },
```
under the module header, randomness.rs:3-8:
```
//! The one place this crate draws unpredictable bytes from.
//!
//! Everything this service mints that a caller must not be able to guess is drawn here: the
//! connector and challenge ids its ARNs carry, the challenge `Password` a device enrols with
//! ([`super::new_uuid`]), and the sender nonce and content-encryption key its SCEP answers
//! are built with (`crate::service::scep::pki_message`).
```

The only content-encryption key this crate DRAWS, and its width — src/service/scep/pki_message.rs:101-110:
```
/// The content-encryption algorithm this plane seals its own answer under.
...
//  `AES`, "CA supports the AES128-CBC encryption algorithm" (RFC 8894 section 3.5.2,
/// [`super::capabilities`]) ...
const ANSWER_CONTENT_ENCRYPTION: ObjectIdentifier = ID_AES_128_CBC;
```
and src/service/scep/pki_message.rs:520-523:
```
pub(super) fn sealed_envelope(recipient: &Certificate, content: &[u8]) -> Option<Vec<u8>> {
    let (algorithm, key_length) = content_encryption_algorithm(&ANSWER_CONTENT_ENCRYPTION)?;
    let mut key = vec![0u8; key_length];
    crate::state::fill_random(&mut key)?;
```
with src/service/scep/pki_message.rs:603-607 showing which length that is:
```
        ID_AES_128_CBC => Some((&AES_128, AES_128_KEY_LEN)),
        ID_AES_256_CBC => Some((&AES_256, AES_256_KEY_LEN)),
```
(the 256 arm is reached only by `open_envelope`, which READS a request the device encrypted — src/service/scep/pki_message.rs:470 `let (algorithm, _key_length) = content_encryption_algorithm(&content.content_enc_alg.oid)` — never by a draw.)

The sibling test stating the rule the census breaks — src/service/scep/pki_message.rs:684-695:
```
    /// The content-encryption key of an answer is drawn the same way, so two answers sealing
    /// the same content are not sealed under the same key.
    ///
    /// The width is read through the plane's own reading of the algorithm it seals an answer
    /// under, rather than from a number written here.
    #[test]
    fn a_content_encryption_key_is_drawn_fresh_for_every_answer() {
        let Some((_, key_length)) = content_encryption_algorithm(&ANSWER_CONTENT_ENCRYPTION)
        else {
            panic!("the algorithm this plane seals an answer under must be one it implements");
        };
        let mut first = vec![0_u8; key_length];
```

Test coverage: `randomness.rs`'s own `a_draw_fills_exactly_the_width_asked_for_with_bytes_it_did_not_have_before` (randomness.rs:67-105) drives all four rows, so the 32-byte row passes while describing a draw no handler makes; `pki_message.rs`'s `a_content_encryption_key_is_drawn_fresh_for_every_answer` (pki_message.rs:689-710) pins the real width through the constant, and the end-to-end seal is pinned by `tests/all/connector_scep_enrolment.rs`. The operation named here is `CreateConnector` because its handler is the first to reach `state::fill_random` (through `crate::state::new_uuid()` at src/ops/create_connector.rs:430, state.rs:1644-1646) and because it is the operation that mints the connector whose `Endpoint` serves the sealed answers.

## Steps to Reproduce

1. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state/randomness.rs:39-42 — the case table is introduced as "The widths this crate asks for", and lists "the thirty-two an AES-256 content-encryption key carries".
2. Read randomness.rs:59-63 — the row is labelled "a content-encryption key" with `width: 32`.
3. Read src/service/scep/pki_message.rs:110 — `const ANSWER_CONTENT_ENCRYPTION: ObjectIdentifier = ID_AES_128_CBC;` — and pki_message.rs:520-523, where the only content-encryption key this crate draws is `vec![0u8; key_length]` for that constant.
4. Read pki_message.rs:603-607 — that constant maps to `AES_128_KEY_LEN` (16), so the draw is 16 bytes, not 32; the 256 arm is reached only from `open_envelope` (pki_message.rs:470), which reads a key the DEVICE transported rather than drawing one.
5. Grep the crate for a 32-byte draw: `grep -rn "fill_random" src/` yields state.rs:1646 (16 bytes, `new_uuid`), pki_message.rs:399 (16 bytes, `sender_nonce`) and pki_message.rs:523 (`key_length` = 16) — no caller asks for 32.
6. Read pki_message.rs:687-688 — the sibling test says the width is read from the plane's own reading of the algorithm "rather than from a number written here", which is exactly what randomness.rs:41 and :61 do, and with the wrong number.
