// SPDX-License-Identifier: CC0-1.0

//! What `ApplyPendingMaintenanceAction` answers a `ResourceIdentifier` that names no resource of
//! the account.
//!
//! RULE: a `ResourceIdentifier` that resolves to no resource of this endpoint is answered by
//! whether it ADDRESSES a resource at all. An Amazon RDS resource ARN
//! (`arn:<partition>:rds:<region>:<account>:<resource-type>:<identifier>`) addressed one, so a
//! store holding no such record answers the operation's modelled `ResourceNotFoundFault`
//! (`smithy_query(query="operation", operation="ApplyPendingMaintenanceAction")` lists it at
//! httpError 404 with awsQueryError code `ResourceNotFoundFault`, "The specified resource ID was
//! not found") carrying `Resource not found: ` and the resource IDENTIFIER the ARN spelled —
//! whichever RDS resource type, partition, Region or account it names. A value that is no Amazon
//! RDS resource ARN — another vendor's ARN, an ARN carrying no resource identifier, an ARN whose
//! account field is no account, a bare name — addressed no resource, so no lookup could be made
//! from it: it is refused as the PARAMETER VALUE it is, HTTP 400 with the Query API's
//! `InvalidParameterValue` and `Invalid resource name: ` followed by the value the member carried,
//! WHOLE and in the caller's own spelling.
//!
//! The first test spans the rule over the ARN RESOURCE TYPES Amazon RDS publishes for its own
//! resources, over the fields AROUND that type (partition, Region, account, the length and case of
//! the identifier) and over the forms that are no ARN of this service at all. Every row asserts
//! both halves of the sentence it earns — that a lookup miss names the identifier and never the
//! whole value, and that a parameter refusal echoes the value whole. The second test holds the
//! value fixed and varies everything AROUND the call: what
//! the store holds, how often the call is repeated, and whether a resolving value is still served
//! afterwards.//!
//! The refusal is also a REFUSAL: nothing it names comes into existence. A resolving identifier is
//! the control in both tests: it is answered with that resource's own pending-action report, so
//! the rows are about the identifier and not about the call.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and the resources the
//! controls resolve against are stood up through the same implemented operations a client would
//! use. The sibling suite `all/maintenance_action_resource_guard.rs` drives the same rule beside
//! the DB snapshot front doors' own preconditions, rotating the `ApplyAction`/`OptInType` pairings
//! as it goes; nothing here restates those.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_cluster_subject_operations::{cluster_arn, create_available_cluster};
use crate::db_instances::{
    call, emulator, expect_error, expect_ok, text, texts, wait_for_settle, REGION,
};

/// The account every ARN this service mints belongs to.
///
/// `pub(crate)` here and below: this suite owns the rule, so a sibling suite that varies what
/// surrounds the value reads the refusal's wording and the call from here rather than re-stating
/// either.
pub(crate) const ACCOUNT: &str = "000000000000";

/// The code and the fixed half of the sentence a value that addresses no resource of this service
/// at all is refused with, written out here rather than read off the crate under test.
pub(crate) const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
pub(crate) const INVALID_RESOURCE_NAME: &str = "Invalid resource name: ";

/// The modelled fault an ARN naming an absent RESOURCE of this service is reported as, and its
/// sentence, written
/// out here for the same reason: the model lists that fault at HTTP 404 with the awsQuery code
/// `ResourceNotFoundFault`.
pub(crate) const RESOURCE_NOT_FOUND_FAULT: &str = "ResourceNotFoundFault";
pub(crate) const RESOURCE_NOT_FOUND: &str = "Resource not found: ";

/// The resource an ARN of this service ADDRESSES, when the value is one: the identifier spelled
/// after the resource type, and `None` for every value that is no ARN of this service.
///
/// Read HERE off the value — the fields of an ARN as this service mints them — rather than taken
/// from the crate under test, so what a row expects is this suite's own reading.
pub(crate) fn addressed_resource(value: &str) -> Option<&str> {
    let fields: Vec<&str> = value.splitn(6, ':').collect();
    let [prefix, partition, service, _region, account, resource] = fields.as_slice() else {
        return None;
    };
    if *prefix != "arn" || !partition.starts_with("aws") || *service != "rds" {
        return None;
    }
    if account.is_empty() || !account.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let (resource_type, identifier) = resource.split_once(':')?;
    (!resource_type.is_empty() && !identifier.is_empty()).then_some(identifier)
}

/// The ARN resource types that ADDRESS a resource carrying pending maintenance actions: the DB
/// instance's and the DB cluster's, the two resources this operation applies an action to.
const MAINTAINED_RESOURCE_TYPES: [&str; 2] = ["db", "cluster"];

/// The resource types Amazon RDS puts in the ARNs of its own resources, as "Constructing an ARN
/// for Amazon RDS" publishes them — the DB instance (`db`) and DB cluster (`cluster`) this
/// operation applies actions to among them, each asked for here under an identifier nothing
/// creates.
const RDS_ARN_RESOURCE_TYPES: [&str; 12] = [
    "cluster",
    "cluster-endpoint",
    "cluster-pg",
    "cluster-snapshot",
    "db",
    "db-proxy",
    "es",
    "og",
    "pg",
    "ri",
    "secgrp",
    "snapshot",
];

/// Assert the refusal `resource` earns, and answer the body it was refused with: the modelled
/// not-found fault naming the resource the value ADDRESSED when the value is an Amazon RDS
/// resource ARN, and the parameter refusal echoing the value whole when it is not.
///
/// Which of the two a value earns is read HERE, off the value's own fields
/// ([`addressed_resource`]), rather than from the crate under test. `identifier` is the resource
/// identifier the caller expects the value to address, when it expects one: it must agree with
/// what the value itself spells.
pub(crate) async fn assert_reported(
    router: &MultiServiceRouter,
    case: &str,
    resource: &str,
    identifier: Option<&str>,
) -> String {
    let addressed = addressed_resource(resource);
    if let Some(expected) = identifier {
        assert_eq!(
            addressed,
            Some(expected),
            "case {case:?}: a row naming {expected:?} must carry a value that addresses it, and \
             {resource:?} addresses {addressed:?}"
        );
    }
    let answered = apply(router, resource).await;
    let body = match addressed {
        // The value parsed as an ARN of this service, so the resource it named is what is
        // missing: the modelled fault, reporting the identifier the ARN carried.
        Some(addressed) => {
            let body = expect_error(case, answered, 404, RESOURCE_NOT_FOUND_FAULT);
            let message = text(&body, "Message");
            assert_eq!(
                message,
                format!("{RESOURCE_NOT_FOUND}{addressed}"),
                "case {case:?}: expected the fault to name the resource {addressed:?}, got \
                 {message:?}"
            );
            // The sentence names the resource, never the whole value the caller sent.
            assert_ne!(
                message,
                format!("{RESOURCE_NOT_FOUND}{resource}"),
                "case {case:?}: expected the identifier and not the whole value, got {message:?}"
            );
            assert!(
                !body.contains(INVALID_PARAMETER_VALUE),
                "case {case:?}: expected the modelled not-found fault and not a parameter \
                 refusal, got {body}"
            );
            body
        }
        // The value addressed no resource of this service at all, so no lookup could be made
        // from it: the parameter value the caller has to correct, echoed whole.
        None => {
            let body = expect_error(case, answered, 400, INVALID_PARAMETER_VALUE);
            let message = text(&body, "Message");
            assert_eq!(
                message,
                format!("{INVALID_RESOURCE_NAME}{resource}"),
                "case {case:?}: expected the refusal to echo {resource:?} whole, got {message:?}"
            );
            assert!(
                !body.contains(RESOURCE_NOT_FOUND_FAULT),
                "case {case:?}: expected the parameter refusal and not the modelled not-found \
                 fault, got {body}"
            );
            body
        }
    };
    let fault_type = text(&body, "Type");
    assert_eq!(
        fault_type, "Sender",
        "case {case:?}: expected a Sender fault, got {fault_type:?} in {body}"
    );
    body
}

/// The DB instance and the DB cluster this suite stands up, so every row below fails for the
/// identifier it names rather than because the account holds nothing of that kind.
const STORED: &str = "emu-maint-absent-stored";
const STORED_CLUSTER: &str = "emu-maint-absent-live-cluster";

/// The longest identifier `CreateDBInstance` documents for a DB instance: 1–63 letters,
/// digits or hyphens (`smithy_query(query="doc",shape="CreateDBInstanceMessage",
/// member="DBInstanceIdentifier")`). Used as the identifier of an ARN that names nothing, so
/// the message is asserted at the far end of the length the member admits.
pub(crate) fn longest_identifier() -> String {
    identifier_of_length(63)
}

/// An identifier of `length` characters that no row ever creates a resource for.
fn identifier_of_length(length: usize) -> String {
    let mut identifier = String::from("emu-maint-absent-");
    while identifier.len() < length {
        identifier.push('a');
    }
    identifier.truncate(length);
    identifier
}

/// An ARN of this service in `partition`, `region` and `account`, over `resource_type` and
/// `identifier` — the one place this suite composes a value, so a row differs only in the field it
/// names.
fn rds_arn(
    partition: &str,
    region: &str,
    account: &str,
    resource_type: &str,
    identifier: &str,
) -> String {
    format!("arn:{partition}:rds:{region}:{account}:{resource_type}:{identifier}")
}

/// An ARN of this account and Region over `resource_type` and `identifier`.
fn own_arn(resource_type: &str, identifier: &str) -> String {
    rds_arn("aws", REGION, ACCOUNT, resource_type, identifier)
}

/// `ApplyPendingMaintenanceAction` over `resource`, with one documented action and opt-in
/// pairing, so nothing but the identifier can decide the answer.
pub(crate) async fn apply(router: &MultiServiceRouter, resource: &str) -> (u16, String) {
    call(
        router,
        "ApplyPendingMaintenanceAction",
        &[
            ("ResourceIdentifier", resource),
            ("ApplyAction", "system-update"),
            ("OptInType", "immediate"),
        ],
    )
    .await
}

/// Stand up one available DB cluster and one available DB instance.
async fn seed(router: &MultiServiceRouter) {
    create_available_cluster(router, STORED_CLUSTER, "aurora-postgresql", &[]).await;
    expect_ok(
        "the instance the controls resolve against",
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", STORED),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    wait_for_settle();
}

/// RULE: see the module docs.
#[tokio::test]
async fn an_identifier_that_names_no_resource_is_refused_by_what_it_addresses() {
    let router = emulator();
    seed(&router).await;

    let longest = longest_identifier();
    let past_the_bound = identifier_of_length(64);
    // (case, the value the request carries, the resource identifier inside it)
    let mut rows: Vec<(String, String, Option<String>)> = Vec::new();

    // One identifier, asked for under every resource type an RDS ARN can carry: every type reads
    // the same way, as the absent resource the ARN addresses.
    for resource_type in RDS_ARN_RESOURCE_TYPES {
        let identifier = "emu-maint-absent-by-type";
        rows.push((
            format!("an ARN of resource type {resource_type} naming nothing"),
            own_arn(resource_type, identifier),
            Some(identifier.to_string()),
        ));
    }

    // The fields AROUND the resource type, over the two types this operation does act on: another
    // Region, another account, each other partition, an identifier at each end of the length a DB
    // identifier admits and one character past it, a near-miss of a stored resource, a stored
    // resource's identifier under the OTHER type, and an upper-case spelling of a stored
    // identifier, which names no resource either.
    for resource_type in MAINTAINED_RESOURCE_TYPES {
        for (field, value, identifier) in [
            (
                "another Region",
                rds_arn("aws", "eu-west-1", ACCOUNT, resource_type, STORED),
                STORED.to_string(),
            ),
            (
                "another account",
                rds_arn("aws", REGION, "210987654321", resource_type, STORED),
                STORED.to_string(),
            ),
            (
                "the China partition",
                rds_arn(
                    "aws-cn",
                    "cn-north-1",
                    ACCOUNT,
                    resource_type,
                    "emu-maint-absent-cn",
                ),
                "emu-maint-absent-cn".to_string(),
            ),
            (
                "a GovCloud partition",
                rds_arn(
                    "aws-us-gov",
                    "us-gov-west-1",
                    ACCOUNT,
                    resource_type,
                    "emu-maint-absent-gov",
                ),
                "emu-maint-absent-gov".to_string(),
            ),
            (
                "a one-character identifier",
                own_arn(resource_type, "e"),
                "e".to_string(),
            ),
            (
                "an identifier as long as the member admits",
                own_arn(resource_type, &longest),
                longest.clone(),
            ),
            (
                "an identifier one character past that bound",
                own_arn(resource_type, &past_the_bound),
                past_the_bound.clone(),
            ),
            (
                "a near-miss of the stored instance",
                own_arn(resource_type, &format!("{STORED}-2")),
                format!("{STORED}-2"),
            ),
            (
                "the stored instance's identifier differing only in case",
                own_arn(resource_type, &STORED.to_ascii_uppercase()),
                STORED.to_ascii_uppercase(),
            ),
            (
                "the stored cluster's identifier differing only in case",
                own_arn(resource_type, &STORED_CLUSTER.to_ascii_uppercase()),
                STORED_CLUSTER.to_ascii_uppercase(),
            ),
            (
                "a value carrying the error envelope's own metacharacters",
                own_arn(resource_type, "<probe&echo>"),
                "<probe&echo>".to_string(),
            ),
        ] {
            rows.push((
                format!("a {resource_type} ARN with {field}"),
                value,
                Some(identifier),
            ));
        }
    }
    // Each stored resource's identifier under the OTHER maintained type, which names no resource of
    // that type and is reported as that type's own miss.
    rows.push((
        "the stored instance's identifier under the cluster resource type".to_string(),
        own_arn("cluster", STORED),
        Some(STORED.to_string()),
    ));
    rows.push((
        "the stored cluster's identifier under the DB instance resource type".to_string(),
        own_arn("db", STORED_CLUSTER),
        Some(STORED_CLUSTER.to_string()),
    ));
    // And the forms that address no resource of this service at all, which no lookup can be made
    // from and which are judged as the values they are.
    rows.extend([
        (
            "another vendor's ARN, which is no ARN of this service".to_string(),
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance:i-0a1b2c3d4e5f60718"),
            None,
        ),
        (
            "a DB instance ARN with no identifier after its resource type".to_string(),
            own_arn("db", ""),
            None,
        ),
        (
            "a cluster ARN with no identifier after its resource type".to_string(),
            own_arn("cluster", ""),
            None,
        ),
        (
            "an ARN whose account field is no account".to_string(),
            rds_arn("aws", REGION, "not-an-account", "db", STORED),
            None,
        ),
        (
            "the stored instance's bare identifier, which is no ARN".to_string(),
            STORED.to_string(),
            None,
        ),
        (
            "the stored cluster's bare identifier, which is no ARN either".to_string(),
            STORED_CLUSTER.to_string(),
            None,
        ),
        (
            "a near-miss of the stored instance's name, which is no ARN".to_string(),
            format!("{STORED}-2"),
            None,
        ),
        (
            "a word of no identifier shape at all".to_string(),
            "not an rds resource?".to_string(),
            None,
        ),
    ]);

    for (case, resource, identifier) in &rows {
        let body = assert_reported(&router, case, resource, identifier.as_deref()).await;
        // A value the caller influences is ENCODED for the envelope it is carried in rather than
        // pasted into it, so the document a client parses still has one `Message` element whose
        // text is the value.
        if resource.contains('<') || resource.contains('&') {
            assert!(
                body.contains("&lt;") && body.contains("&amp;"),
                "case {case:?}: expected the envelope to escape the value's metacharacters, got \
                 {body}"
            );
        }
    }

    // The controls: each stored resource's own ARN resolves, and is answered with its own
    // pending-action report rather than with either refusal above.
    for (case, resource) in [
        ("the stored instance's ARN", own_arn("db", STORED)),
        ("the stored cluster's ARN", cluster_arn(STORED_CLUSTER)),
    ] {
        let resolved = expect_ok(case, apply(&router, &resource).await);
        assert_eq!(
            text(&resolved, "ResourceIdentifier"),
            resource,
            "case {case:?}: expected the report to name the resolved resource, got {resolved}"
        );
    }
}

/// The identifier the second test's values name, which nothing ever creates.
const PROBE: &str = "emu-maint-absent-probe";

/// RULE, held against everything around the call: the answer depends on the value alone — not on
/// what the store holds, and not on how often it is asked — and it is a refusal, so nothing it
/// names comes into existence.
#[tokio::test]
async fn the_answer_depends_on_the_value_alone_and_creates_nothing() {
    let router = emulator();
    // (case, the value, the identifier it addresses)
    let asked: [(&str, String, Option<String>); 3] = [
        (
            "a DB instance ARN naming nothing",
            own_arn("db", PROBE),
            Some(PROBE.to_string()),
        ),
        (
            "a DB snapshot ARN, a resource type that carries no maintenance action",
            own_arn("snapshot", PROBE),
            Some(PROBE.to_string()),
        ),
        (
            "a bare identifier, which addresses no resource of this service",
            PROBE.to_string(),
            None,
        ),
    ];

    // An EMPTY store: the answer is already the one the value earns rather than a complaint
    // about an account that holds nothing. Asked again, the same answers: a refused call leaves
    // nothing behind that a later call could resolve.
    for round in ["an empty store", "the same call a second time"] {
        for (case, resource, identifier) in &asked {
            let case = format!("{case} against {round}");
            assert_reported(&router, &case, resource, identifier.as_deref()).await;
        }
    }

    // Now the account holds resources of both kinds, none of them the one the values name, and the
    // answers do not move.
    seed(&router).await;
    for round in ["a store holding other resources", "that store, asked again"] {
        for (case, resource, identifier) in &asked {
            let case = format!("{case} against {round}");
            assert_reported(&router, &case, resource, identifier.as_deref()).await;
        }
    }

    // Every answer above was a refusal: the store still holds exactly the instance the seed
    // created, and the identifier the values carried resolves to no DB instance.
    let page = expect_ok(
        "the instances the account holds after the refusals",
        call(&router, "DescribeDBInstances", &[("", ""); 0]).await,
    );
    assert_eq!(
        texts(&page, "DBInstanceIdentifier"),
        vec![STORED.to_string()],
        "a refused maintenance action must store nothing, got {page}"
    );
    expect_error(
        "describe the instance the answers named",
        call(&router, "DescribeDBInstances", &[("DBInstanceIdentifier", PROBE)]).await,
        404,
        "DBInstanceNotFound",
    );

    // And a value that DOES resolve is served in the same emulator, so the answers above are about
    // the value and not about the call.
    let resource = own_arn("db", STORED);
    let resolved = expect_ok("the stored instance's own ARN", apply(&router, &resource).await);
    assert_eq!(
        text(&resolved, "ResourceIdentifier"),
        resource,
        "expected the report to name the resolved resource, got {resolved}"
    );
}
