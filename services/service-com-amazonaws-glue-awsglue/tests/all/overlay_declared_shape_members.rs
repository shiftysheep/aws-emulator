// SPDX-License-Identifier: CC0-1.0

//! The members every shape this crate's OVERLAY model extends answers with, on the wire.
//!
//! A handful of this service's answers carry a member the model SNAPSHOT does not declare, so
//! their Rust type is rendered from the small overlay model beside the snapshot
//! (`smithy-model/local-additions.json`, see `smithy-model/LOCAL-ADDITIONS.md`) rather than
//! from the snapshot alone. The rule under test spans every one of them, not one shape:
//!
//! > a projection whose member list the overlay restates answers BOTH the members the
//! > snapshot declares for that shape and the ones the overlay adds to it — the overlay
//! > restates the snapshot's own member list and only adds to it, so neither set may be
//! > dropped from what a read reports.
//!
//! That is what a refresh of the snapshot puts at risk: the member lists are re-rendered
//! against the snapshot alone, where a declaration carrying an unmodelled member does not
//! resolve, and the shape a handler answers with is then either the overlay's or the
//! snapshot's — never both.
//!
//! The suite is a TABLE whose rows differ along the shape, the operation that answers it and
//! the kind of member added (an identity string, a version number, an argument map, a timeout,
//! a publication address); each row is read back over the wire through the shared
//! [`crate::wire`] harness.
//!
//! WHAT THIS FILE IS FOR, beside the suites that already pin these members' VALUES: it is the
//! one guard that spans every overlay-declared shape at once, so a refresh that re-renders a
//! shape against the snapshot alone is caught here as a whole rather than as a scatter of
//! unrelated failures. The value of each member belongs to the suite that owns its rule, and
//! those suites are the ones to change when a value changes: `crate::catalog_identity` for the
//! table and database identity, `crate::catalog_structure` and
//! `crate::federated_catalog_definition` for a catalog's identifier and kind,
//! `crate::blueprints` for a registration's status and instants,
//! `crate::started_run_and_session_configuration` for the arguments a run was started with and
//! the timeout a session was created with, `crate::connection_type_catalog_briefs` and
//! `crate::connection_type_descriptor_document` for the publication of a connection type, its
//! capability flags and the shape tag on each of its property descriptors. This file asserts
//! only that neither member set is MISSING from the projection.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::{get_run, job_body, start_run};
use crate::wire::{emulator, ok, ACCOUNT_ID, REGION};

/// An IAM role ARN of the form the modelled `OrchestrationRoleArn` pattern admits
/// (`^arn:aws[^:]*:iam::[0-9]*:role/.+$`), which is what a session's `Role` is reported as.
const SESSION_ROLE: &str = "arn:aws:iam::000000000000:role/GlueOverlayShapesRole";

/// A connection type whose connector the service itself maintains, so both reads of it
/// publish the display name, vendor, categories and logo the catalog records — and the
/// documentation address a listing's brief carries. Source: the catalog row for this type
/// (`crate::connection_type_catalog_briefs`), which publishes it under the service's own
/// vendor id.
const SELF_PUBLISHED_TYPE: &str = "BIGQUERY";

/// The role and the code a job definition of this suite names, which are the ones
/// [`crate::job_runs::job_body`] states — so an `UpdateJob` here submits the same definition
/// the create stored, with only the member under test changed.
const JOB_ROLE: &str = "arn:aws:iam::000000000000:role/sim2real-glue-job-role";
/// See [`JOB_ROLE`].
const JOB_SCRIPT_LOCATION: &str = "s3://etl-scripts/etl.py";

/// One row: a shape whose member list the overlay restates, the body a read of it answered
/// with, and the two member sets that body must carry.
struct Reported {
    /// What the row is about, named in every assertion it drives.
    case: &'static str,
    /// The projection a read answered with.
    body: Value,
    /// The members this crate's overlay model ADDS to the shape.
    added: &'static [&'static str],
    /// Members the SNAPSHOT declares on the same shape, which the same projection carries.
    modelled: &'static [&'static str],
}

/// Assert every member of `members` is reported with a value of its own.
fn assert_members(case: &str, body: &Value, members: &[&str], kind: &str) {
    for member in members {
        let reported = body.get(*member);
        assert!(
            reported.is_some_and(|value| !value.is_null()),
            "case {case}: expected the {kind} member {member} on the answer, got {body}"
        );
    }
}

/// Every shape the overlay extends reports its added members beside the snapshot's own.
#[tokio::test]
async fn every_shape_the_overlay_extends_reports_its_added_and_its_modelled_members() {
    let router = emulator();
    let rows = reported_projections(&router).await;

    for row in &rows {
        assert_members(row.case, &row.body, row.added, "overlay-declared");
        assert_members(row.case, &row.body, row.modelled, "modelled");
    }
}

/// Read one projection of each shape the overlay extends.
async fn reported_projections(router: &MultiServiceRouter) -> Vec<Reported> {
    let mut rows = Vec::new();

    // A database and a table of the Data Catalog: each attributed to the catalog that owns it
    // and to the catalog-assigned id of the database, a table reporting its row-filtering flag
    // beside them.
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": "overlay_shapes_db" } }),
    )
    .await;
    ok(
        router,
        "CreateTable",
        &json!({
            "DatabaseName": "overlay_shapes_db",
            "TableInput": { "Name": "overlay_shapes_table", "TableType": "EXTERNAL_TABLE" },
        }),
    )
    .await;
    rows.push(Reported {
        case: "Database, read by GetDatabase",
        body: ok(router, "GetDatabase", &json!({ "Name": "overlay_shapes_db" })).await["Database"]
            .clone(),
        added: &["CatalogIdentifier", "DatabaseId"],
        modelled: &["Name", "CreateTime"],
    });
    rows.push(Reported {
        case: "Table, read by GetTable",
        body: ok(
            router,
            "GetTable",
            &json!({ "DatabaseName": "overlay_shapes_db", "Name": "overlay_shapes_table" }),
        )
        .await["Table"]
            .clone(),
        added: &["CatalogIdentifier", "DatabaseId", "IsRowFilteringEnabled"],
        modelled: &["Name", "DatabaseName", "CreateTime", "TableType"],
    });

    // A catalog: the identifier a client keys on and the KIND of catalog it is, beside the
    // ARN the snapshot targets at its own resource-ARN shape.
    ok(
        router,
        "CreateCatalog",
        &json!({
            "Name": "overlay-shapes-catalog",
            "CatalogInput": {
                "Description": "the overlay-shapes catalog",
                "FederatedCatalog": {
                    "Identifier": format!(
                        "arn:aws:s3tables:{REGION}:{ACCOUNT_ID}:bucket/overlay-shapes-catalog"
                    ),
                    "ConnectionName": "aws:s3tables",
                },
            },
        }),
    )
    .await;
    rows.push(Reported {
        case: "Catalog, read by GetCatalog",
        body: ok(
            router,
            "GetCatalog",
            &json!({ "CatalogId": "overlay-shapes-catalog" }),
        )
        .await["Catalog"]
            .clone(),
        added: &["CatalogIdentifier", "CatalogType"],
        modelled: &["Name", "ResourceArn", "CreateTime", "Description"],
    });

    // A blueprint registration: the version of the definition it holds, beside the status and
    // the instants the snapshot targets at its own status and timestamp shapes.
    ok(
        router,
        "CreateBlueprint",
        &json!({
            "Name": "overlay-shapes-blueprint",
            "BlueprintLocation": "s3://blueprint-bucket/overlay-shapes.zip",
        }),
    )
    .await;
    rows.push(Reported {
        case: "Blueprint, read by GetBlueprint",
        body: ok(
            router,
            "GetBlueprint",
            &json!({ "Name": "overlay-shapes-blueprint" }),
        )
        .await["Blueprint"]
            .clone(),
        added: &["Version"],
        modelled: &["Name", "Status", "CreatedOn", "LastModifiedOn", "BlueprintLocation"],
    });

    // A job run: the arguments its START supplied, beside the id and state the snapshot
    // targets at its own id and state shapes.
    ok(
        router,
        "CreateJob",
        &job_body("overlay-shapes-job", json!({})),
    )
    .await;
    let run_id = start_run(
        router,
        &json!({ "JobName": "overlay-shapes-job", "Arguments": { "--overlay": "shapes" } }),
    )
    .await;
    rows.push(Reported {
        case: "JobRun, read by GetJobRun",
        body: get_run(router, "overlay-shapes-job", &run_id).await,
        added: &["ExecutionArguments"],
        modelled: &["Id", "JobName", "JobRunState", "Arguments"],
    });

    // A job definition on the automatic release channel: the release it is RUNNING, beside the
    // assessment of its upgrade, which the snapshot does declare. A definition SWITCHED onto the
    // channel is the one that carries both (`crate::job_auto_version_upgrade_analysis`).
    let on_the_channel = "overlay-shapes-auto-job";
    ok(
        router,
        "CreateJob",
        &job_body(
            on_the_channel,
            json!({ "GlueVersion": "4.0", "MaxRetries": 1 }),
        ),
    )
    .await;
    ok(
        router,
        "UpdateJob",
        &json!({
            "JobName": on_the_channel,
            "JobUpdate": {
                "Role": JOB_ROLE,
                "Command": { "Name": "glueetl", "ScriptLocation": JOB_SCRIPT_LOCATION },
                "GlueVersion": "auto",
                "MaxRetries": 1,
            },
        }),
    )
    .await;
    rows.push(Reported {
        case: "Job, read by GetJob",
        body: ok(router, "GetJob", &json!({ "JobName": on_the_channel }))
            .await["Job"]
            .clone(),
        added: &["CurrentGlueVersion"],
        modelled: &["Name", "Role", "Command", "GlueVersion", "AutoUpgradeMetadata"],
    });

    // The assessment of that definition, read as a resource of its own: the instants it was
    // created and last changed at, the release the job is running, where its results go and the
    // configuration blocks it runs under, beside the identity and status members the snapshot
    // declares.
    let job = ok(router, "GetJob", &json!({ "JobName": on_the_channel })).await;
    let analysis_id = job["Job"]["AutoUpgradeMetadata"]["AnalysisId"]
        .as_str()
        .unwrap_or_else(|| panic!("a job on the channel names its analysis, got {job}"))
        .to_string();
    rows.push(Reported {
        case: "GetJobUpgradeAnalysisResponse, read by GetJobUpgradeAnalysis",
        body: ok(
            router,
            "GetJobUpgradeAnalysis",
            &json!({ "jobName": on_the_channel, "analysisId": analysis_id }),
        )
        .await,
        added: &[
            "createdOn",
            "lastModifiedOn",
            "currentVersion",
            "resultPath",
            "encryptionSettings",
            "logConfiguration",
            "runConfiguration",
            "validationConfigurations",
        ],
        modelled: &[
            "jobName",
            "analysisId",
            "status",
            "sourceVersion",
            "targetVersion",
            "analysisType",
        ],
    });

    // A session: the timeout its create named, beside the role and status the snapshot targets
    // at its own role-ARN and status shapes.
    ok(
        router,
        "CreateSession",
        &json!({
            "Id": "overlay-shapes-session",
            "Role": SESSION_ROLE,
            "Command": { "Name": "glueetl" },
        }),
    )
    .await;
    rows.push(Reported {
        case: "Session, read by GetSession",
        body: ok(
            router,
            "GetSession",
            &json!({ "Id": "overlay-shapes-session" }),
        )
        .await["Session"]
            .clone(),
        added: &["Timeout"],
        modelled: &["Id", "Status", "Role", "Command", "IdleTimeout"],
    });

    // The brief of one connection type in a listing: where the service documents a type it
    // maintains the connector of, beside the type's own name, which the snapshot targets at
    // its connection-type value set.
    let listing = ok(router, "ListConnectionTypes", &json!({})).await;
    let brief = listing["ConnectionTypes"]
        .as_array()
        .unwrap_or_else(|| panic!("ListConnectionTypes must report a list, got {listing}"))
        .iter()
        .find(|brief| brief["ConnectionType"] == json!(SELF_PUBLISHED_TYPE))
        .unwrap_or_else(|| {
            panic!("the listing must publish {SELF_PUBLISHED_TYPE}, got {listing}")
        })
        .clone();
    rows.push(Reported {
        case: "ConnectionTypeBrief, listed by ListConnectionTypes",
        body: brief,
        added: &["DocumentationUrl"],
        modelled: &["ConnectionType", "DisplayName", "Vendor", "Capabilities"],
    });

    // The read of ONE connection type: the publication the modelled brief binds for a listing,
    // answered here as well.
    rows.push(Reported {
        case: "DescribeConnectionTypeResponse, read by DescribeConnectionType",
        body: ok(
            router,
            "DescribeConnectionType",
            &json!({ "ConnectionType": SELF_PUBLISHED_TYPE }),
        )
        .await,
        added: &["DisplayName", "Vendor", "Categories", "LogoUrl"],
        modelled: &["ConnectionType", "Description", "Capabilities", "ConnectionProperties"],
    });

    rows
}

