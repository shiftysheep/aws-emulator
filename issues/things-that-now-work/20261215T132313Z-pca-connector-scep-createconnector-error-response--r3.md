Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 4019bd7df378585ce685fb0c33f7097a5d594e2a

# The two creates attach different ValidationException.Reason values to the one shared "resource is not ACTIVE" precondition, and each handler's comment states a rule the other breaks

_Filed: 2026-12-15T13:23:13Z_
_Operation: CreateConnector | Class: error-response_

> _Note: this issue was identified against the code base at commit `4019bd7df378585ce685fb0c33f7097a5d594e2a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` declares the "a resource this call names, or references, is not ACTIVE" refusal to be ONE precondition, worded in ONE place (`resources_not_active_message`) so that "the two cannot state one precondition in two sentences". Both `CreateConnector` (over the `CertificateAuthorityArn` it links) and `CreateChallenge` (over the `ConnectorArn` it mints a password under) reach that single builder, and both handler doc comments describe their subject identically as "a not-active reference".

But the two handlers put DIFFERENT values into the `Reason` member of the same `ValidationException` shape for that one precondition: `CreateChallenge` sends `Reason: INVALID_STATE`, `CreateConnector` sends no `Reason` at all. The justification written above `CreateConnector`'s `reason: None` is a rule the crate contradicts in two other places:

* `create_connector.rs` says `ValidationExceptionReason` "carries no value for a REFERENCED resource's status" — yet `create_challenge.rs`, whose own comment calls its subject "a not-active reference" and whose `not_found` doc states explicitly that the call "is not addressed AT that connector" and that "what resolved to nothing is one of its inputs", attaches `INVALID_STATE` to exactly a referenced resource's status;
* the crate's own tag-write suite states the opposite rule outright: "`ValidationExceptionReason` carries `INVALID_STATE` for exactly a call a resource's status does not allow" — which is precisely what a `CreateConnector` refused for a CA in a status other than `ACTIVE` is.

So one condition, worded by one sentence builder, answers two different error payloads depending on which create was called, and the comment defending each side denies the other. A client that branches on `Reason` (the reason the member is modelled as a closed enum) cannot treat the two creates alike. Note that the `CreateConnector` side is the unpinned one: `connector_ca_active_precondition.rs` asserts the status, the message and the builder, but never asserts `Reason`, so nothing in the crate holds `reason: None` in place.

## Evidence

The single shared precondition and its single wording — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1121-1131:
```
/// The sentence a call is refused with when a resource it names, or references, is not in the
/// state that lets it be used: the prefix, the fixed clause `"Resource(s) are not active: "`,
/// the ARN of that resource, and a terminating `.`.
///
/// The one place this service words that refusal, for every operation that has such a
/// precondition — `CreateConnector` over the `CertificateAuthorityArn` it links, and
/// `CreateChallenge` over the connector it mints a password under — so the two cannot state
/// one precondition in two sentences.
pub fn resources_not_active_message(resource_arn: &str) -> String {
```

Side 1 — no `Reason`, with the rule it states — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_connector.rs:536-552:
```
/// Amazon Web Services Private CA holds the certificate authority the request named and
/// reports it in a status other than `ACTIVE` — HTTP 400 `ValidationException`, which this
/// operation models, carrying the sentence this service words a not-active reference with
/// ([`crate::state::resources_not_active_message`]) over the ARN the request supplied.
fn certificate_authority_not_active(certificate_authority_arn: &str) -> CreateConnectorError {
    CreateConnectorErrorModeled::ValidationException(ValidationException {
        message: crate::state::resources_not_active_message(certificate_authority_arn),
        // "The service doesn't return a reason for every validation exception" (`Reason`'s
        // own doc), and `ValidationExceptionReason` carries no value for a REFERENCED
        // resource's status: `INVALID_STATE` is about the connector a call names.
        reason: None,
    })
```

Side 2 — `Reason: INVALID_STATE` for a resource the same handler calls a reference — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:290-301:
```
        // A connector that is not yet serving cannot authenticate a certificate request
        // with a challenge password, so it cannot hand one out either. The refusal is the
        // sentence this service words a not-active reference with
        // (`crate::state::resources_not_active_message`), over the connector the request
        // named.
        if !connector.is_active() {
            return Err(CreateChallengeErrorModeled::ValidationException(ValidationException {
                message: crate::state::resources_not_active_message(&connector_arn),
                reason: Some(crate::state::REASON_INVALID_STATE.to_string()),
            })
```
and the same handler classifying that very ARN as a reference rather than the call's subject — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:366-374:
```
/// The error is the one this service words an unresolvable REFERENCE with
/// ([`crate::state::reference_not_found`]): ... The call is not addressed AT
/// that connector: the resource it is about is the challenge it would have minted, and what
/// resolved to nothing is one of its inputs.
```

The crate's own statement of the opposite rule — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/tag_write_under_teardown.rs:13-14:
```
//! `ValidationExceptionReason` carries `INVALID_STATE` for exactly a call a resource's status
//! does not allow (smithy_query: shape ValidationExceptionReason), ...
```

Test coverage: `tests/all/connector_lifecycle.rs:1688-1748` pins `Reason: "INVALID_STATE"` for the CreateChallenge side; `tests/all/connector_ca_active_precondition.rs:104-126` pins only the 400, the message and the builder for the CreateConnector side and never reads `body["Reason"]`, so the `reason: None` branch is unpinned (a `Reason`-free grep of that file returns nothing).

## Steps to Reproduce

1. Boot the emulator and sign requests for one Region (e.g. eu-west-2).
2. Through Private CA, create a certificate authority and leave it in a status other than ACTIVE (e.g. PENDING_CERTIFICATE), as tests/all/connector_ca_active_precondition.rs does.
3. POST /connectors with {"CertificateAuthorityArn": "<that CA ARN>"} and observe the 400 ValidationException: Message is "Validation error detected: Resource(s) are not active: <arn>." and the body carries NO Reason member.
4. Now create a connector against an ACTIVE CA, do NOT let its CREATING -> ACTIVE transition settle, and POST /challenges with {"ConnectorArn": "<that connector ARN>"}.
5. Observe the 400 ValidationException: the same Message builder ("Validation error detected: Resource(s) are not active: <arn>.") but Reason: "INVALID_STATE".
6. Compare the two bodies: one precondition, one sentence builder (state.rs:1129), two different error payloads — and read the comment at create_connector.rs:546-548 against create_challenge.rs:290-301 and tests/all/tag_write_under_teardown.rs:13-14, which state opposite rules for the same member.
