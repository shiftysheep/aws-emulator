// SPDX-License-Identifier: CC0-1.0

//! The document parameter a State Manager association's OWN identity is reserved for.
//!
//! RULE under test, one level more general than the one document the recording used: a document
//! State Manager applies may declare a parameter that stands for the association applying it —
//! the one named `AssociationId` — and that parameter is the SERVICE's to fill. The runtime
//! configuration every read of the association reports
//! (`smithy_query(query="doc",shape="CreateAssociationRequest",member="Parameters")` — "the
//! parameters for the runtime configuration of the document") binds it to the id the association
//! is held under, rather than to the default the document declares for it or to any value the
//! call supplied, so a document that reports what it did under the association that asked for it
//! names the association it is really running for. Only a document that DECLARES that parameter
//! has one bound: an association of a document that says nothing about its own id carries no
//! such parameter.
//!
//! The value is PERSISTED with the version rather than projected by a read, so the create's own
//! answer, `DescribeAssociation`, an update's answer and every row of `ListAssociationVersions`
//! report the one value.
//!
//! RECORDED BEHAVIOUR this is read from (corpus `simparity-wire-aws-v1`, fixtures
//! `ssm-create-association-compliance-enum-edges` steps `task#4` and `task#5`, and
//! `ssm-update-association-compliance-enum-edges` steps `task#6` and `task#8`): every read of an
//! association created against a document declaring that parameter reports its single value as
//! that association's own `AssociationId`.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — through the harness in
//! `all/state_manager_associations.rs`; nothing reaches into the state struct, so a value that
//! is not computed from the persisted association cannot pass.
//!
//! The rows differ along what the rule generalises over: whether the document declares the
//! parameter at all, the default it declares for it (none stated, empty, a value of its own),
//! what the create supplies for it (nothing, another value), how many other parameters stand
//! beside it, and the targeting form the association was created with.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::state_manager_associations::{call, created, described, service, NODE};

/// The name of the document parameter the service fills with the association's own id.
const OWN_ID: &str = "AssociationId";

/// A `Command` document declaring `parameters`, in the schema the command-document reference
/// documents for an `aws:runShellScript` step.
fn command_content(parameters: &Value) -> String {
    let document = json!({
        "schemaVersion": "2.2",
        "description": "A command document whose parameters this suite declares.",
        "parameters": parameters,
        "mainSteps": [
            {
                "action": "aws:runShellScript",
                "name": "runShell",
                "inputs": { "runCommand": ["echo hi"] },
            }
        ],
    });
    serde_json::to_string(&document).expect("the document content serializes")
}

/// Write a document named `name` declaring `parameters`, through this service's own
/// `CreateDocument`.
async fn write_document(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    parameters: &Value,
) {
    let (status, response) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "Content": command_content(parameters),
            "DocumentType": "Command",
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the document the association applies must be created, got {status} \
         {response}"
    );
}

/// The `Parameters` member of a body, as a JSON object (`null` when the body carries none, so a
/// failing assertion states what was reported rather than panicking).
fn parameters_of(body: &Value) -> Value {
    body.get("Parameters").cloned().unwrap_or(json!(null))
}

/// The rows of `ListAssociationVersions` for `association_id`, newest version first.
async fn versions(router: &MultiServiceRouter, case: &str, association_id: &str) -> Vec<Value> {
    let (status, response) = call(
        router,
        "ListAssociationVersions",
        &json!({ "AssociationId": association_id }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the association's versions must be listed, got {status} {response}"
    );
    response["AssociationVersions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One row: the parameters the document declares, what the create supplies and the parameters
/// that stand beside the association's own id in what every read reports.
struct Row {
    case: &'static str,
    name: &'static str,
    /// The `parameters` element of the document's content, verbatim.
    declared: Value,
    /// The `Parameters` the create carries, or `None` for a create that carries the member not
    /// at all.
    supplied: Option<Value>,
    /// The parameters reported BESIDE `AssociationId`, which the row below binds to the id the
    /// create minted.
    beside: Value,
    /// Whether the document declares the parameter at all, and so whether a read reports it.
    binds_its_own_id: bool,
}

/// RULE: every read of an association reports the document parameter reserved for its own
/// identity bound to the id that association is held under.
#[tokio::test]
async fn an_association_reports_its_own_id_in_the_parameter_reserved_for_it() {
    let rows: Vec<Row> = vec![
        Row {
            case: "the parameter declared with an empty default, the create supplying nothing",
            name: "OwnIdEmptyDefault",
            declared: json!({ OWN_ID: { "type": "String", "default": "" } }),
            supplied: None,
            beside: json!({}),
            binds_its_own_id: true,
        },
        Row {
            case: "the same document, the create supplying a value of its own for it",
            name: "OwnIdSupplied",
            declared: json!({ OWN_ID: { "type": "String", "default": "" } }),
            supplied: Some(json!({ OWN_ID: ["not-the-association"] })),
            beside: json!({}),
            binds_its_own_id: true,
        },
        Row {
            case: "the parameter declared with a default of its own",
            name: "OwnIdDefaulted",
            declared: json!({ OWN_ID: { "type": "String", "default": "none-yet" } }),
            supplied: None,
            beside: json!({}),
            binds_its_own_id: true,
        },
        Row {
            case: "the parameter declared beside two others the create resolves as usual",
            name: "OwnIdBeside",
            declared: json!({
                OWN_ID: { "type": "String", "default": "" },
                "Script": { "type": "StringList" },
                "WorkingDirectory": { "type": "String", "default": "/tmp" },
            }),
            supplied: Some(json!({ "Script": ["echo one"] })),
            beside: json!({ "Script": ["echo one"], "WorkingDirectory": ["/tmp"] }),
            binds_its_own_id: true,
        },
        Row {
            case: "a document that declares no parameter for the association's own id",
            name: "OwnIdUndeclared",
            declared: json!({ "Colour": { "type": "String", "default": "blue" } }),
            supplied: None,
            beside: json!({ "Colour": ["blue"] }),
            binds_its_own_id: false,
        },
    ];

    for row in rows {
        let (router, _engine) = service();
        write_document(&router, row.case, row.name, &row.declared).await;

        let mut request = json!({ "Name": row.name, "InstanceId": NODE });
        if let Some(supplied) = &row.supplied {
            request["Parameters"] = supplied.clone();
        }
        let created = created(&router, row.case, &request).await;
        let association_id = created["AssociationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {:?}: the create reports an id, got {created}", row.case)
            })
            .to_string();

        // What every read of this association has to report: the parameters beside the own-id
        // one, plus that one bound to the id this very create minted.
        let mut expected = row.beside.clone();
        if row.binds_its_own_id {
            expected[OWN_ID] = json!([association_id]);
        }

        assert_eq!(
            parameters_of(&created),
            expected,
            "case {:?}: the create reports {expected}, got {}",
            row.case,
            parameters_of(&created)
        );

        let read = described(
            &router,
            row.case,
            &json!({ "AssociationId": &association_id }),
        )
        .await;
        assert_eq!(
            parameters_of(&read),
            expected,
            "case {:?}: the read reports what the create persisted, got {}",
            row.case,
            parameters_of(&read)
        );

        let listed = versions(&router, row.case, &association_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {:?}: a create mints one version, got {listed:?}",
            row.case
        );
        assert_eq!(
            parameters_of(&listed[0]),
            expected,
            "case {:?}: the version row carries what that version applies, got {}",
            row.case,
            parameters_of(&listed[0])
        );
    }
}

/// RULE, continued: the value is the id of THE association reporting it — two associations of the
/// one document each report their own — and an UPDATE keeps it, whatever that call supplies for
/// the parameter.
#[tokio::test]
async fn each_association_reports_its_own_id_and_an_update_keeps_it() {
    let case = "two associations of one document, one of them updated";
    let (router, _engine) = service();
    let name = "OwnIdPerAssociation";
    write_document(
        &router,
        case,
        name,
        &json!({
            OWN_ID: { "type": "String", "default": "" },
            "Script": { "type": "StringList" },
        }),
    )
    .await;

    let mut ids: Vec<String> = Vec::new();
    for node in [NODE, "i-0abc1234"] {
        let created = created(
            &router,
            case,
            &json!({
                "Name": name,
                "Targets": [{ "Key": "InstanceIds", "Values": [node] }],
                "Parameters": { "Script": ["echo one"] },
            }),
        )
        .await;
        let association_id = created["AssociationId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the create reports an id, got {created}"))
            .to_string();
        assert_eq!(
            parameters_of(&created)[OWN_ID],
            json!([association_id]),
            "case {case:?}: the create binds the parameter to the id it minted, got {}",
            parameters_of(&created)
        );
        ids.push(association_id);
    }
    assert_ne!(
        ids[0], ids[1],
        "case {case:?}: two creates mint two associations, got {ids:?}"
    );

    // The update supplies another value for the parameter, and another value for the one beside
    // it: what the appended version applies is the association's own id and the script supplied.
    let association_id = ids[0].clone();
    let (status, updated) = call(
        &router,
        "UpdateAssociation",
        &json!({
            "AssociationId": &association_id,
            "Name": name,
            "Parameters": { "Script": ["echo second"], OWN_ID: ["not-the-association"] },
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the update must be served, got {status} {updated}"
    );
    let expected = json!({ OWN_ID: [&association_id], "Script": ["echo second"] });
    assert_eq!(
        parameters_of(&updated["AssociationDescription"]),
        expected,
        "case {case:?}: the update reports {expected}, got {}",
        parameters_of(&updated["AssociationDescription"])
    );

    let read = described(&router, case, &json!({ "AssociationId": &association_id })).await;
    assert_eq!(
        parameters_of(&read),
        expected,
        "case {case:?}: a read reports what the update persisted, got {}",
        parameters_of(&read)
    );

    // Both versions carry the association's own id: the value was written into each version
    // rather than projected by this read.
    let listed = versions(&router, case, &association_id).await;
    let reported: Vec<Value> = listed.iter().map(parameters_of).collect();
    assert_eq!(
        reported,
        vec![
            expected,
            json!({ OWN_ID: [&association_id], "Script": ["echo one"] }),
        ],
        "case {case:?}: each version row carries the id of the association it belongs to, got \
         {reported:?}"
    );
}
