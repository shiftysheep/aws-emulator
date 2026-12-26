Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 18dcc95fedc9432bbe7384831b02e60192425614

# CreateConnector's not-found doc states ResourceType is `CertificateAuthority` and "never the name of the request member", while the builder it wraps produces `CertificateAuthorityArn`

_Filed: 2026-12-25T21:40:28Z_
_Operation: CreateConnector | Class: error-response_

> _Note: this issue was identified against the code base at commit `18dcc95fedc9432bbe7384831b02e60192425614`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/ops/create_connector.rs` documents its own `certificate_authority_not_found` helper as answering the 404 with the resource TYPE word `CertificateAuthority`, and goes on to forbid the other possibility in as many words: "what it is never is the name of the request member the ARN arrived in". The three lines of code directly beneath that doc call `crate::state::certificate_authority_not_found`, which is `reference_not_found(NotFoundReference::CertificateAuthorityArn, ...)` — i.e. it puts exactly the member name `CertificateAuthorityArn` both at the head of the `Message` and into `ResourceType`. So the handler's own doc denies the rule the code under it implements.

Which side is authoritative is not in doubt: `state.rs` states the member rule for a create's reference, the sibling handler `create_challenge.rs` documents the member rule for its own 404 correctly, and the crate's tests assert the member name for both creates. Nothing on the wire is wrong today, and the fix must change prose only: every response and every existing assertion stays exactly as it is.

The defect is that the one handler whose doc a maintainer reads before touching this path states the opposite of the implemented rule, on a member this crate has already had to repair repeatedly (see the fixed issues on `ResourceNotFoundException$ResourceType`). A maintainer who trusts the doc would change the builder back to a resource-type word and break the pinned assertions.

## Evidence

The handler doc, stating the resource TYPE word and forbidding the member name — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_connector.rs:527-543:
```
/// Amazon Web Services Private CA holds no certificate authority under the ARN the request
/// named — HTTP 404 `ResourceNotFoundException`, which this operation models, worded the way
/// this service words a missing certificate authority
/// ([`crate::state::certificate_authority_not_found`]): the supplied ARN as `ResourceId`, and
/// the TYPE of the resource that ARN identifies — `CertificateAuthority`, as Private CA's own
/// ARNs spell it — both opening the sentence and carried as `ResourceType`, so a client that
/// parses the `Message` and one that branches on the field are told the same thing.
///
/// The resource that was not found belongs to that service, not to this one, so the word is
/// neither of this service's two resource kinds; what it is never is the name of the request
/// member the ARN arrived in, `ResourceType` being a resource type rather than a parameter.
fn certificate_authority_not_found(certificate_authority_arn: &str) -> CreateConnectorError {
    CreateConnectorErrorModeled::ResourceNotFoundException(
        crate::state::certificate_authority_not_found(certificate_authority_arn),
    )
    .into()
}
```

The builder it calls, producing the member name — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1108-1118:
```
/// The `ResourceNotFoundException` answered for a `CertificateAuthorityArn` that Amazon Web
/// Services Private CA holds no certificate authority under: that ARN as `ResourceId`, and the
/// member it arrived in ([`NOT_FOUND_CERTIFICATE_AUTHORITY_ARN`]) both as the word the `Message`
/// opens with and as the `ResourceType`.
...
pub fn certificate_authority_not_found(resource_arn: &str) -> ResourceNotFoundException {
    reference_not_found(NotFoundReference::CertificateAuthorityArn, resource_arn)
}
```
with services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:133-134:
```
pub const NOT_FOUND_CERTIFICATE_AUTHORITY_ARN: &str =
    NotFoundReference::CertificateAuthorityArn.as_str();
```
and services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1045-1046: `Self::CertificateAuthorityArn => "CertificateAuthorityArn",`.

The sibling handler documenting the same shared rule the other way round — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:365-370:
```
/// The connector arrived as a REFERENCE in this call's body, so the refusal names the MEMBER
/// that carried it ([`crate::state::reference_not_found`]): the supplied ARN as `ResourceId`,
/// and `ConnectorArn` both opening the sentence and carried as the value a client branches on
```

Test coverage pinning the implemented behaviour (all of it agreeing with the code, none with the create_connector.rs doc): tests/all/not_found_subject_vocabulary.rs:357-361 (`assert_eq!(resource_type, MEMBER_CERTIFICATE_AUTHORITY_ARN, "...a certificate authority is named by the member a create carries it in...")`), tests/all/not_found_subject_vocabulary.rs:370-373 (`Call::CreateConnector => MEMBER_CERTIFICATE_AUTHORITY_ARN.to_string()`), tests/all/not_found_subject_vocabulary.rs:40 (`const MEMBER_CERTIFICATE_AUTHORITY_ARN: &str = "CertificateAuthorityArn";`), tests/all/resource_not_found_message.rs:45-47, tests/all/error_resource_type_vocabulary.rs:369, tests/all/create_reference_taken_away.rs:275-278.

## Steps to Reproduce

1. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_connector.rs:527-537 — the doc says the 404's `ResourceType` and sentence opener are `CertificateAuthority`, and that the word is 'never ... the name of the request member the ARN arrived in'.
2. Read the three lines it documents, create_connector.rs:538-543 — they call `crate::state::certificate_authority_not_found`.
3. Read src/state.rs:1116-1118, src/state.rs:133-134 and src/state.rs:1045-1046 — that builder is `reference_not_found(NotFoundReference::CertificateAuthorityArn, ...)`, whose word is the string "CertificateAuthorityArn", the member name the doc forbids.
4. Boot the emulator and POST /connectors with a `CertificateAuthorityArn` matching the member's pattern that AWS Private CA holds no CA under: the 404 body carries `ResourceType: "CertificateAuthorityArn"` and `Message: "CertificateAuthorityArn was not found: <arn>."` — the member name, not the `CertificateAuthority` the handler's own doc announces.
5. Read tests/all/not_found_subject_vocabulary.rs:357-373 — the suite asserts exactly that member name, so the code is pinned and the doc is the side that is wrong.
