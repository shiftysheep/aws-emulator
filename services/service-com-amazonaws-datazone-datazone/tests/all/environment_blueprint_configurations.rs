// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the CONFIGURATION a domain writes for one of its environment
//! blueprints.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `PutEnvironmentBlueprintConfiguration` writes the WHOLE configuration of one blueprint
//!    of one domain: the first write creates it, a later write replaces what the first one
//!    stated (a member the later write does not carry is absent afterwards), the creation
//!    instant is the first write's and the update instant the latest write's, and
//!    `GetEnvironmentBlueprintConfiguration` reports exactly what the write answered.
//! 2. The configuration is keyed by the blueprint: each blueprint of a domain carries its
//!    own, and writing one leaves the others — and the blueprints of another domain —
//!    unconfigured.
//! 3. A resource configuration arrives without an identifier and is reported with one, so
//!    the service mints it; a rewrite that still names a resource configuration keeps the
//!    identifier already minted for it, and one it names for the first time gets a fresh
//!    identifier.
//! 4. A write or a read scoped to a domain this store does not serve is denied before
//!    anything else about the request is looked at; a write for an identifier the domain
//!    holds no blueprint under is a miss; and a blueprint nothing has written a
//!    configuration for has none to report.
//! 5. `DeleteEnvironmentBlueprintConfiguration` takes the configuration of the ONE blueprint
//!    it addresses in the ONE domain it addresses, leaving the blueprint itself and every
//!    other configuration where they are; the operation declares no not-found error and is
//!    modelled `@idempotent`, so a delete with nothing to take answers the same empty 204.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};

/// A role ARN of this account, which is what `RoleArn`'s modelled pattern
/// `^arn:aws[^:]*:iam::\d{12}:role(/[a-zA-Z0-9+=,.@_-]+)*/[a-zA-Z0-9+=,.@_-]+$` admits
/// (smithy_query shape="RoleArn"). No IAM is mounted beside DataZone here, so nothing is
/// shown about the role itself.
fn role(name: &str) -> String {
    ::engine::emulator_arn("iam", "", &format!("role/{name}"))
}

/// A policy ARN of the AWS-managed namespace, which is what `PolicyArn`'s modelled pattern
/// `^arn:aws[^:]*:iam::(aws|\d{12}):policy/[\w+=,.@-]*$` admits
/// (smithy_query shape="PolicyArn").
const PERMISSION_BOUNDARY: &str = "arn:aws:iam::aws:policy/PowerUserAccess";

/// The path a blueprint's configuration is written to and read at — the one the model binds
/// for both (`/v2/domains/{domainIdentifier}/environment-blueprint-configurations
/// /{environmentBlueprintIdentifier}`, smithy_query
/// operation="PutEnvironmentBlueprintConfiguration").
fn configuration_path(domain: &str, blueprint: &str) -> String {
    format!("/v2/domains/{domain}/environment-blueprint-configurations/{blueprint}")
}

/// The blueprints a domain holds, as a name -> id map, discovered the way a client discovers
/// them: by listing them.
async fn blueprints(dz: &Emulator, domain: &str) -> std::collections::BTreeMap<String, String> {
    let listed = dz
        .call("GET", &format!("/v2/domains/{domain}/environment-blueprints"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the blueprints of {domain:?}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            Some((
                item.get("name").and_then(Value::as_str)?.to_string(),
                item.get("id").and_then(Value::as_str)?.to_string(),
            ))
        })
        .collect()
}

/// The id of the blueprint registered under `name` in `domain`.
async fn blueprint_id(dz: &Emulator, domain: &str, name: &str) -> String {
    blueprints(dz, domain)
        .await
        .get(name)
        .cloned()
        .unwrap_or_else(|| panic!("domain {domain:?} holds a blueprint named {name:?}"))
}

/// The members a configuration report carries beside its instants, as one value, so a write's
/// answer and the read's can be compared member by member.
fn reported(answer: &Answer) -> Value {
    let members = [
        "domainId",
        "environmentBlueprintId",
        "enabledRegions",
        "provisioningRoleArn",
        "manageAccessRoleArn",
        "environmentRolePermissionBoundary",
        "regionalParameters",
        "allowUserProvidedConfigurations",
        "resourceConfigurations",
        "provisioningConfigurations",
    ];
    Value::Object(
        members
            .iter()
            .filter_map(|member| {
                answer
                    .body
                    .get(*member)
                    .map(|value| ((*member).to_string(), value.clone()))
            })
            .collect(),
    )
}

/// The epoch SECOND a reported instant names: `createdAt` and `updatedAt` declare
/// `@timestampFormat("date-time")` here, so they travel as RFC 3339 strings. `None` for an
/// absent member, so a comparison against an absent one still fails.
fn instant(answer: &Answer, member: &str) -> Option<i64> {
    match answer.body.get(member) {
        Some(Value::String(text)) => ::aws_smithy_types::DateTime::from_str(
            text,
            ::aws_smithy_types::date_time::Format::DateTime,
        )
        .ok()
        .map(|at| at.secs()),
        Some(Value::Number(seconds)) => seconds.as_i64(),
        _ => None,
    }
}

/// The identifiers of the resource configurations a report carries, in the order reported.
fn resource_identifiers(answer: &Answer) -> Vec<String> {
    answer
        .body
        .get("resourceConfigurations")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|configuration| {
            configuration
                .get("identifier")
                .and_then(Value::as_str)
                .unwrap_or("<absent>")
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_write_states_the_whole_configuration_and_the_read_reports_it_back() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-configuration-writes").await;
    let blueprint = blueprint_id(&dz, &domain, "DefaultDataLake").await;

    // The rows differ along what a write STATES: how many Regions it enables (none, one,
    // several), which of the optional roles and boundary it names, whether it carries
    // regional parameters, which way `allowUserProvidedConfigurations` points, and whether
    // it carries resource or provisioning configurations at all. The last row carries the
    // required member alone, so it also covers a rewrite DROPPING everything the write
    // before it stated.
    let writes: Vec<(&str, Value)> = vec![
        (
            "one Region and the two roles",
            json!({
                "enabledRegions": ["us-east-1"],
                "provisioningRoleArn": role("DataZoneProvisioning"),
                "manageAccessRoleArn": role("DataZoneManageAccess"),
            }),
        ),
        (
            "three Regions, a boundary, parameters and user-provided configurations",
            json!({
                "enabledRegions": ["us-east-1", "us-west-2", "eu-west-2"],
                "provisioningRoleArn": role("DataZoneProvisioning"),
                "manageAccessRoleArn": role("DataZoneManageAccess"),
                "environmentRolePermissionBoundary": PERMISSION_BOUNDARY,
                "regionalParameters": {
                    "us-east-1": { "S3Location": "s3://lake-east" },
                    "eu-west-2": { "S3Location": "s3://lake-london" },
                },
                "allowUserProvidedConfigurations": true,
                "globalParameters": { "Domain": "analytics" },
            }),
        ),
        (
            "a Region in a partition of its own and a provisioning configuration",
            json!({
                "enabledRegions": ["us-gov-west-1"],
                "allowUserProvidedConfigurations": false,
                "provisioningConfigurations": [{
                    "lakeFormationConfiguration": {
                        "locationRegistrationRole": role("DataZoneLakeFormation"),
                        "locationRegistrationExcludeS3Locations": ["s3://not-governed"],
                    },
                }],
            }),
        ),
        (
            "no Region at all",
            json!({ "enabledRegions": [] }),
        ),
        (
            "the required member alone, after everything else was stated",
            json!({ "enabledRegions": ["ap-south-1"] }),
        ),
    ];

    let mut created_at: Option<i64> = None;
    for (case, body) in writes {
        let written = dz
            .call("PUT", &configuration_path(&domain, &blueprint), Some(body.clone()))
            .await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: expected 200 from the write, got {} {:?}",
            written.status, written.body
        );
        assert_eq!(
            (written.s("domainId"), written.s("environmentBlueprintId")),
            (domain.clone(), blueprint.clone()),
            "case {case:?}: expected the write to report the domain and blueprint it \
             addressed, got {:?}",
            written.body
        );

        // Every member the write STATED is what the configuration now says, and a member it
        // did not state is absent — including one an earlier write did state.
        for member in [
            "enabledRegions",
            "provisioningRoleArn",
            "manageAccessRoleArn",
            "environmentRolePermissionBoundary",
            "regionalParameters",
            "allowUserProvidedConfigurations",
            "provisioningConfigurations",
        ] {
            assert_eq!(
                written.body.get(member).cloned(),
                body.get(member).cloned(),
                "case {case:?}: expected {member} to be what this write stated, got {:?}",
                written.body.get(member)
            );
        }
        // `globalParameters` is a member of the WRITE alone: no report of a configuration
        // declares one (smithy_query operation="GetEnvironmentBlueprintConfiguration"), so
        // the answer carries none even where the write did.
        assert!(
            written.body.get("globalParameters").is_none(),
            "case {case:?}: the answer declares no globalParameters member, got {:?}",
            written.body
        );

        // The creation instant is the FIRST write's and is kept by every later write; the
        // update instant is this write's, so it never precedes the creation.
        let written_created = instant(&written, "createdAt");
        let written_updated = instant(&written, "updatedAt");
        assert!(
            written_created.is_some() && written_updated.is_some(),
            "case {case:?}: expected both instants to be reported, got {:?}",
            written.body
        );
        match created_at {
            None => created_at = written_created,
            Some(first) => assert_eq!(
                written_created,
                Some(first),
                "case {case:?}: expected a rewrite to keep the creation instant, got {:?}",
                written.body
            ),
        }
        assert!(
            written_updated >= written_created,
            "case {case:?}: expected the update instant not to precede the creation, got {:?}",
            written.body
        );

        // The read reports the configuration the write answered, member for member.
        let read = dz
            .call("GET", &configuration_path(&domain, &blueprint), None)
            .await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected 200 from the read, got {} {:?}",
            read.status, read.body
        );
        assert_eq!(
            reported(&read),
            reported(&written),
            "case {case:?}: expected the read to report what the write answered, got {:?}",
            read.body
        );
        assert_eq!(
            (instant(&read, "createdAt"), instant(&read, "updatedAt")),
            (written_created, written_updated),
            "case {case:?}: expected the read to report the same instants, got {:?}",
            read.body
        );
        // A read is a REPORT: reading again answers the same configuration.
        let again = dz
            .call("GET", &configuration_path(&domain, &blueprint), None)
            .await;
        assert_eq!(
            (again.status, reported(&again)),
            (200, reported(&read)),
            "case {case:?}: a second read must report the same configuration, got {} {:?}",
            again.status,
            again.body
        );
    }
}

#[tokio::test]
async fn each_blueprint_carries_a_configuration_of_its_own() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-configuration-scope").await;
    let other = dz.available_domain("blueprint-configuration-other").await;
    let held = blueprints(&dz, &domain).await;

    // One write per blueprint of the domain, each stating a configuration of its own, so what
    // a read reports can only come from the record that blueprint's own write stored.
    for (name, id) in &held {
        let written = dz
            .call(
                "PUT",
                &configuration_path(&domain, id),
                Some(json!({
                    "enabledRegions": ["us-east-1"],
                    "manageAccessRoleArn": role(&format!("ManageAccess-{name}")),
                })),
            )
            .await;
        assert_eq!(
            written.status, 200,
            "case {name:?}: expected 200 from the write, got {} {:?}",
            written.status, written.body
        );
    }
    for (name, id) in &held {
        let read = dz.call("GET", &configuration_path(&domain, id), None).await;
        assert_eq!(
            (
                read.status,
                read.s("environmentBlueprintId"),
                read.s("manageAccessRoleArn")
            ),
            (200, id.clone(), role(&format!("ManageAccess-{name}"))),
            "case {name:?}: expected this blueprint's own configuration, got {} {:?}",
            read.status,
            read.body
        );
    }

    // The blueprints of ANOTHER domain are not configured by a write in this one, even where
    // they share a name: a configuration belongs to one blueprint of one domain.
    for (name, id) in blueprints(&dz, &other).await {
        let read = dz.call("GET", &configuration_path(&other, &id), None).await;
        assert_eq!(
            (read.status, read.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {name:?} of the other domain: expected no configuration, got {} {:?}",
            read.status,
            read.body
        );
    }
}

#[tokio::test]
async fn a_resource_configuration_keeps_the_identifier_minted_for_it() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-configuration-resources").await;
    let blueprint = blueprint_id(&dz, &domain, "CustomAwsService").await;

    /// One `PutResourceConfiguration`, as the model declares it: a name, a Region and the
    /// parameters, with no identifier (smithy_query shape="PutResourceConfiguration").
    fn resource(name: &str, region: &str) -> Value {
        json!({
            "name": name,
            "description": format!("the {name} resource"),
            "region": region,
            "parameters": { "arn": format!("arn:aws:s3:::{name}") },
        })
    }

    let first = dz
        .call(
            "PUT",
            &configuration_path(&domain, &blueprint),
            Some(json!({
                "enabledRegions": ["us-east-1", "us-west-2"],
                "resourceConfigurations": [
                    resource("curated", "us-east-1"),
                    resource("raw", "us-west-2"),
                ],
            })),
        )
        .await;
    assert_eq!(
        first.status, 200,
        "expected 200 from the first write, got {} {:?}",
        first.status, first.body
    );
    let minted = resource_identifiers(&first);
    assert_eq!(
        minted.len(),
        2,
        "expected one identifier per resource configuration written, got {:?}",
        first.body
    );
    assert!(
        minted.iter().all(|id| !id.is_empty() && id != "<absent>") && minted[0] != minted[1],
        "expected each resource configuration to carry an identifier of its own, got {minted:?}"
    );
    // The names and Regions are reported as written, beside the identifier the service added.
    assert_eq!(
        first
            .body
            .get("resourceConfigurations")
            .and_then(Value::as_array)
            .map(|written| written
                .iter()
                .map(|configuration| (
                    configuration.get("name").cloned(),
                    configuration.get("region").cloned()
                ))
                .collect::<Vec<_>>()),
        Some(vec![
            (Some(json!("curated")), Some(json!("us-east-1"))),
            (Some(json!("raw")), Some(json!("us-west-2"))),
        ]),
        "expected the resource configurations as written, got {:?}",
        first.body
    );

    // A rewrite that still names one of them keeps the identifier already minted for it, and
    // the one it names for the first time gets a fresh identifier.
    let rewritten = dz
        .call(
            "PUT",
            &configuration_path(&domain, &blueprint),
            Some(json!({
                "enabledRegions": ["us-east-1"],
                "resourceConfigurations": [
                    resource("raw", "us-west-2"),
                    resource("archive", "us-east-1"),
                ],
            })),
        )
        .await;
    assert_eq!(
        rewritten.status, 200,
        "expected 200 from the rewrite, got {} {:?}",
        rewritten.status, rewritten.body
    );
    let after = resource_identifiers(&rewritten);
    assert_eq!(
        after.first(),
        minted.get(1),
        "expected the resource configuration named again to keep its identifier, got {after:?} \
         after {minted:?}"
    );
    assert!(
        after.len() == 2 && !minted.contains(&after[1]),
        "expected a resource configuration named for the first time to get a fresh identifier, \
         got {after:?} after {minted:?}"
    );

    // And the read reports the same identifiers, so one a caller was handed goes on resolving
    // to the same resource configuration.
    let read = dz
        .call("GET", &configuration_path(&domain, &blueprint), None)
        .await;
    assert_eq!(
        (read.status, resource_identifiers(&read)),
        (200, after.clone()),
        "expected the read to report the stored identifiers, got {} {:?}",
        read.status,
        read.body
    );
}

#[tokio::test]
async fn a_configuration_call_is_denied_outside_a_served_domain_and_misses_without_a_record() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-configuration-refusals").await;
    let blueprint = blueprint_id(&dz, &domain, "DefaultDataWarehouse").await;
    let write = json!({ "enabledRegions": ["us-east-1"] });

    // The rows differ along the FORM of a domain identifier `DomainId`'s modelled pattern
    // `^dzd[-_][a-zA-Z0-9_-]{1,36}$` admits, so nothing refuses them before a handler runs,
    // crossed with the two calls.
    for unserved in [
        "dzd_noconfigurationdomain0".to_string(),
        "dzd-noconfigurationdomain1".to_string(),
        "dzd_c".to_string(),
        format!("dzd_{}", "c".repeat(36)),
    ] {
        for (operation, method, body) in [
            (
                "PutEnvironmentBlueprintConfiguration",
                "PUT",
                Some(write.clone()),
            ),
            ("GetEnvironmentBlueprintConfiguration", "GET", None),
        ] {
            let answer = dz
                .call(method, &configuration_path(&unserved, &blueprint), body)
                .await;
            assert_eq!(
                (
                    answer.status,
                    answer.error_code.as_str(),
                    answer.s("message")
                ),
                (
                    403,
                    "AccessDeniedException",
                    format!("User is not permitted to perform operation: {operation}")
                ),
                "case {unserved:?} through {operation}: expected the modelled denial, got {} \
                 {:?}",
                answer.status,
                answer.body
            );
            assert!(
                answer.body.get("environmentBlueprintId").is_none(),
                "case {unserved:?} through {operation}: a denied call reports no \
                 configuration, got {:?}",
                answer.body
            );
        }
    }

    // Inside a domain the caller may act in, an identifier the domain holds no blueprint
    // under configures nothing. The rows differ along how the identifier fails to name one
    // of this domain's blueprints: never minted, or minted for another domain.
    let foreign = blueprint_id(
        &dz,
        &dz.available_domain("blueprint-configuration-neighbour").await,
        "DefaultDataWarehouse",
    )
    .await;
    for (case, identifier) in [
        ("an id nothing minted", "nosuchblueprint".to_string()),
        ("a blueprint of another domain", foreign),
    ] {
        let answer = dz
            .call(
                "PUT",
                &configuration_path(&domain, &identifier),
                Some(write.clone()),
            )
            .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                404,
                "ResourceNotFoundException",
                "Environment blueprint not found".to_string()
            ),
            "case {case:?}: expected the modelled miss, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // A blueprint nothing has configured has no configuration to report — and neither has an
    // identifier naming no blueprint at all, which is the same miss.
    for (case, identifier) in [
        ("a blueprint nothing has configured", blueprint.clone()),
        ("an id nothing minted", "nosuchblueprint".to_string()),
    ] {
        let answer = dz
            .call("GET", &configuration_path(&domain, &identifier), None)
            .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                404,
                "ResourceNotFoundException",
                "Environment blueprint configuration not found".to_string()
            ),
            "case {case:?}: expected the modelled miss, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // `enabledRegions` is the one member the write marks required
    // (smithy_query operation="PutEnvironmentBlueprintConfiguration"), so a write that
    // carries none is refused at the request boundary rather than stored.
    let without = dz
        .call(
            "PUT",
            &configuration_path(&domain, &blueprint),
            Some(json!({ "manageAccessRoleArn": role("DataZoneManageAccess") })),
        )
        .await;
    assert_eq!(
        (without.status, without.error_code.as_str()),
        (400, "ValidationException"),
        "expected a write naming no enabledRegions to be refused, got {} {:?}",
        without.status,
        without.body
    );
    let still_absent = dz
        .call("GET", &configuration_path(&domain, &blueprint), None)
        .await;
    assert_eq!(
        (still_absent.status, still_absent.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "expected a refused write to store nothing, got {} {:?}",
        still_absent.status,
        still_absent.body
    );
}

/// Write a configuration for `blueprint` of `domain` the way a client does, naming
/// `marker` as its manage-access role so a later read can only have come from this write.
async fn configure(dz: &Emulator, domain: &str, blueprint: &str, marker: &str) {
    let written = dz
        .call(
            "PUT",
            &configuration_path(domain, blueprint),
            Some(json!({
                "enabledRegions": ["us-east-1"],
                "manageAccessRoleArn": role(marker),
            })),
        )
        .await;
    assert_eq!(
        written.status, 200,
        "configuring blueprint {blueprint:?} of {domain:?}: expected 200, got {} {:?}",
        written.status, written.body
    );
}

#[tokio::test]
async fn a_delete_takes_one_blueprints_configuration_and_leaves_every_other() {
    let dz = Emulator::new();
    let domain = dz.available_domain("blueprint-configuration-deletes").await;
    let neighbour = dz
        .available_domain("blueprint-configuration-delete-neighbour")
        .await;
    let held: Vec<(String, String)> = blueprints(&dz, &domain).await.into_iter().collect();
    assert!(
        held.len() > 1,
        "expected a domain to hold several blueprints to tell one delete from another, got \
         {held:?}"
    );
    let next_door = blueprint_id(&dz, &neighbour, "DefaultDataLake").await;

    for (name, id) in &held {
        configure(&dz, &domain, id, &format!("ManageAccess-{name}")).await;
    }
    configure(&dz, &neighbour, &next_door, "ManageAccess-Neighbour").await;

    // The rows are the blueprints of the domain, deleted one at a time: after each delete the
    // blueprint addressed carries no configuration, while every blueprint not yet addressed —
    // and the blueprint of the other domain — still carries the one its own write stated.
    for (index, (name, id)) in held.iter().enumerate() {
        let deleted = dz
            .call("DELETE", &configuration_path(&domain, id), None)
            .await;
        assert_eq!(
            (deleted.status, deleted.raw.is_empty()),
            (204, true),
            "case {name:?}: expected an empty 204 from the delete, got {} {:?}",
            deleted.status,
            deleted.body
        );

        let read = dz.call("GET", &configuration_path(&domain, id), None).await;
        assert_eq!(
            (read.status, read.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {name:?}: expected the deleted configuration to be gone, got {} {:?}",
            read.status,
            read.body
        );
        // The blueprint itself is NOT deleted with its configuration: it is still one of the
        // blueprints the domain holds, so it can be configured again.
        assert!(
            blueprints(&dz, &domain).await.contains_key(name),
            "case {name:?}: expected the blueprint itself to survive its configuration, got {:?}",
            blueprints(&dz, &domain).await
        );

        for (still, still_id) in &held[index + 1..] {
            let kept = dz
                .call("GET", &configuration_path(&domain, still_id), None)
                .await;
            assert_eq!(
                (kept.status, kept.s("manageAccessRoleArn")),
                (200, role(&format!("ManageAccess-{still}"))),
                "case {name:?}: expected {still:?} to keep its own configuration, got {} {:?}",
                kept.status,
                kept.body
            );
        }
        let elsewhere = dz
            .call("GET", &configuration_path(&neighbour, &next_door), None)
            .await;
        assert_eq!(
            (elsewhere.status, elsewhere.s("manageAccessRoleArn")),
            (200, role("ManageAccess-Neighbour")),
            "case {name:?}: expected the other domain's configuration to be untouched, got {} \
             {:?}",
            elsewhere.status,
            elsewhere.body
        );
    }

    // A blueprint whose configuration was taken takes a new one, which the read then reports:
    // the delete removed the record, not the blueprint's ability to carry one.
    let (name, id) = &held[0];
    configure(&dz, &domain, id, "ManageAccess-Rewritten").await;
    let rewritten = dz.call("GET", &configuration_path(&domain, id), None).await;
    assert_eq!(
        (rewritten.status, rewritten.s("manageAccessRoleArn")),
        (200, role("ManageAccess-Rewritten")),
        "case {name:?}: expected a configuration written after the delete to be reported, got {} \
         {:?}",
        rewritten.status,
        rewritten.body
    );
}

#[tokio::test]
async fn a_delete_with_nothing_to_take_answers_the_same_empty_204() {
    let dz = Emulator::new();
    let domain = dz
        .available_domain("blueprint-configuration-delete-repeats")
        .await;
    let unconfigured = blueprint_id(&dz, &domain, "DefaultDataLake").await;
    let configured = blueprint_id(&dz, &domain, "DefaultDataWarehouse").await;
    let foreign = blueprint_id(
        &dz,
        &dz.available_domain("blueprint-configuration-delete-foreign")
            .await,
        "DefaultDataLake",
    )
    .await;
    configure(&dz, &domain, &configured, "ManageAccess-Repeats").await;

    // The rows differ along what the identifier addresses: a blueprint nothing has configured,
    // an identifier nothing minted at all, a blueprint of ANOTHER domain, and a configured
    // blueprint whose record the first attempt takes. The operation declares no not-found
    // error and is modelled `@idempotent` (smithy_query
    // operation="DeleteEnvironmentBlueprintConfiguration"), so every attempt of every row
    // answers the same empty 204 and leaves the blueprint with no configuration.
    for (case, identifier) in [
        ("a blueprint nothing has configured", unconfigured.clone()),
        ("an id nothing minted", "nosuchblueprint".to_string()),
        ("a blueprint of another domain", foreign),
        ("a configured blueprint, deleted twice", configured.clone()),
    ] {
        for attempt in 1..=2 {
            let deleted = dz
                .call("DELETE", &configuration_path(&domain, &identifier), None)
                .await;
            assert_eq!(
                (deleted.status, deleted.raw.is_empty()),
                (204, true),
                "case {case:?} attempt {attempt}: expected an empty 204, got {} {:?}",
                deleted.status,
                deleted.body
            );
        }
        let read = dz
            .call("GET", &configuration_path(&domain, &identifier), None)
            .await;
        assert_eq!(
            (
                read.status,
                read.error_code.as_str(),
                read.s("message")
            ),
            (
                404,
                "ResourceNotFoundException",
                "Environment blueprint configuration not found".to_string()
            ),
            "case {case:?}: expected no configuration to be reported afterwards, got {} {:?}",
            read.status,
            read.body
        );
    }

    // A delete scoped to a domain this store serves no domain for is denied before anything
    // about the blueprint is looked at, and takes nothing. The rows differ along the FORM of a
    // domain identifier `DomainId`'s modelled pattern `^dzd[-_][a-zA-Z0-9_-]{1,36}$` admits, so
    // nothing refuses them before the handler runs.
    configure(&dz, &domain, &unconfigured, "ManageAccess-Denials").await;
    for unserved in [
        "dzd_nodeletedomain0".to_string(),
        "dzd-nodeletedomain1".to_string(),
        "dzd_d".to_string(),
        format!("dzd_{}", "d".repeat(36)),
    ] {
        let answer = dz
            .call(
                "DELETE",
                &configuration_path(&unserved, &unconfigured),
                None,
            )
            .await;
        assert_eq!(
            (
                answer.status,
                answer.error_code.as_str(),
                answer.s("message")
            ),
            (
                403,
                "AccessDeniedException",
                "User is not permitted to perform operation: \
                 DeleteEnvironmentBlueprintConfiguration"
                    .to_string()
            ),
            "case {unserved:?}: expected the modelled denial, got {} {:?}",
            answer.status,
            answer.body
        );
    }
    let kept = dz
        .call("GET", &configuration_path(&domain, &unconfigured), None)
        .await;
    assert_eq!(
        (kept.status, kept.s("manageAccessRoleArn")),
        (200, role("ManageAccess-Denials")),
        "expected a denied delete to take nothing, got {} {:?}",
        kept.status,
        kept.body
    );
}
