// SPDX-License-Identifier: CC0-1.0

//! The TWO resolutions this crate does for a database named by ARN, and how they compose,
//! driven over the wire through the surfaces that ask each of them.
//!
//! RULE under test: a value a request SUPPLIES as a SAP HANA connection
//! (`RegisterApplication$DatabaseArn`, `UpdateApplicationSettings$DatabaseArn`: "The Amazon
//! Resource Name of the SAP HANA database that replaces the current SAP HANA connection",
//! `smithy_query(query="doc", shape="com.amazonaws.ssmsap#UpdateApplicationSettingsInput",
//! member="DatabaseArn")`) is admitted by what the ARN CAN name — an ARN of this service
//! names the resource its own resource type identifies, and every ARN names a resource of
//! the Region it embeds — whereas a database-scoped call
//! (`PutResourcePermission`, `GetResourcePermission`, `DeleteResourcePermission`, which
//! take a `ResourceArn`) resolves only a database a registration of the Region ALREADY
//! derives. The two are not rivals but a composition: the admitted set is the wider one,
//! and an admitted ARN becomes resolvable exactly when a registration of the Region names
//! it as its database — so at any instant before that, the same ARN is taken as a
//! connection and refused as a permission target with the modelled `ValidationException`
//! (HTTP 400) stating that the database ARN is not valid, and an ARN the admission refuses
//! is resolved by neither surface.
//!
//! The rows span what the rule generalises over: the KIND of resource the ARN names (the
//! connecting application itself, a component of its own SAP system, a SAP HANA database,
//! another service's resource), the ARN's form (the `<type>/<id>` and `<type>:<id>`
//! branches of the modelled `SsmSapArn` pattern), the Region it embeds (this one, another
//! one, none at all), and whether a registration of this Region derives the database it
//! names before and after the connection is taken.
//!
//! Every call goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state`: what the store holds is
//! only believed when an API of this service reports it back, and a change the clock owes
//! is waited out by LOOKING AGAIN until the condition holds (the polls
//! `tests/all/database_arn_region_scope.rs` owns), so no case asserts on elapsed time.

use std::collections::BTreeSet;

use serde_json::json;

use crate::application_lifecycle::{
    hana_component_id, Emulator, Reply, REGION, VALID_REGISTRATION_SID,
};
use crate::database_arn_region_scope::{wait_until_activated, wait_until_databases_are};
use crate::resource_permissions::{
    assert_invalid_database_arn, assert_policy_grants, get as get_permission, policy,
    put as put_permission, RESOURCE_ARN_MEMBER,
};
use crate::resource_tags::{application_arn, database_arn, register, registration};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::PERMISSION_ACTION_TYPE_VALUES;

/// The account every emulated ARN carries, from the core's single source of truth.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// A second Region, so a row can name a resource of a Region the calls do not reach.
const FAR_REGION: &str = "eu-west-1";

/// The input member the connection refusal names, spelled as the model spells it
/// (`smithy_query(query="operation", operation="UpdateApplicationSettings")`).
const DATABASE_ARN_MEMBER: &str = "DatabaseArn";

/// The `DatabaseName` of the credential every registration below carries, so each
/// application derives one database of its own beside the connection a row names.
const OWN_DATABASE: &str = "HDB";

/// An application id nothing registers, so a database ARN built from it names a database
/// no registration of this Region derives.
const UNHELD_APPLICATION: &str = "admission-no-such-application";

/// The counterparty a grant below is made to: a source is who a restore is permitted for,
/// so it need not be a resource of this service at all.
const SOURCE: &str = "arn:aws:iam::000000000000:role/sap-restore";

/// The `PermissionActionType` every grant below is made with — the model's own catalogue,
/// read rather than spelled.
fn action() -> &'static str {
    PERMISSION_ACTION_TYPE_VALUES[0]
}

/// [`SOURCE`] as the set [`assert_policy_grants`] compares a document against.
fn one_source() -> BTreeSet<String> {
    BTreeSet::from([SOURCE.to_string()])
}

/// One row: the ARN a registration of this Region names as its SAP HANA connection, and
/// whether an ARN of that shape CAN name a SAP HANA database of the Region the calls reach.
struct Row {
    /// How an assertion names the row.
    name: &'static str,
    /// The application whose connection the row replaces; one per row, so each row's
    /// update is the only change in flight on its application.
    application_id: &'static str,
    arn: String,
    /// Whether the connection member admits the ARN — the wider of the two resolutions.
    admissible: bool,
}

/// The rows: the ARN kinds, forms and Regions the two resolutions are read off.
fn rows() -> Vec<Row> {
    let component = hana_component_id(VALID_REGISTRATION_SID);
    vec![
        // A database ARN of this Region that no registration derives: the admission reads
        // the ARN alone, so it is taken, while the lookup finds no such database until this
        // very update derives one.
        Row {
            name: "a database ARN of this Region no registration derives",
            application_id: "admission-unheld",
            arn: database_arn(REGION, UNHELD_APPLICATION, "TNT7"),
            admissible: true,
        },
        // Another service's resource, in the colon-segment branch of the modelled pattern:
        // this store cannot know the kind of a resource it holds nothing of.
        Row {
            name: "another service's resource in this Region",
            application_id: "admission-other-service",
            arn: format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:sap-qas"),
            admissible: true,
        },
        // An ARN that embeds NO Region is scoped to none, so every regional endpoint
        // reaches the resource it names.
        Row {
            name: "an ARN that embeds no Region at all",
            application_id: "admission-regionless",
            arn: "arn:aws:s3:::sap-hana-backups/tnt9".to_string(),
            admissible: true,
        },
        // An ARN of this service names the resource its own resource type identifies, so an
        // application's ARN names no database — in either branch of the modelled pattern.
        Row {
            name: "the connecting application's own ARN",
            application_id: "admission-application",
            arn: application_arn(REGION, "admission-application"),
            admissible: false,
        },
        Row {
            name: "an application ARN in the colon-segment form",
            application_id: "admission-application-colon",
            arn: format!("arn:aws:ssm-sap:{REGION}:{ACCOUNT}:application:admission-application-colon"),
            admissible: false,
        },
        Row {
            name: "the SAP HANA component of its own SAP system",
            application_id: "admission-component",
            arn: format!("arn:aws:ssm-sap:{REGION}:{ACCOUNT}:component/admission-component/{component}"),
            admissible: false,
        },
        // A database ARN spelling another Region names a resource of that Region's
        // partition, which this one holds nothing of.
        Row {
            name: "a SAP HANA database of another Region",
            application_id: "admission-far-region",
            arn: database_arn(FAR_REGION, UNHELD_APPLICATION, "TNT7"),
            admissible: false,
        },
    ]
}

/// `UpdateApplicationSettings` naming `database_arn` as `application_id`'s SAP HANA
/// connection.
async fn connect(emulator: &Emulator, application_id: &str, database_arn: &str) -> Reply {
    emulator
        .send(
            "/update-application-settings",
            json!({"ApplicationId": application_id, "DatabaseArn": database_arn}),
        )
        .await
}

/// `DeleteResourcePermission` for `resource`, narrowing by nothing.
async fn revoke(emulator: &Emulator, resource: &str) -> Reply {
    emulator
        .send(
            "/delete-resource-permission",
            json!({"ResourceArn": resource}),
        )
        .await
}

/// Assert that the database-scoped lookup resolves NOTHING for `arn`: all three
/// resource-permission calls refuse it with the modelled `ValidationException` sentence,
/// the grant tagging the input member its refusal is about and the read and the revocation
/// stating the condition alone.
async fn assert_no_permission_target(emulator: &Emulator, case: &str, arn: &str) {
    let granted = put_permission(emulator, arn, action(), SOURCE).await;
    assert_invalid_database_arn(&granted, Some(RESOURCE_ARN_MEMBER), arn, case);
    let read = get_permission(emulator, arn, Some(action())).await;
    assert_invalid_database_arn(&read, None, arn, case);
    let revoked = revoke(emulator, arn).await;
    assert_invalid_database_arn(&revoked, None, arn, case);
}

/// Assert that the database-scoped lookup DOES resolve `arn`: a grant is served and the
/// read reports it back, which is what makes the ARN a target rather than an accepted
/// request.
async fn assert_permission_target(emulator: &Emulator, case: &str, arn: &str) {
    let granted = put_permission(emulator, arn, action(), SOURCE).await;
    assert_policy_grants(&policy(&granted, case), arn, action(), &one_source(), case);
    let read = get_permission(emulator, arn, Some(action())).await;
    assert_policy_grants(&policy(&read, case), arn, action(), &one_source(), case);
}

/// RULE: the ARNs admitted as a SAP HANA connection and the ARNs the database-scoped calls
/// resolve are two different sets that COMPOSE — the connection member admits an ARN by
/// what it can name, the resource-permission calls resolve only a database a registration
/// of the Region already derives, and an admitted ARN joins the second set exactly when the
/// connection naming it has fallen due.
#[tokio::test]
async fn a_supplied_connection_is_admitted_wider_than_the_database_lookup_resolves() {
    let emulator = Emulator::new();
    let rows = rows();

    // Every row is registered first, so the discovery each registration runs is under way
    // for all of them at once rather than one row's wait after another's.
    for row in &rows {
        register(
            &emulator,
            row.name,
            registration(row.application_id, &[], Some(&[OWN_DATABASE])),
        )
        .await;
    }
    for row in &rows {
        wait_until_activated(&emulator, row.name, REGION, row.application_id).await;
    }

    // Before any registration names it, NO row's ARN is a database this Region derives, so
    // the database-scoped calls resolve none of them — whether the connection member would
    // admit the ARN or not.
    for row in &rows {
        let case = format!("{}, before any registration names it", row.name);
        assert_no_permission_target(&emulator, &case, &row.arn).await;
    }

    // The admission: the connection member takes exactly the ARNs that CAN name a SAP HANA
    // database of the Region the call reaches, which is the wider of the two sets — the
    // first rows are taken at the same instant the permission calls above refused them.
    for row in &rows {
        let reply = connect(&emulator, row.application_id, &row.arn).await;
        if row.admissible {
            assert_eq!(
                reply.status, 200,
                "case {:?}: expected 200 from UpdateApplicationSettings, got {reply:?}",
                row.name
            );
        } else {
            assert_invalid_database_arn(&reply, Some(DATABASE_ARN_MEMBER), &row.arn, row.name);
        }
    }

    // The composition: once the accepted connection falls due the application derives that
    // database under exactly the ARN it named, and from that instant the database-scoped
    // calls resolve it — while a refused ARN is derived by nothing and still resolves in
    // none of them.
    let mut resolved = 0usize;
    for row in &rows {
        let own = database_arn(REGION, row.application_id, OWN_DATABASE);
        let mut expected = BTreeSet::from([own]);
        if row.admissible {
            expected.insert(row.arn.clone());
        }
        wait_until_databases_are(&emulator, row.name, REGION, row.application_id, &expected).await;

        let case = format!("{}, once the connection has fallen due", row.name);
        if row.admissible {
            assert_permission_target(&emulator, &case, &row.arn).await;
            resolved += 1;
        } else {
            assert_no_permission_target(&emulator, &case, &row.arn).await;
        }
    }

    // The rows really do span both sides of the rule, so neither half passed vacuously.
    let admitted = rows.iter().filter(|row| row.admissible).count();
    assert_eq!(
        resolved, admitted,
        "expected every one of the {admitted} admitted connection(s) to become a permission \
         target once it had fallen due, got {resolved}"
    );
    assert!(
        admitted > 0 && admitted < rows.len(),
        "expected rows on both sides of the admission, got {admitted} admitted of {} rows",
        rows.len()
    );
}

/// RULE: the admission reads the ARN and the Region alone, so a connection ARN is taken
/// whether or not a registration of the Region derives a database under it — and the
/// database-scoped calls, which resolve only what a registration derives, refuse that same
/// ARN in the same Region until the connection naming it has fallen due. This is the
/// difference between the two resolutions, stated on ONE ARN.
#[tokio::test]
async fn one_arn_is_taken_as_a_connection_before_it_is_a_permission_target() {
    let emulator = Emulator::new();
    let case = "a database ARN of this Region no registration derives";
    let application_id = "admission-one-arn";
    let arn = database_arn(REGION, UNHELD_APPLICATION, "TNT8");

    register(
        &emulator,
        case,
        registration(application_id, &[], Some(&[OWN_DATABASE])),
    )
    .await;
    wait_until_activated(&emulator, case, REGION, application_id).await;

    // The permission surface first, so the refusal is read while the ARN is still an ARN no
    // registration of this Region derives a database under.
    assert_no_permission_target(&emulator, case, &arn).await;

    let reply = connect(&emulator, application_id, &arn).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from UpdateApplicationSettings, got {reply:?}"
    );

    // And the same ARN resolves in the database-scoped calls once — and only once — the
    // connection has fallen due and the application derives it.
    let expected = BTreeSet::from([
        arn.clone(),
        database_arn(REGION, application_id, OWN_DATABASE),
    ]);
    wait_until_databases_are(&emulator, case, REGION, application_id, &expected).await;
    assert_permission_target(&emulator, case, &arn).await;
}
