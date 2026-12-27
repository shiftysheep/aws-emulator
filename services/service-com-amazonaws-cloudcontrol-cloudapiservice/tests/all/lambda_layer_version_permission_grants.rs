// SPDX-License-Identifier: CC0-1.0

//! `AWS::Lambda::LayerVersionPermission` as Cloud Control API acts on it: one statement of a
//! layer version's resource-based policy, in the AWS Lambda service that holds that policy.
//!
//! A grant has no existence apart from the layer version it is on, so two things follow and
//! both are driven here. The resource a create makes is a statement AWS Lambda's own
//! `GetLayerVersionPolicy` reports, not a record of this service; and the primary identifier
//! the create answers with NAMES that grant — the layer version's ARN and the statement id,
//! joined by `#` — which is the handle `GetResource` and `DeleteResource` take back.
//!
//! The suites drive both sides the way a client does: AWS Lambda's own REST surface
//! (`PublishLayerVersion`, `GetLayerVersionPolicy`) for the owning service, and this service's
//! own wire for the Cloud Control calls.

use serde_json::{json, Value};

use crate::emulator::{code, message, text, Emulator};

/// The type under test.
const TYPE_NAME: &str = "AWS::Lambda::LayerVersionPermission";

/// The properties the type's schema declares: the read-only `Id` its `primaryIdentifier`
/// points at, and the four a desired state states a grant with.
const ID: &str = "Id";
const LAYER_VERSION_ARN: &str = "LayerVersionArn";
const ACTION: &str = "Action";
const PRINCIPAL: &str = "Principal";
const ORGANIZATION_ID: &str = "OrganizationId";

/// The only action a layer-version grant may allow: the owning service's `Action` member is
/// `@pattern ^lambda:GetLayerVersion$`
/// (`smithy_query(query="operation",operation="AddLayerVersionPermission")` of the `lambda`
/// model), so it is a constant of this suite rather than something a case varies.
const GET_LAYER_VERSION: &str = "lambda:GetLayerVersion";

/// The character the grant's `Id` joins the layer version ARN and the statement id with.
const STATEMENT_DELIMITER: char = '#';

/// The status this service answers a not-found refusal with — the recorded wire status for
/// every shape this model annotates `@httpError 404`, which `not_found_refusal_status` is the
/// suite that holds it to.
const NOT_FOUND_STATUS: u16 = 400;

/// Publish one version of `layer` and answer its `LayerVersionArn`, as AWS Lambda's own
/// `PublishLayerVersion` reports it.
///
/// The archive content is irrelevant to a permission; only its presence makes a version, and
/// it differs per call so no two versions share a digest.
async fn publish_version(emulator: &Emulator, layer: &str, seed: u8) -> String {
    let bytes: Vec<u8> = (0..64_u8).map(|byte| byte.wrapping_add(seed)).collect();
    let published = emulator
        .lambda_ok(
            "POST",
            &format!("/2018-10-31/layers/{layer}/versions"),
            Some(&json!({ "Content": { "ZipFile": aws_smithy_types::base64::encode(&bytes) } })),
        )
        .await;
    text(&published, "LayerVersionArn")
}

/// The policy document AWS Lambda holds for the layer version `version_arn` names, as
/// `(status, statements)`: the statements it carries, or none at all where that service
/// reports no policy.
async fn policy_statements(emulator: &Emulator, version_arn: &str) -> (u16, Vec<Value>) {
    let (layer_arn, version) = version_arn
        .rsplit_once(':')
        .expect("a layer version ARN carries its version number");
    let (status, body) = emulator
        .lambda(
            "GET",
            &format!("/2018-10-31/layers/{layer_arn}/versions/{version}/policy"),
            None,
        )
        .await;
    let statements = serde_json::from_str::<Value>(&text(&body, "Policy"))
        .ok()
        .and_then(|document| document["Statement"].as_array().cloned())
        .unwrap_or_default();
    (status, statements)
}

/// The statement AWS Lambda's policy for `version_arn` holds under `statement_id`.
async fn policy_statement(emulator: &Emulator, version_arn: &str, statement_id: &str) -> Value {
    let (status, statements) = policy_statements(emulator, version_arn).await;
    assert_eq!(
        status, 200,
        "layer version {version_arn:?}: expected AWS Lambda to report its policy, got {status}"
    );
    statements
        .into_iter()
        .find(|statement| statement["Sid"].as_str() == Some(statement_id))
        .unwrap_or(Value::Null)
}

/// The statement id the grant `identifier` names, for an identifier that names the layer
/// version `version_arn` — which is what every assertion about a grant starts from.
fn statement_id_of(case: &str, identifier: &str, version_arn: &str) -> String {
    let expected_prefix = format!("{version_arn}{STATEMENT_DELIMITER}");
    assert!(
        identifier.starts_with(&expected_prefix),
        "case {case:?}: expected the grant's identifier to begin with {expected_prefix:?}, got \
         {identifier:?}"
    );
    let statement_id = identifier[expected_prefix.len()..].to_string();
    assert!(
        !statement_id.is_empty()
            && statement_id
                .chars()
                .all(|character| character.is_ascii_alphanumeric()
                    || character == '-'
                    || character == '_'),
        "case {case:?}: expected the identifier to carry a statement id after the layer \
         version ARN, got {statement_id:?}"
    );
    statement_id
}

/// One case: a grant made on a published layer version.
#[derive(Debug, Clone)]
struct Grant {
    /// What the case is about.
    case: &'static str,
    /// The layer the version is published under.
    layer: &'static str,
    /// How many versions to publish, so the row addresses the last of them.
    versions: u8,
    /// The `Principal` the desired state states.
    principal: &'static str,
    /// The `OrganizationId` the desired state states, where it states one.
    organization_id: Option<&'static str>,
    /// The principal the layer version's own policy statement then carries, as the policy
    /// language renders it.
    rendered_principal: Value,
}

/// A create of a grant reports an identifier that NAMES the layer version it is on, adds
/// exactly that statement to the layer version's own policy, and reads back under that same
/// identifier.
///
/// The rows differ along what the rule generalises over: the layer the version belongs to, the
/// version number the ARN carries, and the principal the grant is made to — a single account,
/// every account of one organization, and another account entirely.
#[tokio::test]
async fn a_grants_identifier_names_the_layer_version_it_is_on() {
    let emulator = Emulator::with_lambda();
    let rows = [
        Grant {
            case: "a grant to one account on the first version of a layer",
            layer: "shared-utilities",
            versions: 1,
            principal: "123456789012",
            organization_id: None,
            rendered_principal: json!({ "AWS": "arn:aws:iam::123456789012:root" }),
        },
        Grant {
            case: "a grant to every account of an organization on a later version",
            layer: "org_wide-layer",
            versions: 3,
            principal: "*",
            organization_id: Some("o-abcdefghij"),
            rendered_principal: json!("*"),
        },
        Grant {
            case: "a grant to another account on the second version of a layer",
            layer: "partner-layer",
            versions: 2,
            principal: "210987654321",
            organization_id: None,
            rendered_principal: json!({ "AWS": "arn:aws:iam::210987654321:root" }),
        },
    ];
    for row in rows {
        let case = row.case;
        let mut version_arn = String::new();
        for seed in 0..row.versions {
            version_arn = publish_version(&emulator, row.layer, seed).await;
        }
        assert!(
            version_arn.ends_with(&format!(":{}", row.versions)),
            "case {case:?}: expected AWS Lambda to publish version {} of the layer, got \
             {version_arn:?}",
            row.versions
        );

        let mut desired = json!({
            LAYER_VERSION_ARN: version_arn,
            ACTION: GET_LAYER_VERSION,
            PRINCIPAL: row.principal,
        });
        if let Some(organization) = row.organization_id {
            desired[ORGANIZATION_ID] = json!(organization);
        }
        let identifier = emulator.provision(TYPE_NAME, &desired).await;
        let statement_id = statement_id_of(case, &identifier, &version_arn);

        // The grant is BACKED: the statement the create reports is one AWS Lambda's own read
        // of the layer version's policy holds, under that same id.
        let statement = policy_statement(&emulator, &version_arn, &statement_id).await;
        for (member, expected) in [
            ("Effect", json!("Allow")),
            ("Action", json!(GET_LAYER_VERSION)),
            ("Resource", json!(version_arn)),
            ("Principal", row.rendered_principal.clone()),
        ] {
            assert_eq!(
                statement.get(member),
                Some(&expected),
                "case {case:?}: expected the layer version's policy statement to carry \
                 {member} as {expected:?}, got {:?}",
                statement.get(member)
            );
        }
        assert_eq!(
            statement
                .pointer("/Condition/StringEquals/aws:PrincipalOrgID")
                .and_then(Value::as_str),
            row.organization_id,
            "case {case:?}: expected the statement's organization condition to be {:?}, got \
             {statement:?}",
            row.organization_id
        );

        // ...and it reads back through this service under the identifier the create reported.
        let reported = emulator.properties(TYPE_NAME, &identifier).await;
        for (property, expected) in [
            (ID, identifier.clone()),
            (LAYER_VERSION_ARN, version_arn.clone()),
            (ACTION, GET_LAYER_VERSION.to_string()),
            (PRINCIPAL, row.principal.to_string()),
        ] {
            assert_eq!(
                reported.get(property).and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case:?}: expected the read to report {property} as {expected:?}, got \
                 {:?}",
                reported.get(property)
            );
        }
        assert_eq!(
            reported.get(ORGANIZATION_ID).and_then(Value::as_str),
            row.organization_id,
            "case {case:?}: expected the read to report {ORGANIZATION_ID} as {:?}, got {:?}",
            row.organization_id,
            reported.get(ORGANIZATION_ID)
        );
    }
}

/// Two grants on ONE layer version answer to two identifiers, each naming that version and its
/// own statement — and a delete takes out exactly the statement its identifier names.
#[tokio::test]
async fn each_grant_on_one_layer_version_answers_to_its_own_identifier() {
    let emulator = Emulator::with_lambda();
    let version_arn = publish_version(&emulator, "two-grants", 0).await;
    let mut identifiers = Vec::new();
    for principal in ["123456789012", "210987654321"] {
        let identifier = emulator
            .provision(
                TYPE_NAME,
                &json!({
                    LAYER_VERSION_ARN: version_arn,
                    ACTION: GET_LAYER_VERSION,
                    PRINCIPAL: principal,
                }),
            )
            .await;
        identifiers.push((principal, identifier));
    }
    let statements: Vec<(&str, String)> = identifiers
        .iter()
        .map(|(principal, identifier)| {
            (
                *principal,
                statement_id_of(principal, identifier, &version_arn),
            )
        })
        .collect();
    assert_ne!(
        statements[0].1, statements[1].1,
        "case \"two grants on one layer version\": expected each grant its own statement id, \
         got {statements:?}"
    );
    let (_, held) = policy_statements(&emulator, &version_arn).await;
    assert_eq!(
        held.len(),
        2,
        "case \"two grants on one layer version\": expected the policy to hold both \
         statements, got {held:?}"
    );

    // The delete takes out the statement its identifier names and leaves the other where it
    // was.
    let (removed, kept) = (&identifiers[0], &identifiers[1]);
    emulator.delete_and_settle(TYPE_NAME, &removed.1).await;
    let (status, remaining) = policy_statements(&emulator, &version_arn).await;
    assert_eq!(
        status, 200,
        "case \"a deleted grant\": expected the layer version to keep its policy, got {status}"
    );
    let remaining_ids: Vec<Option<&str>> = remaining
        .iter()
        .map(|statement| statement["Sid"].as_str())
        .collect();
    assert_eq!(
        remaining_ids,
        vec![Some(statements[1].1.as_str())],
        "case \"a deleted grant\": expected only the other grant's statement to remain, got \
         {remaining:?}"
    );
    let (status, body) = emulator.get(TYPE_NAME, &removed.1).await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case \"a deleted grant\": expected the removed grant to read as not found, got \
         {status} with body {body:?}"
    );
    assert!(
        code(&body).contains("ResourceNotFoundException"),
        "case \"a deleted grant\": expected ResourceNotFoundException, got {:?}",
        code(&body)
    );
    let (status, body) = emulator.get(TYPE_NAME, &kept.1).await;
    assert_eq!(
        status, 200,
        "case \"the grant that was kept\": expected it to still read back, got {status} with \
         body {body:?}"
    );
}

/// The type's provider declares no UPDATE handler, so a patch of a grant is refused with the
/// modelled `UnsupportedActionException` naming the type and the action — and the layer
/// version's policy keeps the statement the refused call named.
#[tokio::test]
async fn a_grant_cannot_be_patched_and_the_policy_keeps_its_statement() {
    let emulator = Emulator::with_lambda();
    let version_arn = publish_version(&emulator, "unpatchable", 0).await;
    let identifier = emulator
        .provision(
            TYPE_NAME,
            &json!({
                LAYER_VERSION_ARN: version_arn,
                ACTION: GET_LAYER_VERSION,
                PRINCIPAL: "123456789012",
            }),
        )
        .await;
    let statement_id = statement_id_of("a grant that cannot be patched", &identifier, &version_arn);

    // The rows differ along what the patch asks for: another principal, another action, and a
    // property of the grant removed entirely.
    let patches = [
        (
            "a patch of the principal",
            json!([{ "op": "replace", "path": "/Principal", "value": "210987654321" }]),
        ),
        (
            "a patch of the action",
            json!([{ "op": "replace", "path": "/Action", "value": GET_LAYER_VERSION }]),
        ),
        (
            "a patch removing the organization",
            json!([{ "op": "remove", "path": "/OrganizationId" }]),
        ),
    ];
    for (case, patch) in patches {
        let (status, body) = emulator.update(TYPE_NAME, &identifier, &patch, None).await;
        crate::unsupported_actions::assert_unsupported(status, &body, TYPE_NAME, "UPDATE", case);
        let statement = policy_statement(&emulator, &version_arn, &statement_id).await;
        assert_eq!(
            statement["Principal"],
            json!({ "AWS": "arn:aws:iam::123456789012:root" }),
            "case {case:?}: expected the refused patch to leave the statement as it was, got \
             {statement:?}"
        );
    }
}

/// A grant the owning service will not make is a request that FAILS carrying that service's
/// own verdict, and a desired state the type's schema refuses is turned back at the front
/// door.
#[tokio::test]
async fn a_grant_the_owning_service_refuses_is_reported_as_its_own_verdict() {
    let emulator = Emulator::with_lambda();
    let version_arn = publish_version(&emulator, "refusals", 0).await;

    // The rows differ along which layer version the grant names: a version of a layer nothing
    // published, and a version number past the ones that were.
    let absent = [
        (
            "a layer this account never published",
            "arn:aws:lambda:us-east-1:000000000000:layer:never-published:1".to_string(),
        ),
        (
            "a version past the ones published",
            format!("{}:9", version_arn.rsplit_once(':').expect("a version").0),
        ),
    ];
    for (case, names) in absent {
        let accepted = emulator
            .create_ok(
                TYPE_NAME,
                &json!({
                    LAYER_VERSION_ARN: names,
                    ACTION: GET_LAYER_VERSION,
                    PRINCIPAL: "123456789012",
                }),
                None,
            )
            .await;
        let settled = emulator.terminal(&text(&accepted, "RequestToken")).await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            "FAILED",
            "case {case:?}: expected the create to fail, got {settled:?}"
        );
        assert_eq!(
            text(&settled, "ErrorCode"),
            "NotFound",
            "case {case:?}: expected the owning handler's not-found verdict, got {settled:?}"
        );
    }

    // ...and a model the type's schema will not take is refused synchronously: every one of
    // `Action`, `LayerVersionArn` and `Principal` is `required`, so a model missing one
    // describes no grant at all.
    for property in [ACTION, LAYER_VERSION_ARN, PRINCIPAL] {
        let mut desired = json!({
            LAYER_VERSION_ARN: version_arn,
            ACTION: GET_LAYER_VERSION,
            PRINCIPAL: "123456789012",
        });
        desired
            .as_object_mut()
            .expect("a model of properties")
            .remove(property);
        let (status, body) = emulator.create(TYPE_NAME, &desired, None).await;
        assert_eq!(
            status, 400,
            "case {property:?}: expected HTTP 400 for a model missing it, got {status} with \
             body {body:?}"
        );
        assert!(
            code(&body).contains("ValidationException"),
            "case {property:?}: expected ValidationException, got {:?}",
            code(&body)
        );
        assert_eq!(
            message(&body),
            format!("Model validation failed (#: required key [{property}] not found)"),
            "case {property:?}: expected the validator's own diagnostic, got {:?}",
            message(&body)
        );
    }

    // A create whose ProgressEvent was answered is one this service reports under a request
    // token either way, so the refusals above left nothing half-created: the policy of the
    // layer version that DOES exist still holds no statement.
    let (status, statements) = policy_statements(&emulator, &version_arn).await;
    assert!(
        statements.is_empty(),
        "case \"a layer version no grant was made on\": expected its policy to hold no \
         statement, got {status} with {statements:?}"
    );
}
