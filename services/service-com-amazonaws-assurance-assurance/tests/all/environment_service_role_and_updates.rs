// SPDX-License-Identifier: CC0-1.0

//! The role a governance environment assumes, and what an update to an environment leaves
//! behind, end to end over this service's own `rpcv2Cbor` wire.
//!
//! Every case drives the real request path — `MultiServiceRouter::dispatch` over this service
//! mounted on one shared engine, through the harness this crate's suites share — and every
//! assertion is about what the service PERSISTED: the environment is read back through
//! `GetEnvironment` rather than from what the mutating call answered.
//!
//! The rules these cases pin:
//!
//! * the role a service assumes to do an account's work is reported on the resource it does
//!   that work for, derived from the accounts in scope rather than from the request: an
//!   environment evaluating its own account reports this account's service-linked role, and
//!   one whose evaluation covers an organization reports none, because the role it assumes
//!   there belongs to each member account;
//! * an accepted update writes the members the request carried into the record every later
//!   read reports, and leaves every member it omitted exactly as it was — including the
//!   identity the record was selected by;
//! * a member whose documented removal is a value rather than an absence (an empty string for
//!   the KMS key, the `disabled` and `cleared` arms of the two update unions) is removed by
//!   that value and reported as the absent member;
//! * organizational unit scoping is valid only where the environment evaluates an
//!   organization, so an update that would set it elsewhere is refused with the wording the
//!   create is refused with and writes nothing;
//! * the Regions an environment evaluates are a set, so a Region named twice is refused by
//!   both calls that write the list, each leaving the store as it was.

use service_com_amazonaws_assurance_assurance::ops::types::{
    CreateEnvironmentInput, CreateEnvironmentOutput, Environment, EnvironmentLookup,
    GetEnvironmentInput, GetEnvironmentOutput, IdentityStoreConfig, IdentityStoreUpdate,
    OrganizationalUnitIdsUpdate, UpdateEnvironmentInput, UpdateEnvironmentOutput,
    CREATE_ENVIRONMENT_INPUT_SCHEMA, GET_ENVIRONMENT_INPUT_SCHEMA, UPDATE_ENVIRONMENT_INPUT_SCHEMA,
};
use service_com_amazonaws_assurance_assurance::state;

use crate::environment_and_project_lifecycle::{assert_envelope, assert_failure, Answer, Assurance};

/// The Region the shared harness signs every request for, which is therefore the Region an
/// identity store this service stores is reported in.
const REGION: &str = "eu-west-1";

/// The description every environment in this suite is created with, so a row that changes it
/// and a row that leaves it alone are told apart by the read.
const CREATED_DESCRIPTION: &str = "As the create worded it.";

/// The IAM Identity Center instance every environment in this suite is created against.
const CREATED_INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-0123456789abcdef";

/// An IAM role ARN in this account, which is the form `IamRoleArn` admits
/// (`smithy_query(query="shape",shape="IamRoleArn")`: `^arn:aws[a-zA-Z-]*:iam::[0-9]{12}:role/.+$`).
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", engine::emulator_account_id())
}

/// A KMS key ARN in this account and Region, the form `KmsKeyArn` admits.
fn key_arn(key: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{}:key/{key}",
        engine::emulator_account_id()
    )
}

/// The service-linked role ARN an environment that evaluates this account reports.
///
/// Written here from the layout every service-linked role carries —
/// `role/aws-service-role/<service principal>/<role name>` under this account, with no Region
/// because IAM is global — so the case checks the ARN the service reports against the form
/// rather than against the same expression that built it.
fn expected_service_linked_role() -> String {
    format!(
        "arn:aws:iam::{}:role/aws-service-role/{}/{}",
        engine::emulator_account_id(),
        state::SERVICE_PRINCIPAL,
        state::SERVICE_LINKED_ROLE_NAME
    )
}

/// The organizational units an organization environment in this suite is scoped to.
fn created_units() -> Vec<String> {
    vec!["ou-a1b2-11111111".to_string(), "ou-a1b2-22222222".to_string()]
}

/// The create every update case starts from: an environment carrying each member an update
/// can change, scoped to `scope`.
fn created_input(name: &str, scope: &str) -> CreateEnvironmentInput {
    CreateEnvironmentInput {
        environment_name: name.to_string(),
        description: Some(CREATED_DESCRIPTION.to_string()),
        operator_role: Some(role_arn("assurance-operator")),
        kms_key_arn: Some(key_arn("1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d")),
        identity_store: Some(IdentityStoreConfig {
            instance_arn: CREATED_INSTANCE_ARN.to_string(),
            identity_center_role: role_arn("assurance-identity-center"),
        }),
        regions: Some(vec![REGION.to_string(), "us-east-1".to_string()]),
        environment_scope: Some(scope.to_string()),
        organizational_unit_ids: (scope == state::ORGANIZATION_ENVIRONMENT_SCOPE)
            .then(created_units),
        ..Default::default()
    }
}

/// Create one environment and answer its ARN.
async fn create_ok(emulator: &Assurance, case: &str, input: &CreateEnvironmentInput) -> String {
    let created = emulator
        .call("CreateEnvironment", CREATE_ENVIRONMENT_INPUT_SCHEMA, input)
        .await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: creating the environment expected 200, got {} with body {}",
        created.status,
        created.render()
    );
    created.decode::<CreateEnvironmentOutput>(case).environment_arn
}

/// Read one environment back by its ARN.
async fn get_environment(emulator: &Assurance, environment: &str) -> Answer {
    emulator
        .call(
            "GetEnvironment",
            GET_ENVIRONMENT_INPUT_SCHEMA,
            &GetEnvironmentInput {
                lookup: EnvironmentLookup::environmentArn(environment.to_string()),
            },
        )
        .await
}

/// Read one environment back, asserting the read itself succeeded.
async fn read_ok(emulator: &Assurance, case: &str, environment: &str) -> Environment {
    let read = get_environment(emulator, environment).await;
    assert_eq!(
        read.status,
        200,
        "case {case:?}: reading the environment back expected 200, got {} with body {}",
        read.status,
        read.render()
    );
    assert_envelope(case, &read);
    read.decode::<GetEnvironmentOutput>(case).environment
}

/// Send one update to `environment`.
async fn update_environment(
    emulator: &Assurance,
    environment: &str,
    update: &UpdateEnvironmentInput,
) -> Answer {
    emulator
        .call(
            "UpdateEnvironment",
            UPDATE_ENVIRONMENT_INPUT_SCHEMA,
            &UpdateEnvironmentInput {
                environment_arn: environment.to_string(),
                ..update.clone()
            },
        )
        .await
}

/// What the read must report once one update has been accepted: the whole environment, so a
/// row states both what its update changed and what it left alone.
struct Expected {
    description: Option<String>,
    operator_role: Option<String>,
    kms_key_arn: Option<String>,
    regions: Option<Vec<String>>,
    scope: &'static str,
    organizational_unit_ids: Option<Vec<String>>,
    /// The identity store as the read reports it: the instance ARN together with the role.
    identity_store: Option<(String, String)>,
}

impl Expected {
    /// The environment exactly as `created_input` made it under `scope` — the starting point
    /// every row states its own change against.
    fn as_created(scope: &'static str) -> Self {
        Self {
            description: Some(CREATED_DESCRIPTION.to_string()),
            operator_role: Some(role_arn("assurance-operator")),
            kms_key_arn: Some(key_arn("1a2b3c4d-5e6f-7a8b-9c0d-1e2f3a4b5c6d")),
            regions: Some(vec![REGION.to_string(), "us-east-1".to_string()]),
            scope,
            organizational_unit_ids: (scope == state::ORGANIZATION_ENVIRONMENT_SCOPE)
                .then(created_units),
            identity_store: Some((
                CREATED_INSTANCE_ARN.to_string(),
                role_arn("assurance-identity-center"),
            )),
        }
    }
}

/// One update to drive against one freshly created environment.
struct UpdateCase {
    case: &'static str,
    /// The scope the environment is created with, which is what the update changes from.
    created_scope: &'static str,
    update: UpdateEnvironmentInput,
    expected: Expected,
}

/// The update table: the rows differ along what the rule generalises over — which members the
/// update carries, whether a member is replaced or removed, how many values a replacement list
/// carries, and which scope the environment is moved between.
fn update_cases() -> Vec<UpdateCase> {
    let single = state::DEFAULT_ENVIRONMENT_SCOPE;
    let organization = state::ORGANIZATION_ENVIRONMENT_SCOPE;
    vec![
        UpdateCase {
            case: "no member at all, which changes nothing",
            created_scope: single,
            update: UpdateEnvironmentInput::default(),
            expected: Expected::as_created(single),
        },
        UpdateCase {
            case: "the description alone",
            created_scope: single,
            update: UpdateEnvironmentInput {
                description: Some("As the update reworded it.".to_string()),
                ..Default::default()
            },
            expected: Expected {
                description: Some("As the update reworded it.".to_string()),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            // `EnvironmentDescription` is modelled `length ..512`
            // (`smithy_query(query="shape",shape="EnvironmentDescription")`), so this is the
            // longest description an update may carry.
            case: "a description at its published maximum length",
            created_scope: single,
            update: UpdateEnvironmentInput {
                description: Some("d".repeat(512)),
                ..Default::default()
            },
            expected: Expected {
                description: Some("d".repeat(512)),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the operator role alone",
            created_scope: single,
            update: UpdateEnvironmentInput {
                operator_role: Some(role_arn("assurance-operator-2")),
                ..Default::default()
            },
            expected: Expected {
                operator_role: Some(role_arn("assurance-operator-2")),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the regions replaced by a single Region",
            created_scope: single,
            update: UpdateEnvironmentInput {
                regions: Some(vec!["us-west-2".to_string()]),
                ..Default::default()
            },
            expected: Expected {
                regions: Some(vec!["us-west-2".to_string()]),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the regions emptied, which is every Region in the partition",
            created_scope: single,
            update: UpdateEnvironmentInput {
                regions: Some(Vec::new()),
                ..Default::default()
            },
            expected: Expected {
                regions: Some(Vec::new()),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the KMS key replaced",
            created_scope: single,
            update: UpdateEnvironmentInput {
                kms_key_arn: Some(key_arn("9f8e7d6c-5b4a-3928-1706-f5e4d3c2b1a0")),
                ..Default::default()
            },
            expected: Expected {
                kms_key_arn: Some(key_arn("9f8e7d6c-5b4a-3928-1706-f5e4d3c2b1a0")),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the KMS key removed with the empty string",
            created_scope: single,
            update: UpdateEnvironmentInput {
                kms_key_arn: Some(String::new()),
                ..Default::default()
            },
            expected: Expected {
                kms_key_arn: None,
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the identity store reconfigured",
            created_scope: single,
            update: UpdateEnvironmentInput {
                identity_store: Some(IdentityStoreUpdate::Config(IdentityStoreConfig {
                    instance_arn: "arn:aws:sso:::instance/ssoins-fedcba9876543210".to_string(),
                    identity_center_role: role_arn("assurance-identity-center-2"),
                })),
                ..Default::default()
            },
            expected: Expected {
                identity_store: Some((
                    "arn:aws:sso:::instance/ssoins-fedcba9876543210".to_string(),
                    role_arn("assurance-identity-center-2"),
                )),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the identity store disabled",
            created_scope: single,
            update: UpdateEnvironmentInput {
                identity_store: Some(IdentityStoreUpdate::Disabled(true)),
                ..Default::default()
            },
            expected: Expected {
                identity_store: None,
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the identity store not disabled, which leaves the configuration",
            created_scope: single,
            update: UpdateEnvironmentInput {
                identity_store: Some(IdentityStoreUpdate::Disabled(false)),
                ..Default::default()
            },
            expected: Expected::as_created(single),
        },
        UpdateCase {
            case: "several members at once",
            created_scope: single,
            update: UpdateEnvironmentInput {
                description: Some("Reworded, rekeyed and re-scoped.".to_string()),
                operator_role: Some(role_arn("assurance-operator-3")),
                kms_key_arn: Some(String::new()),
                regions: Some(vec!["eu-central-1".to_string(), "ap-south-1".to_string()]),
                ..Default::default()
            },
            expected: Expected {
                description: Some("Reworded, rekeyed and re-scoped.".to_string()),
                operator_role: Some(role_arn("assurance-operator-3")),
                kms_key_arn: None,
                regions: Some(vec!["eu-central-1".to_string(), "ap-south-1".to_string()]),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "the scope moved to an organization together with its units",
            created_scope: single,
            update: UpdateEnvironmentInput {
                environment_scope: Some(state::ORGANIZATION_ENVIRONMENT_SCOPE.to_string()),
                organizational_unit_ids: Some(
                    OrganizationalUnitIdsUpdate::organizationalUnitIds(vec![
                        "ou-c3d4-33333333".to_string(),
                    ]),
                ),
                ..Default::default()
            },
            expected: Expected {
                scope: organization,
                organizational_unit_ids: Some(vec!["ou-c3d4-33333333".to_string()]),
                ..Expected::as_created(single)
            },
        },
        UpdateCase {
            case: "an organization environment's units replaced",
            created_scope: organization,
            update: UpdateEnvironmentInput {
                organizational_unit_ids: Some(
                    OrganizationalUnitIdsUpdate::organizationalUnitIds(vec![
                        "ou-c3d4-44444444".to_string(),
                        "ou-c3d4-55555555".to_string(),
                        "ou-c3d4-66666666".to_string(),
                    ]),
                ),
                ..Default::default()
            },
            expected: Expected {
                organizational_unit_ids: Some(vec![
                    "ou-c3d4-44444444".to_string(),
                    "ou-c3d4-55555555".to_string(),
                    "ou-c3d4-66666666".to_string(),
                ]),
                ..Expected::as_created(organization)
            },
        },
        UpdateCase {
            case: "an organization environment's unit scoping cleared",
            created_scope: organization,
            update: UpdateEnvironmentInput {
                organizational_unit_ids: Some(OrganizationalUnitIdsUpdate::Cleared(true)),
                ..Default::default()
            },
            expected: Expected {
                organizational_unit_ids: None,
                ..Expected::as_created(organization)
            },
        },
        UpdateCase {
            case: "an organization environment's unit scoping not cleared",
            created_scope: organization,
            update: UpdateEnvironmentInput {
                organizational_unit_ids: Some(OrganizationalUnitIdsUpdate::Cleared(false)),
                ..Default::default()
            },
            expected: Expected::as_created(organization),
        },
        UpdateCase {
            case: "the scope reverted to the single account it was created in",
            created_scope: organization,
            update: UpdateEnvironmentInput {
                environment_scope: Some(state::DEFAULT_ENVIRONMENT_SCOPE.to_string()),
                ..Default::default()
            },
            expected: Expected {
                scope: single,
                organizational_unit_ids: None,
                ..Expected::as_created(organization)
            },
        },
    ]
}

/// Assert the environment a read reported is the one the row expects, member by member.
fn assert_matches(case: &str, environment: &Environment, expected: &Expected) {
    assert_eq!(
        environment.description, expected.description,
        "case {case:?}: expected the description {:?}, got {:?}",
        expected.description, environment.description
    );
    assert_eq!(
        environment.operator_role, expected.operator_role,
        "case {case:?}: expected the operator role {:?}, got {:?}",
        expected.operator_role, environment.operator_role
    );
    assert_eq!(
        environment.kms_key_arn, expected.kms_key_arn,
        "case {case:?}: expected the KMS key {:?}, got {:?}",
        expected.kms_key_arn, environment.kms_key_arn
    );
    assert_eq!(
        environment.regions, expected.regions,
        "case {case:?}: expected the regions {:?}, got {:?}",
        expected.regions, environment.regions
    );
    assert_eq!(
        environment.environment_scope.as_deref(),
        Some(expected.scope),
        "case {case:?}: expected the scope {:?}, got {:?}",
        expected.scope,
        environment.environment_scope
    );
    assert_eq!(
        environment.organizational_unit_ids, expected.organizational_unit_ids,
        "case {case:?}: expected the organizational units {:?}, got {:?}",
        expected.organizational_unit_ids, environment.organizational_unit_ids
    );
    let reported_store = environment.identity_store.as_ref().map(|store| {
        (
            store.instance_arn.clone().unwrap_or_default(),
            store.identity_center_role.clone().unwrap_or_default(),
        )
    });
    assert_eq!(
        reported_store, expected.identity_store,
        "case {case:?}: expected the identity store {:?}, got {:?}",
        expected.identity_store, environment.identity_store
    );
    // The role the environment assumes follows the accounts it evaluates, whichever call
    // last set the scope.
    let expected_role = (expected.scope != state::ORGANIZATION_ENVIRONMENT_SCOPE)
        .then(expected_service_linked_role);
    assert_eq!(
        environment.service_role, expected_role,
        "case {case:?}: expected the service role {expected_role:?}, got {:?}",
        environment.service_role
    );
}

#[tokio::test]
async fn an_environment_reports_the_service_linked_role_of_the_accounts_it_evaluates() {
    let emulator = Assurance::new();

    // The rows differ along the one thing the rule reads: which accounts the environment
    // evaluates, including the environment that named no scope at all and so evaluates the
    // account it was created in.
    for (case, scope, expects_role) in [
        (
            "no scope at all, which is the single account it was created in",
            None,
            true,
        ),
        (
            "an explicit single-account scope",
            Some(state::DEFAULT_ENVIRONMENT_SCOPE),
            true,
        ),
        (
            "an organization scope, whose role belongs to each member account",
            Some(state::ORGANIZATION_ENVIRONMENT_SCOPE),
            false,
        ),
    ] {
        let name = format!("role-{}", scope.unwrap_or("default").to_lowercase());
        let environment = create_ok(
            &emulator,
            case,
            &CreateEnvironmentInput {
                environment_name: name,
                environment_scope: scope.map(str::to_string),
                ..Default::default()
            },
        )
        .await;

        let read = read_ok(&emulator, case, &environment).await;
        let expected = expects_role.then(expected_service_linked_role);
        assert_eq!(
            read.service_role, expected,
            "case {case:?}: expected the service role {expected:?}, got {:?}",
            read.service_role
        );
    }
}

#[tokio::test]
async fn an_update_is_what_every_later_read_of_the_environment_reports() {
    let emulator = Assurance::new();

    for (index, UpdateCase { case, created_scope, update, expected }) in
        update_cases().into_iter().enumerate()
    {
        // One environment per row, named apart so no row reads another's record.
        let environment = create_ok(
            &emulator,
            case,
            &created_input(&format!("update-env-{index}"), created_scope),
        )
        .await;

        let answered = update_environment(&emulator, &environment, &update).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: expected HTTP 200 from the update, got {} with body {}",
            answered.status,
            answered.render()
        );
        assert_envelope(case, &answered);
        // The modelled output carries no member, so the only thing to read out of it is that
        // it is this operation's output shape at all.
        answered.decode::<UpdateEnvironmentOutput>(case);

        let read = read_ok(&emulator, case, &environment).await;
        assert_matches(case, &read, &expected);
        // The identity the record was selected by is never rewritten by an update.
        assert_eq!(
            read.environment_arn, environment,
            "case {case:?}: expected the environment ARN {environment:?}, got {:?}",
            read.environment_arn
        );
        assert_eq!(
            read.environment_name.as_deref(),
            Some(format!("update-env-{index}").as_str()),
            "case {case:?}: expected the name the create asked for, got {:?}",
            read.environment_name
        );
        assert_eq!(
            read.status,
            state::STATUS_CREATED,
            "case {case:?}: expected the only status the model declares, got {:?}",
            read.status
        );
    }
}

#[tokio::test]
async fn an_update_to_an_environment_that_does_not_exist_is_not_found() {
    let emulator = Assurance::new();
    // Shaped like a reference this service mints, but naming an environment no create made.
    let unknown_id = "00000000-0000-4000-8000-000000000000";

    // Both forms `EnvironmentArn` admits name the same absent environment, so both are
    // refused the same way.
    for (case, reference) in [
        ("the bare id form", unknown_id.to_string()),
        (
            "the whole ARN form",
            state::environment_arn(REGION, unknown_id),
        ),
    ] {
        let refused = update_environment(
            &emulator,
            &reference,
            &UpdateEnvironmentInput {
                description: Some("A description nobody may store.".to_string()),
                ..Default::default()
            },
        )
        .await;
        assert_failure(
            case,
            &refused,
            404,
            "ResourceNotFoundException",
            &state::environment_not_found_message(&reference),
        );
    }
}

#[tokio::test]
async fn a_region_named_twice_in_the_scope_is_refused_by_both_writers() {
    let emulator = Assurance::new();

    // The rows differ along where in the list the repeat sits and how long the list is; the
    // last row names each of the same Regions once, which is a scope of them all and is
    // accepted.
    for (index, (case, regions, repeated)) in [
        (
            "the same Region twice, and nothing else",
            vec!["us-west-2".to_string(), "us-west-2".to_string()],
            Some("us-west-2"),
        ),
        (
            "a repeat separated by other Regions",
            vec![
                "us-west-2".to_string(),
                "eu-west-1".to_string(),
                "ap-south-1".to_string(),
                "eu-west-1".to_string(),
            ],
            Some("eu-west-1"),
        ),
        (
            "a Region named three times",
            vec![
                "ap-south-1".to_string(),
                "ap-south-1".to_string(),
                "ap-south-1".to_string(),
            ],
            Some("ap-south-1"),
        ),
        (
            "each Region named once",
            vec![
                "us-west-2".to_string(),
                "eu-west-1".to_string(),
                "ap-south-1".to_string(),
            ],
            None,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("regions-env-{index}");
        let created = emulator
            .call(
                "CreateEnvironment",
                CREATE_ENVIRONMENT_INPUT_SCHEMA,
                &CreateEnvironmentInput {
                    environment_name: name.clone(),
                    regions: Some(regions.clone()),
                    ..Default::default()
                },
            )
            .await;
        let Some(region) = repeated else {
            assert_eq!(
                created.status,
                200,
                "case {case:?}: expected HTTP 200 from the create, got {} with body {}",
                created.status,
                created.render()
            );
            let environment = created
                .decode::<CreateEnvironmentOutput>(case)
                .environment_arn;
            let read = read_ok(&emulator, case, &environment).await;
            assert_eq!(
                read.regions.as_ref(),
                Some(&regions),
                "case {case:?}: expected the Regions {regions:?}, got {:?}",
                read.regions
            );
            continue;
        };

        assert_failure(
            case,
            &created,
            400,
            "ValidationException",
            &state::duplicate_region_message(region),
        );
        // A refused create stores nothing, so the name it asked for is still free — and the
        // environment that takes it evaluates every Region in the partition, which is the
        // absent list.
        let environment = create_ok(
            &emulator,
            case,
            &CreateEnvironmentInput {
                environment_name: name,
                ..Default::default()
            },
        )
        .await;

        // The update holds its replacement list to the same rule, and a refused update
        // leaves the Regions the environment already evaluates as they were.
        let refused = update_environment(
            &emulator,
            &environment,
            &UpdateEnvironmentInput {
                regions: Some(regions),
                ..Default::default()
            },
        )
        .await;
        assert_failure(
            case,
            &refused,
            400,
            "ValidationException",
            &state::duplicate_region_message(region),
        );
        let read = read_ok(&emulator, case, &environment).await;
        assert_eq!(
            read.regions, None,
            "case {case:?}: expected the Regions the create left, got {:?}",
            read.regions
        );
    }
}

#[tokio::test]
async fn organizational_unit_scoping_is_refused_where_the_environment_evaluates_one_account() {
    let emulator = Assurance::new();
    let message = state::organizational_unit_scope_message();

    // Both arms of the update union say something about unit scoping, so both are refused
    // where the environment the call leaves behind evaluates a single account — whether it
    // was created that way or the same call reverts it to that scope.
    for (index, (case, created_scope, update)) in [
        (
            "a replacement unit list on a single-account environment",
            state::DEFAULT_ENVIRONMENT_SCOPE,
            UpdateEnvironmentInput {
                organizational_unit_ids: Some(
                    OrganizationalUnitIdsUpdate::organizationalUnitIds(vec![
                        "ou-c3d4-77777777".to_string(),
                    ]),
                ),
                ..Default::default()
            },
        ),
        (
            "cleared unit scoping on a single-account environment",
            state::DEFAULT_ENVIRONMENT_SCOPE,
            UpdateEnvironmentInput {
                organizational_unit_ids: Some(OrganizationalUnitIdsUpdate::Cleared(true)),
                ..Default::default()
            },
        ),
        (
            "units set by the same call that reverts the scope to a single account",
            state::ORGANIZATION_ENVIRONMENT_SCOPE,
            UpdateEnvironmentInput {
                environment_scope: Some(state::DEFAULT_ENVIRONMENT_SCOPE.to_string()),
                organizational_unit_ids: Some(
                    OrganizationalUnitIdsUpdate::organizationalUnitIds(vec![
                        "ou-c3d4-88888888".to_string(),
                    ]),
                ),
                ..Default::default()
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let environment = create_ok(
            &emulator,
            case,
            &created_input(&format!("refused-env-{index}"), created_scope),
        )
        .await;

        let refused = update_environment(&emulator, &environment, &update).await;
        assert_failure(case, &refused, 400, "ValidationException", &message);

        // A refused update writes nothing: the environment still reads back exactly as the
        // create left it, description and all.
        let read = read_ok(&emulator, case, &environment).await;
        assert_matches(case, &read, &Expected::as_created(created_scope));
    }
}
