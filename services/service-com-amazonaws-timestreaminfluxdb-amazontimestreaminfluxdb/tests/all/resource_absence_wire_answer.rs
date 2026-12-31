// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request that names a resource it does not hold, over the
//! wire.
//!
//! RULE: a resource this service does not hold is reported as a CLIENT error — HTTP 400
//! with `ResourceNotFoundException` in the body's `__type` — and not at the
//! `@httpError(404)` the modelled shape declares: that trait is an HTTP BINDING, and this
//! service's `awsJson1_0` front end binds nothing of an operation to the transport (the
//! operation travels in `x-amz-target` and every member in the body), so the status it
//! answers a class at is its own. The status is per CLASS and not a fold of every fault:
//! the classes beside this one keep the status their shape declares, which
//! [`crate::already_exists_conflicts`] holds a name conflict to at its modelled 409.
//!
//! RULE: the body of that refusal reports the resource's identity, not just a sentence —
//! the `resourceId` the request asked for and the `resourceType` of the family it was
//! looked for in, both `@required` on the modelled shape
//! (`smithy_query(query="shape", shape="ResourceNotFoundException")`) — and, for the
//! operations that address their resource by `resourceArn`, the ARN itself as well.
//!
//! RULE: a `resourceArn` that is no ADDRESS of this service — one whose partition is no
//! AWS partition, or whose Region segment names no Region — is a different claim about the
//! request: there is no resource it could name, so it is refused as request VALIDATION
//! before any lookup, under the class the validation layer names
//! (`com.amazon.coral.validate#ValidationException`) with that layer's fixed sentence.
//!
//! The rows span what the rules generalise over: which family the resource belongs to and
//! which member names it (a DB instance's `identifier`, a cluster's `dbClusterId`, a
//! parameter group's `identifier`, a backup's `identifier`, the `dbResourceId` a backup is
//! taken from, the `dbBackupId` a restore reads), both published length bounds of those
//! identifier shapes and the character classes their pattern allows, and — for the ARN
//! surface — which segment of the ARN is not an address of this service, including one
//! built up to the modelled maximum ARN length.

use serde_json::{json, Value};

use service_com_amazonaws_timestreaminfluxdb_amazontimestreaminfluxdb as influxdb;

use crate::db_instance_lifecycle::{call, ok, router, ACCOUNT, NOT_FOUND_STATUS, REGION};

/// The class a resource that does not exist is reported under.
const NOT_FOUND_CODE: &str = "ResourceNotFoundException";

/// The class a `resourceArn` that is no address of this service is refused under, and the
/// whole sentence that refusal states.
const INVALID_ARN_CODE: &str = "com.amazon.coral.validate#ValidationException";
const INVALID_ARN_MESSAGE: &str = "The provided resource ARN is invalid.";

/// The sentence the ARN-addressed surface states for an address it holds no resource for:
/// fixed text, which names nothing of the request — the ARN travels in the body's own
/// members instead.
const ARN_NOT_FOUND_MESSAGE: &str = "Resource cannot be found.";

/// The longest `resourceArn` the model admits (`@length 1..1011` on `Arn`).
const MAX_ARN_LENGTH: usize = 1011;

/// The id the maximum-length row carries, as the modelled `Arn` pattern allows one
/// (`[a-zA-Z0-9]{3,64}`); the rest of that ARN's length is made up in its Region segment,
/// which is the only segment of the pattern whose length is unbounded.
const MAX_LENGTH_ID: &str = "abc123";

/// One lookup under test: the operation, the request body it takes for an identifier, the
/// sentence this service answers that family's miss with, and the `resourceType` it
/// reports.
struct Lookup {
    operation: &'static str,
    body: fn(&str) -> Value,
    message: fn(&str) -> String,
    resource_type: &'static str,
}

/// Every family of this service that resolves a resource by an identifier the request
/// carries, with the member that names it.
fn lookups() -> Vec<Lookup> {
    vec![
        Lookup {
            operation: "GetDbInstance",
            body: |id| json!({ "identifier": id }),
            message: |_| "The DB instance with db id does not exist".to_string(),
            resource_type: "DB_INSTANCE",
        },
        Lookup {
            operation: "DeleteDbInstance",
            body: |id| json!({ "identifier": id }),
            message: |_| "The DB instance with db id does not exist".to_string(),
            resource_type: "DB_INSTANCE",
        },
        Lookup {
            operation: "GetDbCluster",
            body: |id| json!({ "dbClusterId": id }),
            message: |_| "The DB cluster with cluster id does not exist".to_string(),
            resource_type: "DB_CLUSTER",
        },
        Lookup {
            operation: "GetDbParameterGroup",
            body: |id| json!({ "identifier": id }),
            message: |_| "The parameter group with id does not exist".to_string(),
            resource_type: "DB_PARAMETER_GROUP",
        },
        Lookup {
            operation: "GetDbBackup",
            body: |id| json!({ "identifier": id }),
            // The backup family states the account the lookup was scoped to beside the
            // identifier that was asked for.
            message: |id| format!("DbBackup {id} not found for account {ACCOUNT}"),
            resource_type: "DB_BACKUP",
        },
        Lookup {
            operation: "RestoreFromDbBackup",
            body: |id| json!({ "name": "restored-from-nothing", "dbBackupId": id }),
            message: |id| format!("DbBackup {id} not found for account {ACCOUNT}"),
            resource_type: "DB_BACKUP",
        },
        Lookup {
            operation: "CreateDbBackup",
            body: |id| json!({ "name": "backup-of-nothing", "dbResourceId": id }),
            // The resource a backup is taken FROM is named by the member's own shape
            // (`DbResourceId`), which spans both compute families.
            message: |id| format!("DB Resource with identifier {id} does not exist"),
            resource_type: "DB_RESOURCE",
        },
    ]
}

/// Assert one answer is the refusal a resource that does not exist earns.
fn assert_absent(case: &str, identifier: &str, lookup: &Lookup, answer: (u16, Value)) {
    let (status, body) = answer;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case {case:?}: expected HTTP {NOT_FOUND_STATUS}, got {status} with {body}"
    );
    assert_eq!(
        body["__type"].as_str().map(shape_name),
        Some(NOT_FOUND_CODE),
        "case {case:?}: expected a {NOT_FOUND_CODE}, got {body}"
    );
    let expected = (lookup.message)(identifier);
    assert_eq!(
        body["message"].as_str(),
        Some(expected.as_str()),
        "case {case:?}: expected {expected:?}, got {body}"
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(identifier),
        "case {case:?}: the refusal must name the identifier asked for, got {body}"
    );
    assert_eq!(
        body["resourceType"].as_str(),
        Some(lookup.resource_type),
        "case {case:?}: expected the family the lookup was made in, got {body}"
    );
}

/// The local name of a wire error class, so a class the body reports fully qualified and
/// one it reports bare are compared the same way.
fn shape_name(wire_type: &str) -> &str {
    wire_type.rsplit('#').next().unwrap_or(wire_type)
}

/// Identifiers that satisfy the modelled identifier shapes (`@length 3..64`,
/// `@pattern ^[a-zA-Z0-9]+$` — `smithy_query(query="shape", shape="DbInstanceIdentifier")`)
/// and name nothing: both published bounds, one past neither, and the character classes
/// that pattern allows.
fn unresolvable_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest identifier the model allows", "abc".to_string()),
        ("the longest identifier the model allows", "z".repeat(64)),
        ("an identifier nothing ever minted", "doesnotexist".to_string()),
        ("a digits-only identifier", "0000000000".to_string()),
        ("a mixed-case identifier", "NoSuchResource9".to_string()),
    ]
}

#[tokio::test]
async fn a_resource_that_does_not_exist_is_a_client_error_naming_the_resource() {
    let router = router();
    for lookup in lookups() {
        for (label, identifier) in unresolvable_identifiers() {
            let case = format!("{} on {label}", lookup.operation);
            assert_absent(
                &case,
                &identifier,
                &lookup,
                call(&router, lookup.operation, (lookup.body)(&identifier)).await,
            );
        }
    }
}

/// An ARN of this service, as the modelled `Arn` pattern lays it out.
fn arn_for(partition: &str, region: &str, account: &str, kind: &str, id: &str) -> String {
    format!("arn:{partition}:timestream-influxdb:{region}:{account}:{kind}/{id}")
}

/// The three operations that address their resource by `resourceArn`, with the rest of the
/// body each needs.
fn arn_calls(arn: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("ListTagsForResource", json!({ "resourceArn": arn })),
        (
            "TagResource",
            json!({ "resourceArn": arn, "tags": { "env": "prod" } }),
        ),
        (
            "UntagResource",
            json!({ "resourceArn": arn, "tagKeys": ["env"] }),
        ),
    ]
}

#[tokio::test]
async fn an_arn_that_is_no_address_of_this_service_is_refused_as_request_validation() {
    let router = router();
    // Every row satisfies the modelled `Arn` pattern — `^arn:aws[a-z\-]*:timestream\
    // -influxdb:[a-z0-9\-]+:[0-9]{12}:(db\-instance|db\-cluster|db\-parameter\-group|db\
    // -backup)/[a-zA-Z0-9]{3,64}$` — so each one reaches the handler rather than the
    // boundary, and is refused for what the segment NAMES rather than for its characters.
    let at_max_length_without_region = arn_for("aws", "", ACCOUNT, "db-instance", MAX_LENGTH_ID);
    let padded_region = "a".repeat(MAX_ARN_LENGTH - at_max_length_without_region.len());
    let at_max_length = arn_for("aws", &padded_region, ACCOUNT, "db-instance", MAX_LENGTH_ID);
    assert_eq!(
        at_max_length.len(),
        MAX_ARN_LENGTH,
        "case \"an ARN padded out to the modelled maximum length\": the row must sit on the \
         modelled bound, got {} characters",
        at_max_length.len()
    );
    let rows: Vec<(&str, String)> = vec![
        (
            "a partition no AWS partition is named by",
            arn_for("aws-nowhere", REGION, ACCOUNT, "db-instance", "abc123"),
        ),
        (
            "a Region segment that names no Region",
            arn_for("aws", "notaregion", ACCOUNT, "db-instance", "abc123"),
        ),
        (
            "a Region segment with no ordinal",
            arn_for("aws", "us-west-two", ACCOUNT, "db-instance", "abc123"),
        ),
        (
            "an ARN padded out to the modelled maximum length",
            at_max_length,
        ),
    ];

    for (case, arn) in rows {
        for (operation, body) in arn_calls(&arn) {
            let (status, answer) = call(&router, operation, body).await;
            assert_eq!(
                status, 400,
                "case {case:?} / {operation}: expected HTTP 400, got {status} with {answer}"
            );
            assert_eq!(
                answer["__type"].as_str(),
                Some(INVALID_ARN_CODE),
                "case {case:?} / {operation}: expected the validation class, got {answer}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(INVALID_ARN_MESSAGE),
                "case {case:?} / {operation}: expected the fixed sentence, got {answer}"
            );
        }
    }
}

#[tokio::test]
async fn an_address_this_endpoint_holds_nothing_for_reports_the_arn_asked_about() {
    let router = router();
    // Addresses of this service — a known partition, a Region code, a 12-digit account and
    // a resource type it has — that resolve to no record: nothing minted them, they belong
    // to another account, or they name a Region this endpoint does not serve.
    let unminted = "z".repeat(20);
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a db-instance address nothing minted",
            arn_for("aws", REGION, ACCOUNT, "db-instance", &unminted),
            "DB_INSTANCE",
        ),
        (
            "a db-cluster address nothing minted",
            arn_for("aws", REGION, ACCOUNT, "db-cluster", &unminted),
            "DB_CLUSTER",
        ),
        (
            "a db-parameter-group address nothing minted",
            arn_for("aws", REGION, ACCOUNT, "db-parameter-group", &unminted),
            "DB_PARAMETER_GROUP",
        ),
        (
            "a db-backup address nothing minted",
            arn_for("aws", REGION, ACCOUNT, "db-backup", &unminted),
            "DB_BACKUP",
        ),
        (
            "an address of another account",
            arn_for("aws", REGION, "123456789012", "db-instance", &unminted),
            "DB_INSTANCE",
        ),
        (
            "an address in a Region this endpoint does not serve",
            arn_for("aws", "eu-central-1", ACCOUNT, "db-instance", &unminted),
            "DB_INSTANCE",
        ),
    ];

    for (case, arn, resource_type) in rows {
        for (operation, body) in arn_calls(&arn) {
            let (status, answer) = call(&router, operation, body).await;
            assert_eq!(
                status, NOT_FOUND_STATUS,
                "case {case:?} / {operation}: expected HTTP {NOT_FOUND_STATUS}, got {status} \
                 with {answer}"
            );
            assert_eq!(
                answer["__type"].as_str().map(shape_name),
                Some(NOT_FOUND_CODE),
                "case {case:?} / {operation}: expected a {NOT_FOUND_CODE}, got {answer}"
            );
            assert_eq!(
                answer["message"].as_str(),
                Some(ARN_NOT_FOUND_MESSAGE),
                "case {case:?} / {operation}: expected the fixed sentence, got {answer}"
            );
            assert_eq!(
                answer["resourceArn"].as_str(),
                Some(arn.as_str()),
                "case {case:?} / {operation}: the refusal must report the ARN asked about, got \
                 {answer}"
            );
            assert_eq!(
                answer["resourceId"].as_str(),
                Some(arn.as_str()),
                "case {case:?} / {operation}: the ARN is the identifier such a call carries, got \
                 {answer}"
            );
            assert_eq!(
                answer["resourceType"].as_str(),
                Some(resource_type),
                "case {case:?} / {operation}: expected the family the address names, got {answer}"
            );
        }
    }
}

#[tokio::test]
async fn a_resource_this_endpoint_holds_is_still_reached_through_its_own_address() {
    // The two refusals above are about resolution, so the address of a resource that DOES
    // exist still resolves: the validation step admits it and the lookup finds it.
    let router = router();
    let created = ok(
        "setup: a live instance",
        call(
            &router,
            "CreateDbInstance",
            json!({
                "name": "addressed-one",
                "password": "supersecret1",
                "dbInstanceType": "db.influx.medium",
                "allocatedStorage": 20,
                "vpcSubnetIds": ["subnet-aaa"],
                "vpcSecurityGroupIds": ["sg-aaa"],
                "tags": { "env": "prod" },
            }),
        )
        .await,
    );
    let arn = created["arn"]
        .as_str()
        .unwrap_or_else(|| panic!("expected the stored ARN on the create, got {created}"))
        .to_string();

    let read = ok(
        "the live instance's own address",
        call(&router, "ListTagsForResource", json!({ "resourceArn": &arn })).await,
    );
    assert_eq!(
        read["tags"]["env"].as_str(),
        Some("prod"),
        "case \"the live instance's own address\": expected the stored tags, got {read}"
    );
}

/// RULE (unit): the ARN address parse accepts an address of this service and rejects one
/// whose segments are not of the kind that segment holds — including the two the modelled
/// `Arn` pattern cannot express a rejection of, an account that is not twelve digits and a
/// resource type this service has none of.
#[test]
fn the_address_parse_accepts_this_services_arns_and_nothing_else() {
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "an address of this service",
            arn_for("aws", REGION, ACCOUNT, "db-instance", "abc123"),
            true,
        ),
        (
            "an address in the China partition",
            arn_for("aws-cn", "cn-north-1", ACCOUNT, "db-cluster", "abc123"),
            true,
        ),
        (
            "an address in GovCloud",
            arn_for("aws-us-gov", "us-gov-west-1", ACCOUNT, "db-backup", "abc123"),
            true,
        ),
        (
            "an address in an isolated partition",
            arn_for(
                "aws-iso-b",
                "eu-isoe-west-1",
                ACCOUNT,
                "db-parameter-group",
                "abc123",
            ),
            true,
        ),
        (
            "a partition AWS does not have",
            arn_for("aws-nowhere", REGION, ACCOUNT, "db-instance", "abc123"),
            false,
        ),
        (
            "a Region segment that names no Region",
            arn_for("aws", "notaregion", ACCOUNT, "db-instance", "abc123"),
            false,
        ),
        (
            "a Region segment with no ordinal",
            arn_for("aws", "us-west-two", ACCOUNT, "db-instance", "abc123"),
            false,
        ),
        (
            "an account of eleven digits",
            arn_for("aws", REGION, "00000000000", "db-instance", "abc123"),
            false,
        ),
        (
            "an account that is not digits",
            arn_for("aws", REGION, "00000000000x", "db-instance", "abc123"),
            false,
        ),
        (
            "a resource type this service has none of",
            arn_for("aws", REGION, ACCOUNT, "db-snapshot", "abc123"),
            false,
        ),
        (
            "a resource with no id after it",
            format!("arn:aws:timestream-influxdb:{REGION}:{ACCOUNT}:db-instance"),
            false,
        ),
        ("an ARN of another service", {
            format!("arn:aws:timestream:{REGION}:{ACCOUNT}:db-instance/abc123")
        }, false),
        ("a string that is no ARN at all", "db-instance/abc123".to_string(), false),
    ];

    for (case, arn, resolvable) in rows {
        let parsed = influxdb::state::parse_resource_arn(&arn).is_some();
        assert_eq!(
            parsed, resolvable,
            "case {case:?}: expected the address parse to answer {resolvable}, got {parsed} for \
             {arn:?}"
        );
    }
}
