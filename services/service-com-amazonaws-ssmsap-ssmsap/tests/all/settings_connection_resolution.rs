// SPDX-License-Identifier: CC0-1.0

//! What `UpdateApplicationSettings$DatabaseArn` has to NAME for the update to be taken,
//! driven over the wire.
//!
//! RULE under test: the member carries "The Amazon Resource Name of the SAP HANA database
//! that replaces the current SAP HANA connection" (`smithy_query(query="doc",
//! shape="com.amazonaws.ssmsap#UpdateApplicationSettingsInput", member="DatabaseArn")`),
//! and an update REPLACES what the application holds — so a value that names no SAP HANA
//! database of the Region the call reaches is an input to correct rather than a connection
//! to store: it is refused with the modelled `ValidationException` (HTTP 400) naming the
//! member, and the refusal persists nothing, so the application keeps the connection it
//! had, files no operation record and keeps everything held on the database that connection
//! names. An ARN that CAN name such a database is taken, and once the change falls due the
//! application derives that database under exactly the ARN the update named.
//!
//! Which ARNs CAN name a database of a Region is the ADMISSION this crate does for a
//! database a request supplies by ARN
//! (`service_com_amazonaws_ssmsap_ssmsap::state::arn_names_a_database`, which is also the
//! admission `StoredApplication::databases` derives that connection through): an ARN of
//! this service names the resource its own resource type identifies, and every ARN names a
//! resource of the Region it embeds. It is WIDER than the lookup the database-scoped calls
//! ask — `RegionState::resolve_database`, which the sibling resource-permission calls reach
//! through `RegionState::permission_target` and which resolves only a database a
//! registration of the Region already derives — and the two compose: an admitted ARN is
//! resolvable there from the instant the connection naming it has fallen due, which is what
//! `tests/all/database_arn_admission_and_lookup.rs` pins over both surfaces.
//!
//! The tables span what the rule generalises over: the KIND of resource the ARN names (the
//! naming application itself, another registered application, a component of one, a SAP
//! HANA database, another service's resource), the ARN's form (the `<type>/<id>` and
//! `<type>:<id>` branches of the modelled `SsmSapArn` pattern), the Region it embeds (this
//! one, another one, none at all), and whether a registration of this Region already
//! derives the database it names. The issue's reproduction — the application's own ARN — is
//! ONE row.
//!
//! Every call goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns), so the restJson1 routing, the boundary
//! constraint walk, the handler and the response serialization all run exactly as they do
//! in the emulator binary. Nothing reaches into `crate::state`: what the store holds is
//! only believed when an API of this service reports it back. A change the clock owes is
//! waited out by LOOKING AGAIN until the condition holds (the polls
//! `tests/all/database_arn_region_scope.rs` owns), so no case asserts on elapsed time.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};
use service_com_amazonaws_ssmsap_ssmsap::ops::types::PERMISSION_ACTION_TYPE_VALUES;

use crate::application_lifecycle::{
    hana_component_id, tag_pairs, Emulator, Reply, REGION, VALID_REGISTRATION_SID,
};
use crate::database_arn_region_scope::{reported_arns, wait_until_activated, wait_until_databases_are};
use crate::resource_permissions::{
    assert_invalid_database_arn, assert_policy_grants, get as get_permission, policy,
    put as put_permission,
};
use crate::resource_tags::{application_arn, database_arn, list_tags, register, registration};
use crate::tag_resource::{pairs, tag};

/// The account every emulated ARN carries, from the core's single source of truth.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// A second Region, so a row can name a resource of a Region the call does not reach.
const FAR_REGION: &str = "eu-west-1";

/// The input member the refusal names, spelled as the model spells it
/// (`smithy_query(query="operation", operation="UpdateApplicationSettings")`).
const DATABASE_ARN_MEMBER: &str = "DatabaseArn";

/// The application whose settings the refusal rows update.
const APPLICATION: &str = "connection-guard";

/// The application whose own SAP HANA database the row under test is connected to before
/// the update, so a refusal has a stored connection to be checked against.
const PARTNER: &str = "connection-source";

/// The `DatabaseName` of [`PARTNER`]'s own SAP HANA database.
const PARTNER_DATABASE: &str = "SYSTEMDB";

/// The `DatabaseName` of the credential each registration below carries, so every
/// application derives one database of its own beside its connection.
const OWN_DATABASE: &str = "HDB";

/// The `DatabaseName` of the credential a row ADDS, so a settled update is observable as a
/// database that was not derived before.
const ADDED_DATABASE: &str = "TNT1";

/// The counterparty a grant below is made to: a source is who a restore is permitted for,
/// so it need not be a resource of this service at all.
const SOURCE: &str = "arn:aws:iam::000000000000:role/sap-restore";

/// The `PermissionActionType` every grant below is made with — the model's own catalogue,
/// read rather than spelled.
fn action() -> &'static str {
    PERMISSION_ACTION_TYPE_VALUES[0]
}

/// The tag set the connected database is tagged with, so a read reporting it back is
/// reporting what is persisted on that resource.
fn tags() -> Vec<(String, String)> {
    pairs(&[("env", "prod")])
}

/// [`SOURCE`] as the set [`assert_policy_grants`] compares a document against.
fn one_source() -> BTreeSet<String> {
    BTreeSet::from([SOURCE.to_string()])
}

/// The ARN of [`PARTNER`]'s own SAP HANA database in `region`.
fn partner_database_arn(region: &str) -> String {
    database_arn(region, PARTNER, PARTNER_DATABASE)
}

/// A `RegisterApplication` body for `application_id` with one credential of its own,
/// naming `database_arn` as its SAP HANA connection when a row gives one.
fn registration_body(
    application_id: &str,
    own_database: &str,
    database_arn: Option<&str>,
) -> Value {
    let mut body = registration(application_id, &[], Some(&[own_database]));
    if let Some(arn) = database_arn {
        body.as_object_mut()
            .expect("a registration body is a JSON object")
            .insert("DatabaseArn".to_string(), json!(arn));
    }
    body
}

/// The `ApplicationCredential` list naming `database_name`.
fn credential(database_name: &str) -> Value {
    json!([{
        "DatabaseName": database_name,
        "CredentialType": "ADMIN",
        "SecretId": format!("sap/{database_name}/admin"),
    }])
}

/// `UpdateApplicationSettings` with `body`.
async fn update(emulator: &Emulator, body: Value) -> Reply {
    emulator.send("/update-application-settings", body).await
}

/// `UpdateApplicationSettings` naming `database_arn` as `application_id`'s SAP HANA
/// connection.
async fn connect(emulator: &Emulator, application_id: &str, database_arn: &str) -> Reply {
    update(
        emulator,
        json!({"ApplicationId": application_id, "DatabaseArn": database_arn}),
    )
    .await
}

/// The ARN of every database `ListDatabases` reports for `application_id`.
async fn database_arns(emulator: &Emulator, case: &str, application_id: &str) -> BTreeSet<String> {
    reported_arns(emulator, case, REGION, Some(application_id)).await
}

/// How many operation records this Region holds for `application_id`: a refused call files
/// none, which is how a caller observes that nothing was written.
async fn operation_count(emulator: &Emulator, case: &str, application_id: &str) -> usize {
    let reply = emulator
        .send("/list-operations", json!({"ApplicationId": application_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ListOperations, got {reply:?}"
    );
    reply
        .member("Operations")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// Assert `arn` still holds exactly the tag set and the grant that were placed on it.
async fn assert_still_held(emulator: &Emulator, case: &str, arn: &str) {
    let reply = list_tags(emulator, arn).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from ListTagsForResource for {arn}, got {reply:?}"
    );
    let reported = tag_pairs(reply.member("tags"));
    let expected: BTreeMap<String, String> = tags().into_iter().collect();
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {arn} to still hold {expected:?}, got {reported:?}"
    );
    let document = policy(&get_permission(emulator, arn, Some(action())).await, case);
    assert_policy_grants(&document, arn, action(), &one_source(), case);
}

/// The ARNs an update is refused for: values the modelled `SsmSapArn` pattern admits that
/// name no SAP HANA database of the Region the call reaches.
fn refused_arns() -> Vec<(String, String)> {
    let component = hana_component_id(VALID_REGISTRATION_SID);
    vec![
        (
            "the application's OWN ARN".to_string(),
            application_arn(REGION, APPLICATION),
        ),
        (
            "another registration's application ARN".to_string(),
            application_arn(REGION, PARTNER),
        ),
        (
            "the SAP HANA component of its own SAP system".to_string(),
            format!("arn:aws:ssm-sap:{REGION}:{ACCOUNT}:component/{APPLICATION}/{component}"),
        ),
        (
            // The `<type>:<id>` branch of the modelled pattern names the same KIND of
            // resource the `<type>/<id>` branch does.
            "an application ARN in the colon-segment form".to_string(),
            format!("arn:aws:ssm-sap:{REGION}:{ACCOUNT}:application:{APPLICATION}"),
        ),
        (
            "a SAP HANA database of another Region".to_string(),
            partner_database_arn(FAR_REGION),
        ),
        (
            "another service's resource in another Region".to_string(),
            format!("arn:aws:rds:{FAR_REGION}:{ACCOUNT}:db:sap-qas"),
        ),
    ]
}

/// RULE: an `UpdateApplicationSettings$DatabaseArn` that names no SAP HANA database of the
/// Region the call reaches is refused with the modelled `ValidationException` naming the
/// member, and nothing is written: the application keeps the SAP HANA connection it had,
/// derives the same databases, files no operation record, and everything held on the
/// connected database stays held.
#[tokio::test]
async fn an_update_naming_no_hana_database_is_refused_and_writes_nothing() {
    let emulator = Emulator::new();
    let setup = "the registrations under test";
    let connection = partner_database_arn(REGION);

    register(
        &emulator,
        setup,
        registration_body(PARTNER, PARTNER_DATABASE, None),
    )
    .await;
    register(
        &emulator,
        setup,
        registration_body(APPLICATION, OWN_DATABASE, Some(&connection)),
    )
    .await;
    // An update is only taken once the registration it changes has settled.
    wait_until_activated(&emulator, setup, REGION, APPLICATION).await;

    // What the refusals must leave untouched: the databases the application derives, and
    // the tags and the grant held on the database its connection names.
    let tagged = tag(&emulator, &connection, &tags()).await;
    assert_eq!(
        tagged.status, 200,
        "case {setup:?}: expected 200 from TagResource for {connection}, got {tagged:?}"
    );
    let granted = put_permission(&emulator, &connection, action(), SOURCE).await;
    assert_policy_grants(
        &policy(&granted, setup),
        &connection,
        action(),
        &one_source(),
        setup,
    );
    let expected_databases = BTreeSet::from([
        connection.clone(),
        database_arn(REGION, APPLICATION, OWN_DATABASE),
    ]);
    let before = database_arns(&emulator, setup, APPLICATION).await;
    assert_eq!(
        before, expected_databases,
        "case {setup:?}: expected the application to derive {expected_databases:?}, got \
         {before:?}"
    );
    let records = operation_count(&emulator, setup, APPLICATION).await;

    for (label, arn) in refused_arns() {
        let reply = connect(&emulator, APPLICATION, &arn).await;
        assert_invalid_database_arn(&reply, Some(DATABASE_ARN_MEMBER), &arn, &label);
        assert!(
            reply.member("OperationIds").is_none(),
            "case {label:?}: a refusal files and reports no operation, got {reply:?}"
        );

        // Nothing was written: the same databases, the same records, and the same tags and
        // grant on the connected database.
        let derived = database_arns(&emulator, &label, APPLICATION).await;
        assert_eq!(
            derived, expected_databases,
            "case {label:?}: expected the application to still derive {expected_databases:?}, \
             got {derived:?}"
        );
        let filed = operation_count(&emulator, &label, APPLICATION).await;
        assert_eq!(
            filed, records,
            "case {label:?}: a refused update files no operation record, expected {records} \
             record(s), got {filed}"
        );
        assert_still_held(&emulator, &label, &connection).await;
    }

    // No refusal left a change for the clock to apply either: an application a change is
    // owed on takes no further control call, so an update that adds a credential is SERVED
    // — and once it has fallen due the application derives the added database BESIDE the
    // connection it was registered with, which is the connection no refusal replaced.
    let after = "a credential added once every refusal is past";
    let reply = update(
        &emulator,
        json!({
            "ApplicationId": APPLICATION,
            "CredentialsToAddOrUpdate": credential(ADDED_DATABASE),
        }),
    )
    .await;
    assert_eq!(
        reply.status, 200,
        "case {after:?}: expected 200 from UpdateApplicationSettings, got {reply:?}"
    );
    let mut expected = expected_databases.clone();
    expected.insert(database_arn(REGION, APPLICATION, ADDED_DATABASE));
    wait_until_databases_are(&emulator, after, REGION, APPLICATION, &expected).await;
    assert_still_held(&emulator, after, &connection).await;
}

/// One accepted row: the ARN the update names, and the application it is named for.
struct Served {
    /// How an assertion names the row.
    name: &'static str,
    application_id: &'static str,
    /// The ARN the update names as the application's SAP HANA connection.
    arn: String,
}

/// The rows an update IS taken for: values that can name a SAP HANA database of the Region
/// the call reaches.
fn served_rows() -> Vec<Served> {
    vec![
        Served {
            name: "another registration's own SAP HANA database",
            application_id: "connect-registered",
            arn: partner_database_arn(REGION),
        },
        Served {
            // An ARN of this service names a database whether or not a registration of this
            // Region already derives one under it: the connection is what makes it this
            // application's database.
            name: "a database ARN of this Region no registration holds",
            application_id: "connect-unheld",
            arn: database_arn(REGION, "connect-no-such-application", "TNT7"),
        },
        Served {
            // Another service's resource: this store cannot know the kind of a resource it
            // holds nothing of, so the connection names its database under exactly that ARN.
            name: "another service's resource in this Region",
            application_id: "connect-other-service",
            arn: format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:sap-qas"),
        },
        Served {
            // An ARN that embeds NO Region is scoped to none, so every regional endpoint
            // reaches the resource it names. Its last segment is the name of the database
            // it derives, so it names a database other than the application's own.
            name: "an ARN that embeds no Region at all",
            application_id: "connect-regionless",
            arn: "arn:aws:s3:::sap-hana-backups/tnt9".to_string(),
        },
    ]
}

/// RULE: an `UpdateApplicationSettings$DatabaseArn` that CAN name a SAP HANA database of
/// the Region the call reaches is taken, and once the change the clock owes falls due the
/// application derives that database under exactly the ARN the update named — which is then
/// the database every database-scoped call of this Region resolves.
#[tokio::test]
async fn an_update_naming_a_hana_database_of_this_region_is_taken() {
    let emulator = Emulator::new();
    let setup = "the registrations under test";
    let rows = served_rows();

    register(
        &emulator,
        setup,
        registration_body(PARTNER, PARTNER_DATABASE, None),
    )
    .await;
    for row in &rows {
        register(
            &emulator,
            row.name,
            registration_body(row.application_id, OWN_DATABASE, None),
        )
        .await;
    }
    for row in &rows {
        wait_until_activated(&emulator, row.name, REGION, row.application_id).await;
    }

    for row in &rows {
        let reply = connect(&emulator, row.application_id, &row.arn).await;
        assert_eq!(
            reply.status, 200,
            "case {:?}: expected 200 from UpdateApplicationSettings, got {reply:?}",
            row.name
        );
        let operations = reply
            .member("OperationIds")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(
            operations, 1,
            "case {:?}: one unit of work files one operation record, got {reply:?}",
            row.name
        );
        let message = reply
            .member("Message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            message.contains("SAP HANA database connection"),
            "case {:?}: expected the update to report the connection it changed, got \
             {message:?}",
            row.name
        );
    }

    for row in &rows {
        let expected = BTreeSet::from([
            row.arn.clone(),
            database_arn(REGION, row.application_id, OWN_DATABASE),
        ]);
        wait_until_databases_are(&emulator, row.name, REGION, row.application_id, &expected).await;

        // The connection is a database of this Region, so the database-scoped calls resolve
        // it: what the listing reports and what a grant can be made on are one resolution.
        let granted = put_permission(&emulator, &row.arn, action(), SOURCE).await;
        assert_policy_grants(
            &policy(&granted, row.name),
            &row.arn,
            action(),
            &one_source(),
            row.name,
        );
    }
}

/// RULE: the refusal is about what the request CARRIES, so it is answered before the
/// application the request names is resolved — an update naming an ARN that names no
/// database is refused for the ARN whether or not the `ApplicationId` resolves at all.
#[tokio::test]
async fn the_arn_refusal_precedes_the_application_lookup() {
    let emulator = Emulator::new();
    // Nothing is registered, so every `ApplicationId` below resolves to nothing.
    for (label, arn) in refused_arns() {
        let case = format!("{label}, for an application that was never registered");
        let reply = connect(&emulator, "never-registered", &arn).await;
        assert_invalid_database_arn(&reply, Some(DATABASE_ARN_MEMBER), &arn, &case);
    }

    // The positive control: the SAME unregistered application with an ARN that DOES name a
    // database is refused for the application instead, so the order is what the rule says
    // rather than a refusal of every update.
    let reply = connect(&emulator, "never-registered", &partner_database_arn(REGION)).await;
    assert_eq!(
        reply.status, 404,
        "an update whose ARN names a database is refused for the application it names, got \
         {reply:?}"
    );
}

/// RULE: a refused update is refused WHOLE — the settings such a call also named are not
/// written either, so an update carrying credentials beside an ARN that names no database
/// changes no credential.
#[tokio::test]
async fn a_refused_connection_leaves_the_other_settings_unapplied() {
    let emulator = Emulator::new();
    let case = "credentials beside an ARN naming no database";
    let application_id = "connection-guard-credentials";
    let connection = database_arn(REGION, "connect-no-such-application", "TNT8");

    register(
        &emulator,
        case,
        registration_body(application_id, OWN_DATABASE, None),
    )
    .await;
    wait_until_activated(&emulator, case, REGION, application_id).await;

    let mut body = Map::new();
    body.insert("ApplicationId".to_string(), json!(application_id));
    body.insert(
        "CredentialsToAddOrUpdate".to_string(),
        credential(ADDED_DATABASE),
    );
    body.insert(
        "DatabaseArn".to_string(),
        json!(application_arn(REGION, application_id)),
    );
    let arn = application_arn(REGION, application_id);
    let reply = update(&emulator, Value::Object(body)).await;
    assert_invalid_database_arn(&reply, Some(DATABASE_ARN_MEMBER), &arn, case);

    // A later update that IS taken proves what the refused one left behind: the
    // application derives its own database and the connection this one names, and NOT the
    // database the refused call's credential named.
    let served = connect(&emulator, application_id, &connection).await;
    assert_eq!(
        served.status, 200,
        "case {case:?}: expected 200 from UpdateApplicationSettings, got {served:?}"
    );
    let expected = BTreeSet::from([
        connection.clone(),
        database_arn(REGION, application_id, OWN_DATABASE),
    ]);
    wait_until_databases_are(&emulator, case, REGION, application_id, &expected).await;
}
