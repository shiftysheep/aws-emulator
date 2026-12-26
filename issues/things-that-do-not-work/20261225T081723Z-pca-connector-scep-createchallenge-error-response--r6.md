Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: b6d148a4446f9e8809160eab4347bd3ccc2d4fd4

# The region-isolation suite's module doc states the create's 404 names the resource KIND, contradicting its own assertions and state.rs's NotFoundReference rule

_Filed: 2026-12-25T08:17:23Z_
_Operation: CreateChallenge | Class: error-response_

> _Note: this issue was identified against the code base at commit `b6d148a4446f9e8809160eab4347bd3ccc2d4fd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` fixes one rule for the word a `ResourceNotFoundException` of this service carries: a call ADDRESSED AT a resource names that resource's KIND (`Connector`/`Challenge`), while a create that merely REFERENCES a resource from a member of its own body names the MEMBER (`ConnectorArn` / `CertificateAuthorityArn`). `CreateChallenge`'s handler implements exactly that — it builds its 404 through `reference_not_found(NotFoundReference::ConnectorArn, ...)`, so both the `Message` opener and `ResourceType` read `ConnectorArn`.

The module doc of `tests/all/region_isolation.rs` — the suite that is this crate's end-to-end statement of the regional rule across every ARN-identifying operation — states the OPPOSITE for the create half: it says a create handed a foreign-Region ARN as a reference answers "that same 404, naming that same kind in its sentence and in that field", i.e. the resource KIND. The very same file then asserts the member name (`state::NOT_FOUND_CONNECTOR_ARN`) for `CreateChallenge`, and carries an inline comment 20 lines later that states the member rule correctly. So one file holds both halves of the contradiction, and its headline statement of the rule is the one that is wrong.

Nothing on the wire is wrong today — the handler and the assertions agree. The defect is that the suite's own stated rule denies the rule its assertions and `state.rs` hold, which is precisely the drift this crate has already had to fix repeatedly on this member (see the fixed issues on `ResourceNotFoundException$ResourceType`): a maintainer extending the suite from its doc would assert the kind for a create and reintroduce the divergence. Fixing it changes prose only; every response and every existing assertion stays as it is.

## Evidence

The rule the crate states, with the create's word spelled out — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:1014-1026:
```
/// The REFERENCE a `ResourceNotFoundException` of this service names when the call carried
/// the identifier in one of its own input MEMBERS: that member's name, which is the one word
/// such a refusal's `Message` opens with and its `ResourceType` carries
/// ([`reference_not_found`]).
///
/// RECORDED, and the counterpart of [`ResourceKind`]: a call ADDRESSED AT a resource of this
/// service names that resource's KIND (`Connector was not found: <arn>.`), while a create that
/// merely REFERENCES one from a member of its body names the MEMBER — `ConnectorArn was not
/// found: <arn>.` for the challenge create, ...
```

The handler that implements it — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/create_challenge.rs:372-378:
```
fn not_found(connector_arn: &str) -> CreateChallengeError {
    CreateChallengeErrorModeled::ResourceNotFoundException(crate::state::reference_not_found(
        crate::state::NotFoundReference::ConnectorArn,
        connector_arn,
    ))
    .into()
}
```

The suite's module doc, stating the opposite — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/region_isolation.rs:9-17:
```
//! therefore neither lists nor resolves it: the listing omits it, and every operation that
//! identifies it by ARN answers as though it did not exist — a read with
//! `ResourceNotFoundException` (HTTP 404) carrying that ARN as `ResourceId` and the kind of
//! resource it was asked about as `ResourceType`, a create handed that ARN as a reference
//! with that same 404, naming that same kind in its sentence and in that field, the missing
//! resource being that same connector, ...
```

The same file's assertions and inline comment, stating the member rule — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/region_isolation.rs:427-446:
```
        let refused_create = create_challenge(&router, foreign, &connector_arn).await;
        assert_not_found(
            &refused_create,
            case,
            "CreateChallenge",
            &connector_arn,
            state::NOT_FOUND_CONNECTOR_ARN,
        );
        // The create was handed that ARN as a REFERENCE in a member of its own body, and the
        // reads above were addressed at the connector: so the create names that MEMBER, in its
        // sentence and in the value a client branches on, where the reads name the resource's
        // kind.
        assert!(
            refused_create
                .message()
                .starts_with(&format!("{} was not found: ", state::NOT_FOUND_CONNECTOR_ARN)),
```

Test coverage of the behaviour (all of it agreeing with `state.rs`, none with the module doc): `tests/all/region_isolation.rs:427-446`; `tests/all/not_found_subject_vocabulary.rs:366-392` (`expected_word_of` maps `Call::CreateChallenge => MEMBER_CONNECTOR_ARN`, `Call::CreateConnector => MEMBER_CERTIFICATE_AUTHORITY_ARN`); `tests/all/resource_not_found_message.rs:583-626`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/region_isolation.rs:9-17 — the suite's statement of the rule says a create handed a foreign-Region connector ARN answers a 404 'naming that same kind in its sentence and in that field'.
2. Read the same file at lines 427-446 — the suite asserts `state::NOT_FOUND_CONNECTOR_ARN` (the MEMBER name `ConnectorArn`) as `ResourceType` and as the sentence opener for `CreateChallenge`, and the inline comment there states the member rule.
3. Read src/state.rs:1014-1026 and src/ops/create_challenge.rs:372-378 — the production rule and its implementation also name the MEMBER, not the kind.
4. Boot the emulator, create a connector signed for eu-west-2, then POST /challenges signed for us-east-1 with that `ConnectorArn`: the 404 body carries `ResourceType: "ConnectorArn"` and `Message: "ConnectorArn was not found: <arn>."`, i.e. the member — which the suite's own module doc says will be the kind `Connector`.
