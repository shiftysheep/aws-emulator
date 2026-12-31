// SPDX-License-Identifier: CC0-1.0

//! When a document was CREATED, and when a REVISION of it was published, are two facts.
//!
//! RULE under test: `CreatedDate` on a document's IDENTITY — `DocumentIdentifier$CreatedDate`
//! ("The date the SSM document was created"), `DocumentDescription$CreatedDate` and
//! `GetDocumentResult$CreatedDate` ("The date when the document was created") — is the instant
//! the DOCUMENT was created, while `DocumentVersionInfo$CreatedDate` is the instant the
//! VERSION that row reports was published. A document is created once and revised afterwards,
//! so the identity date never moves, is the same on every read of the document, and is never
//! younger than any revision the version listing reports. For a document Systems Manager
//! publishes both are facts of the catalogue: the recorded catalogue of the wire corpus
//! `simparity-wire-aws-v1` reports `AWS-ApplyAnsiblePlaybooks` created at 1568312907.315 and
//! its default version published at 1758834443.390, so one stored instant cannot serve both
//! reads.
//!
//! The rows span what the rule generalises over: a document Amazon republished since it
//! created it, one it has not, one the catalogue publishes several revisions of, and documents
//! a CALLER created here — with one version, with several, and with the default moved — read
//! through all four reads and through a second Region's endpoint.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router — so nothing reaches into the state struct.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, call_in_region, router};

/// A document whose dates a case holds to the rule, and what the recorded catalogue pins for
/// it.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    name: &'static str,
    /// The instant the corpus pins for the DOCUMENT, where it pins one.
    created_millis: Option<i64>,
    /// The instant the corpus pins for the document's DEFAULT revision, where it pins one.
    revision_millis: Option<i64>,
    /// Whether the catalogue reports a revision YOUNGER than the document, which is the case
    /// the two facts come apart in.
    republished: bool,
}

/// Call `operation` and answer its body, asserting it succeeded.
async fn ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let (status, response) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case}: {operation} must succeed, got {status} {response}"
    );
    response
}

/// The `CreatedDate` a read reports, in epoch MILLISECONDS — the precision Systems Manager
/// reports a document date at.
fn millis(case: &str, reported: &Value) -> i64 {
    let seconds = reported["CreatedDate"]
        .as_f64()
        .unwrap_or_else(|| panic!("case {case}: expected a CreatedDate, got {reported}"));
    (seconds * 1_000.0).round() as i64
}

/// The `DocumentIdentifier` an unfiltered-by-anything-else listing reports for `name`.
async fn identifier(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let listed = ok(
        router,
        case,
        "ListDocuments",
        &json!({ "Filters": [{ "Key": "Name", "Values": [name] }] }),
    )
    .await;
    let identifiers = listed["DocumentIdentifiers"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // The listing's `Name` filter admits every document whose name BEGINS with the value, so
    // the row this case is about is picked out by its exact name.
    identifiers
        .into_iter()
        .find(|identifier| identifier["Name"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!("case {case}: the listing reports the document {name}, got {listed}")
        })
}

/// Every version row `ListDocumentVersions` reports for `name`, with its number.
async fn revisions(router: &MultiServiceRouter, case: &str, name: &str) -> Vec<(i64, i64)> {
    let listed = ok(router, case, "ListDocumentVersions", &json!({ "Name": name })).await;
    listed["DocumentVersions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|version| {
            let number = version["DocumentVersion"]
                .as_str()
                .unwrap_or_default()
                .parse::<i64>()
                .unwrap_or_else(|_| {
                    panic!("case {case}: a version number is reported, got {version}")
                });
            (number, millis(case, version))
        })
        .collect()
}

/// Hold one document to the rule: the three identity reads agree on one instant, that instant
/// is no younger than any revision, and where the corpus pins either fact it is served.
async fn holds_the_rule(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    let identity = millis(case, &identifier(router, case, row.name).await);

    let described = ok(router, case, "DescribeDocument", &json!({ "Name": row.name })).await;
    let described = millis(case, &described["Document"]);
    assert_eq!(
        described, identity,
        "case {case}: DescribeDocument reports the instant the document was created, which is \
         what the listing reports, got {described} against {identity}"
    );

    let fetched = ok(router, case, "GetDocument", &json!({ "Name": row.name })).await;
    let fetched = millis(case, &fetched);
    assert_eq!(
        fetched, identity,
        "case {case}: GetDocument reports the instant the document was created, got {fetched} \
         against {identity}"
    );

    // The same instant through another Region's endpoint: a document's creation date is no
    // property of the endpoint it is read through.
    let elsewhere = call_in_region(
        router,
        "eu-central-1",
        "DescribeDocument",
        &json!({ "Name": row.name }),
    )
    .await;
    assert_eq!(
        elsewhere.0, 200,
        "case {case}: the document resolves through another Region, got {} {}",
        elsewhere.0, elsewhere.1
    );
    assert_eq!(
        millis(case, &elsewhere.1["Document"]),
        identity,
        "case {case}: the creation instant is the same through another Region, got {}",
        elsewhere.1
    );

    let revisions = revisions(router, case, row.name).await;
    assert!(
        !revisions.is_empty(),
        "case {case}: a document resolves to at least one version"
    );
    for (number, published) in &revisions {
        assert!(
            identity <= *published,
            "case {case}: version {number} was published after the document was created, got \
             the document at {identity} against the version at {published}"
        );
    }
    let newest = revisions
        .iter()
        .max_by_key(|(number, _)| *number)
        .map(|(_, published)| *published)
        .unwrap_or_default();
    match row.republished {
        true => assert!(
            identity < newest,
            "case {case}: the catalogue republished this document, so its newest revision is \
             younger than the document itself, got {identity} against {newest}"
        ),
        false => assert_eq!(
            identity, newest,
            "case {case}: a document with no later revision carries its own date on that \
             revision, got {identity} against {newest}"
        ),
    }
    if let Some(created) = row.created_millis {
        assert_eq!(
            identity, created,
            "case {case}: the recorded catalogue pins the creation instant {created} in epoch \
             milliseconds, got {identity}"
        );
    }
    if let Some(revision) = row.revision_millis {
        assert_eq!(
            newest, revision,
            "case {case}: the recorded catalogue pins the revision instant {revision} in epoch \
             milliseconds, got {newest}"
        );
    }
}

/// A document Systems Manager publishes reports its own creation instant on every read of its
/// identity and each revision's instant on the version listing.
#[tokio::test]
async fn a_published_documents_creation_and_revision_dates_are_two_facts() {
    let router = router();
    // Source of every pinned instant: the recorded `ssm` catalogue of the wire corpus
    // `simparity-wire-aws-v1` (`ListDocuments` for a creation instant,
    // `ListDocumentVersions` for a revision's).
    let rows = [
        Row {
            case: "a command document Amazon republished, both of whose dates are pinned",
            name: "AWS-ApplyAnsiblePlaybooks",
            created_millis: Some(1_568_312_907_315),
            revision_millis: Some(1_758_834_443_390),
            republished: true,
        },
        Row {
            case: "an Automation runbook Amazon republished",
            name: "AWS-StartEC2Instance",
            created_millis: None,
            revision_millis: Some(1_782_421_644_712),
            republished: true,
        },
        Row {
            case: "a patch command document Amazon republished",
            name: "AWS-RunPatchBaseline",
            created_millis: None,
            revision_millis: Some(1_794_961_519_313),
            republished: true,
        },
        Row {
            case: "a command document with one revision, whose two dates are one",
            name: "AWS-RunShellScript",
            created_millis: Some(1_503_695_717_821),
            revision_millis: Some(1_503_695_717_821),
            republished: false,
        },
        Row {
            case: "a session document with one revision",
            name: "AWS-StartSSHSession",
            created_millis: Some(1_562_087_817_013),
            revision_millis: Some(1_562_087_817_013),
            republished: false,
        },
        Row {
            case: "a runbook the catalogue publishes five revisions of",
            name: "AWSSupport-TroubleshootSSH",
            created_millis: Some(1_535_478_878_887),
            revision_millis: Some(1_728_550_923_741),
            republished: true,
        },
        Row {
            case: "an entry the catalogue holds no recorded date for",
            name: "AWS-CloseSecurityGroup",
            created_millis: None,
            revision_millis: None,
            republished: false,
        },
    ];

    for row in &rows {
        holds_the_rule(&router, row).await;
    }
}

/// A document a CALLER created is created once: adding versions and moving the default leave
/// its creation instant where the create put it, and every read still reports that instant.
#[tokio::test]
async fn a_created_documents_date_stays_where_the_create_put_it() {
    let router = router();
    // (case, how many versions the document ends up with, the default version to move to)
    let rows: &[(&str, usize, Option<&str>)] = &[
        ("one version, the default left alone", 1, None),
        ("three versions, the default left at the first", 3, None),
        ("three versions, the default moved to the newest", 3, Some("3")),
    ];

    for (case, versions, default_version) in rows {
        let name = format!("sim2real-dates-{}", versions * 10 + default_version.is_some() as usize);
        let created = ok(
            &router,
            case,
            "CreateDocument",
            &json!({
                "Name": name,
                "Content": content("the first"),
                "DocumentType": "Command",
                "DocumentFormat": "JSON",
            }),
        )
        .await;
        let at_create = millis(case, &created["DocumentDescription"]);

        for number in 2..=*versions {
            ok(
                &router,
                case,
                "UpdateDocument",
                &json!({
                    "Name": name,
                    "Content": content(&format!("revision {number}")),
                    "DocumentFormat": "JSON",
                    "DocumentVersion": "$LATEST",
                }),
            )
            .await;
        }
        if let Some(moved) = default_version {
            ok(
                &router,
                case,
                "UpdateDocumentDefaultVersion",
                &json!({ "Name": name, "DocumentVersion": moved }),
            )
            .await;
        }

        let identity = millis(case, &identifier(&router, case, &name).await);
        assert_eq!(
            identity, at_create,
            "case {case}: the listing reports the instant the create ran, got {identity} \
             against {at_create}"
        );
        let described = ok(&router, case, "DescribeDocument", &json!({ "Name": name })).await;
        assert_eq!(
            millis(case, &described["Document"]),
            at_create,
            "case {case}: the describe reports the instant the create ran, got {described}"
        );
        for (number, published) in revisions(&router, case, &name).await {
            assert_eq!(
                published, at_create,
                "case {case}: version {number} of a document created here carries the \
                 document's own instant, got {published} against {at_create}"
            );
        }
    }
}

/// A `Command` document whose content carries `description`, so two versions differ in content
/// without differing in anything else.
fn content(description: &str) -> String {
    format!(
        r#"{{
  "schemaVersion": "2.2",
  "description": "{description}",
  "mainSteps": [
    {{
      "action": "aws:runShellScript",
      "name": "runShell",
      "inputs": {{ "runCommand": ["echo hi"] }}
    }}
  ]
}}"#
    )
}
