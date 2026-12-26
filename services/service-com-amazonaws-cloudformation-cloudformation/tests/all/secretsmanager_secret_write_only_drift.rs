// SPDX-License-Identifier: CC0-1.0

//! What a drift read reports for a secret a stack owns, end to end over the wire each service
//! speaks.
//!
//! RULE under test: **a property a resource type's schema marks WRITE-ONLY is in NEITHER side
//! of a drift report** — it is an input a create and an update carry and no read of the
//! resource ever answers, so there is nothing to compare it against. For an
//! `AWS::SecretsManager::Secret` those properties are the two forms a declaration states the
//! secret's VALUE in (`SecretString` and `GenerateSecretString`, the type's own
//! `writeOnlyProperties`), so a secret whose `Description` was changed outside the stack is
//! reported `MODIFIED` on that description ALONE: the two property sets differ only in it.
//!
//! Why it matters: a drift gate over any stack that owns a secret would otherwise report
//! spurious drift on the secret's value — a difference that is only the property's one-way
//! nature — and the report would publish the template's write-only material, a secret's own
//! value among it, in a comparison a client reads.
//!
//! The rows differ along what the rule generalises over: WHICH write-only form the declaration
//! states — the value itself, and the generation the owning service draws one from — beside
//! the properties a read of the secret does report. The control row is the secret nothing
//! changed, which is `IN_SYNC` with the same projection.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{call, create_stack, member, router, settled_stack, xml_text};
use crate::stack_owned_secret_teardown::secretsmanager;

/// The logical id every row declares its one secret under.
const DECLARED: &str = "Secret";

/// The status a stack settles in once the secret is created.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The two resource-level drift statuses the rows settle on.
const MODIFIED: &str = "MODIFIED";
const IN_SYNC: &str = "IN_SYNC";

/// The properties the type's schema marks write-only, which no side of the report may carry.
///
/// Catalog source: the `writeOnlyProperties` of the `AWS::SecretsManager::Secret` resource
/// provider schema, with the `/properties/` prefix of each pointer dropped.
const WRITE_ONLY: &[&str] = &["SecretString", "GenerateSecretString"];

/// One row: the value form its declaration states, and whether the secret is changed out of
/// band before the check.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The value form the declaration states, as the property it is declared under.
    value_form: fn() -> Value,
    /// The description the row changes the secret to outside the stack, or `None` for the row
    /// that changes nothing.
    changed_description: Option<&'static str>,
    /// The resource-level drift status the check must report.
    status: &'static str,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The recorded shape: the value stated outright, with the description drifted.
            case: "a secret stating its value, whose description drifted",
            stack: "sm-drift-secret-string",
            value_form: || json!({"SecretString": "a-plain-text-value"}),
            changed_description: Some("edited outside the stack"),
            status: MODIFIED,
        },
        Row {
            case: "a secret whose value the owning service generates",
            stack: "sm-drift-generated",
            value_form: || {
                json!({"GenerateSecretString": {
                    "SecretStringTemplate": "{\"username\":\"admin\"}",
                    "GenerateStringKey": "password",
                    "PasswordLength": 24,
                }})
            },
            changed_description: Some("edited outside the stack"),
            status: MODIFIED,
        },
        Row {
            // The control: nothing changed, so the resource is in sync — and the projection is
            // the same one.
            case: "a secret nothing changed",
            stack: "sm-drift-in-sync",
            value_form: || json!({"SecretString": "a-plain-text-value"}),
            changed_description: None,
            status: IN_SYNC,
        },
    ]
}

/// The description every row's secret is declared with.
const DECLARED_DESCRIPTION: &str = "the credential the probe reads";

/// The row's declaration, as the template body the deployment states.
fn template(row: &Row) -> String {
    let mut properties = json!({
        "Name": format!("{}-secret", row.stack),
        "Description": DECLARED_DESCRIPTION,
        "Tags": [{"Key": "env", "Value": "staging"}],
    });
    for (property, value) in (row.value_form)()
        .as_object()
        .expect("the declared value form")
    {
        properties[property] = value.clone();
    }
    json!({
        "Resources": {
            DECLARED: {
                "Type": "AWS::SecretsManager::Secret",
                "Properties": properties,
            }
        }
    })
    .to_string()
}

/// `DetectStackResourceDrift` for the declared secret.
async fn detect(router: &MultiServiceRouter, stack: &str) -> (u16, String) {
    call(
        router,
        "DetectStackResourceDrift",
        &[
            member("StackName", stack),
            member("LogicalResourceId", DECLARED),
        ],
    )
    .await
}

/// One reported property set as the document it is.
fn document(case: &str, tag: &str, body: &str) -> Value {
    let text = xml_text(body, tag)
        .unwrap_or_else(|| panic!("case {case:?}: expected {tag} to be reported, got {body}"));
    serde_json::from_str(&text).unwrap_or_else(|error| {
        panic!("case {case:?}: expected {tag} to be a JSON document, got {text:?}: {error}")
    })
}

/// The property names one reported set carries, in order.
fn property_names(document: &Value) -> Vec<String> {
    document
        .as_object()
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_write_only_property_is_in_neither_side_of_the_drift_report() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own deployment, not what
        // another row left behind.
        let router = router();
        let (code, body) = create_stack(&router, row.stack, &template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(CREATE_COMPLETE),
            "case {case:?}: expected the declared secret to be created, got {settled}"
        );
        let secret = crate::harness::physical_resource_id(&router, case, row.stack, DECLARED).await;

        // The out-of-band change, made through the owning service's own wire.
        if let Some(description) = row.changed_description {
            let (code, answered) = secretsmanager(
                &router,
                "UpdateSecret",
                &json!({
                    "SecretId": secret,
                    "ClientRequestToken": "0123456789abcdef0123456789abcdef",
                    "Description": description,
                }),
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: changing the description outside the stack must answer 200, got \
                 {code} {answered}"
            );
        }

        let (code, body) = detect(&router, row.stack).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DetectStackResourceDrift must answer 200, got {code} {body}"
        );
        assert_eq!(
            xml_text(&body, "StackResourceDriftStatus").as_deref(),
            Some(row.status),
            "case {case:?}: expected the resource to be reported {:?}, got {body}",
            row.status
        );

        let expected = document(case, "ExpectedProperties", &body);
        let actual = document(case, "ActualProperties", &body);
        for property in WRITE_ONLY {
            assert!(
                expected.get(property).is_none(),
                "case {case:?}: expected the write-only {property} to be in no side of the \
                 report, got ExpectedProperties {expected}"
            );
            assert!(
                actual.get(property).is_none(),
                "case {case:?}: expected the write-only {property} to be in no side of the \
                 report, got ActualProperties {actual}"
            );
        }
        // ...and what the two sides DO disagree about is the description alone, which is a
        // property a read of the secret answers.
        let differences: Vec<(String, String)> = crate::harness::xml_blocks(&body, "member")
            .into_iter()
            .filter_map(|difference| {
                Some((
                    xml_text(&difference, "PropertyPath")?,
                    xml_text(&difference, "DifferenceType").unwrap_or_default(),
                ))
            })
            .collect();
        match row.changed_description {
            Some(_) => assert_eq!(
                differences,
                vec![("/Description".to_string(), "NOT_EQUAL".to_string())],
                "case {case:?}: expected the drifted description alone, got {differences:?} in \
                 {body}"
            ),
            None => assert!(
                differences.is_empty(),
                "case {case:?}: expected an in-sync resource to name no difference, got \
                 {differences:?}"
            ),
        }
        assert!(
            property_names(&expected).contains(&"Description".to_string()),
            "case {case:?}: expected the description to be compared, got {expected}"
        );
    }
}
