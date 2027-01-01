// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ENVIRONMENTS a project of a domain holds.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router — and uses only the response as evidence, so a handler answering from a
//! hardcoded value instead of from the store fails these tests.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A created environment is STORED in the domain addressed, and it is PROVISIONED BY the
//!    blueprint the request named — through the environment profile the environment is made
//!    from, or directly: the `provider` and the `provisioningProperties` the answer reports
//!    are that blueprint's own, the id the create minted resolves through `GetEnvironment`,
//!    and that read reports the record the create answered. A profile NAMES a blueprint, so a
//!    request naming both is answered from the profile's. An environment belongs to its own
//!    domain, so another domain resolves neither its id.
//! 2. Provisioning is ASYNCHRONOUS: the create answers `CREATING` with a `CREATE` deployment
//!    in progress, and the clock owes the environment the status the environment role it holds
//!    earns it, with that deployment complete — which a read materialises without anybody
//!    having written anything. This create takes no environment role at all, so the
//!    environment it makes settles `DISABLED` and only an association of a role moves it on.
//! 3. A member this create takes as an unconstrained `String` that every report of the
//!    environment carries as a CONSTRAINED shape is checked against that shape: a value no
//!    answer could report is refused as the bad input it is, naming the member.
//! 4. The prerequisites are enforced against the store: a project, an environment profile and
//!    an environment blueprint the domain does not hold are each refused as the miss they
//!    are, a request naming neither a profile nor a blueprint is refused for naming nothing
//!    that could provision an environment, a blueprint identifier is refused for a domain of
//!    the newer version (the model's own rule for that member), and a domain this store serves
//!    none of is denied before anything else is looked at.

use crate::harness::{Answer, Emulator};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
// The service's own constants and the one module that words every constraint refusal of this
// service, so a drift between them and the values on the wire fails here.
use service_com_amazonaws_datazone_datazone::service::validation_message::{
    length_violation_message, pattern_violation_message,
};
use service_com_amazonaws_datazone_datazone::state::{
    AWS_ACCOUNT_ID_PATTERN, AWS_REGION_PATTERN, CALLER_USER_PROFILE_ID, DESCRIPTION_MOST_LEN,
    ENVIRONMENT_BLUEPRINT_V1_ONLY_MESSAGE, ENVIRONMENT_CONFIGURATION_ID_PATTERN,
    ENVIRONMENT_NAME_LEAST_LEN, ENVIRONMENT_NAME_MOST_LEN, ENVIRONMENT_NAME_PATTERN,
    ENVIRONMENT_PROFILE_OR_BLUEPRINT_REQUIRED_MESSAGE, ENVIRONMENT_STATUS_CREATING,
    ENVIRONMENT_STATUS_DISABLED,
};

/// A GENEROUS deadline for the provisioning the clock owes an environment: far longer than
/// the service's own span, so a loaded host still reaches it. The wait is for the CONDITION;
/// this only bounds how long it is looked for.
const PROVISIONING_DEADLINE: Duration = Duration::from_secs(60);

/// How long to wait between two looks at a condition the clock owes.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The blueprints Amazon DataZone registers with every domain, as the service reports them.
async fn blueprints(dz: &Emulator, domain: &str) -> Vec<Value> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/environment-blueprints"),
            None,
        )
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
        .unwrap_or_else(|| panic!("a domain holds managed blueprints, got {:?}", listed.body))
}

/// Create one environment profile over `blueprint`, naming `account`/`region` when given.
async fn create_profile(
    dz: &Emulator,
    domain: &str,
    project: &str,
    blueprint: &str,
    name: &str,
    placed: Option<(&str, &str)>,
) -> String {
    let mut body = json!({
        "name": name,
        "environmentBlueprintIdentifier": blueprint,
        "projectIdentifier": project,
    });
    if let Some((account, region)) = placed {
        body["awsAccountId"] = json!(account);
        body["awsAccountRegion"] = json!(region);
    }
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/environment-profiles"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating the environment profile {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Read one environment back.
async fn read_environment(dz: &Emulator, domain: &str, environment: &str) -> Answer {
    dz.call(
        "GET",
        &format!("/v2/domains/{domain}/environments/{environment}"),
        None,
    )
    .await
}

/// Look again until `GetEnvironment` reports `environment` in `status`, or a generous
/// deadline passes. Waits for the CONDITION the clock owes, never for a fixed time.
async fn await_environment_status(
    dz: &Emulator,
    domain: &str,
    environment: &str,
    status: &str,
) -> Answer {
    let started = Instant::now();
    loop {
        let answer = read_environment(dz, domain, environment).await;
        if answer.status == 200 && answer.s("status") == status {
            return answer;
        }
        assert!(
            started.elapsed() < PROVISIONING_DEADLINE,
            "environment {environment:?} never reached {status:?}: last answer {} {:?}",
            answer.status,
            answer.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `environmentProfileId` an answer carries, with the modelled default `""` of that member
/// standing in for an answer that omits it.
fn profile_member(reported: &Value) -> &str {
    reported
        .get("environmentProfileId")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// One environment create this suite drives, spanning what the rule generalises over: the
/// blueprint named through a profile, named directly and named BOTH ways, an environment
/// placed by the request, one placed by its profile, one placed by neither, and the optional
/// members a create may carry.
struct Case {
    label: &'static str,
    body: Value,
    /// The `environmentProfileId` the answer must report — the profile the environment was
    /// made from, or the member's modelled default for one made from a blueprint directly.
    expected_profile: String,
    /// The account and Region the environment must report it is placed in.
    expected_account: String,
    expected_region: String,
}

#[tokio::test]
async fn a_created_environment_is_provisioned_by_its_blueprint_and_read_back() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environments").await;
    let project = dz.project(&domain, "owning project").await;
    let catalog = blueprints(&dz, &domain).await;
    // Two different blueprints, so an environment reporting the one its own request named
    // cannot be confused with one reporting whatever the domain holds first.
    let first = &catalog[0];
    let second = &catalog[catalog.len() - 1];
    let bare_profile = create_profile(
        &dz,
        &domain,
        &project,
        first["id"].as_str().unwrap_or_default(),
        "bare profile",
        None,
    )
    .await;
    let placed_profile = create_profile(
        &dz,
        &domain,
        &project,
        second["id"].as_str().unwrap_or_default(),
        "placed profile",
        // `AwsAccountId` is `^\d{12}$` and `AwsRegion` is `^[a-z]{2}-[a-z]{4,10}-\d$`.
        Some(("123456789012", "eu-central-1")),
    )
    .await;

    // The account and Region a create that names none at all lands in: this emulator's own
    // account, and the Region the harness signs its requests for.
    let own_account = ::engine::emulator_account_id().to_string();
    let signed_region = "us-west-2".to_string();

    let cases = vec![
        Case {
            label: "made from a profile that places no environment",
            body: json!({
                "name": "bare",
                "projectIdentifier": project,
                "environmentProfileIdentifier": bare_profile,
            }),
            expected_profile: bare_profile.clone(),
            expected_account: own_account.clone(),
            expected_region: signed_region.clone(),
        },
        Case {
            label: "placed by the profile it is made from",
            body: json!({
                "name": "placed by its profile",
                "projectIdentifier": project,
                "environmentProfileIdentifier": placed_profile,
            }),
            expected_profile: placed_profile.clone(),
            expected_account: "123456789012".to_string(),
            expected_region: "eu-central-1".to_string(),
        },
        Case {
            label: "placed by the request, over the profile it is made from",
            body: json!({
                "name": "placed by the request",
                "description": "the environment every analytics import goes through",
                "projectIdentifier": project,
                "environmentProfileIdentifier": placed_profile,
                "environmentAccountIdentifier": "210987654321",
                "environmentAccountRegion": "ap-southeast-2",
                "glossaryTerms": ["term-one", "term-two"],
                "userParameters": [{ "name": "bucket", "value": "analytics" }],
                "deploymentOrder": 1,
            }),
            expected_profile: placed_profile.clone(),
            expected_account: "210987654321".to_string(),
            expected_region: "ap-southeast-2".to_string(),
        },
        Case {
            label: "made from a blueprint directly",
            body: json!({
                "name": "from a blueprint",
                "projectIdentifier": project,
                "environmentBlueprintIdentifier": second["id"],
                "environmentConfigurationName": "analytics config",
                "environmentConfigurationId": "analytics-configuration",
            }),
            // Made from no profile at all, so the member carries its modelled default.
            expected_profile: String::new(),
            expected_account: own_account.clone(),
            expected_region: signed_region.clone(),
        },
        Case {
            // A profile NAMES the blueprint an environment made from it is provisioned by, so
            // a request that names a DIFFERENT blueprint beside the profile is answered from
            // the profile's own: the environment is made from the profile.
            label: "naming a profile and a blueprint at once",
            body: json!({
                "name": "profile over blueprint",
                "projectIdentifier": project,
                "environmentProfileIdentifier": bare_profile,
                "environmentBlueprintIdentifier": second["id"],
            }),
            expected_profile: bare_profile.clone(),
            expected_account: own_account.clone(),
            expected_region: signed_region.clone(),
        },
    ];

    let mut minted: Vec<String> = Vec::new();
    for case in &cases {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/environments"),
                Some(case.body.clone()),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: creating the environment: expected 201, got {} {:?}",
            case.label, created.status, created.body
        );
        let created = created.body;
        let id = created["id"].as_str().unwrap_or_default().to_string();

        // The id is the service's own, satisfying `EnvironmentId`'s modelled
        // `^[a-zA-Z0-9_-]{1,36}$`, and no two environments share one.
        assert!(
            !id.is_empty()
                && id.len() <= 36
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'),
            "case {:?}: expected a minted EnvironmentId, got {id:?}",
            case.label
        );
        assert!(
            !minted.contains(&id),
            "case {:?}: expected an unused id, got the already-minted {id:?}",
            case.label
        );
        minted.push(id.clone());

        // The members the service supplies: the domain addressed, the project named and the
        // caller's own principal.
        for (member, expected) in [
            ("domainId", domain.as_str()),
            ("projectId", project.as_str()),
            ("createdBy", CALLER_USER_PROFILE_ID),
        ] {
            assert_eq!(
                created[member].as_str(),
                Some(expected),
                "case {:?}: expected {member} {expected:?}, got {:?}",
                case.label,
                created[member]
            );
        }
        // What the request stated is reported back unchanged, and a member it did not state is
        // reported absent rather than empty.
        for member in [
            "name",
            "description",
            "glossaryTerms",
            "environmentConfigurationName",
            "environmentConfigurationId",
        ] {
            assert_eq!(
                created.get(member),
                case.body.get(member),
                "case {:?}: expected {member} as declared ({:?}), got {:?}",
                case.label,
                case.body.get(member),
                created.get(member)
            );
        }
        // The environment it was made from, and where it is placed.
        assert_eq!(
            profile_member(&created),
            case.expected_profile,
            "case {:?}: expected environmentProfileId {:?}, got {:?}",
            case.label,
            case.expected_profile,
            created.get("environmentProfileId")
        );
        for (member, expected) in [
            ("awsAccountId", &case.expected_account),
            ("awsAccountRegion", &case.expected_region),
        ] {
            assert_eq!(
                created[member].as_str(),
                Some(expected.as_str()),
                "case {:?}: expected {member} {expected:?}, got {:?}",
                case.label,
                created[member]
            );
        }
        // The blueprint it is PROVISIONED BY — the one its profile names, or the one the
        // request named — and what that blueprint says about it.
        let blueprint = if case.expected_profile == bare_profile {
            first
        } else {
            second
        };
        for member in ["provider", "provisioningProperties"] {
            assert_eq!(
                created.get(member),
                blueprint.get(member),
                "case {:?}: expected {member} to be the blueprint's own ({:?}), got {:?}",
                case.label,
                blueprint.get(member),
                created.get(member)
            );
        }
        assert_eq!(
            created["environmentBlueprintId"].as_str(),
            blueprint["id"].as_str(),
            "case {:?}: expected the blueprint the request resolved, got {:?}",
            case.label,
            created["environmentBlueprintId"]
        );
        // Nothing has changed the environment yet, so its last update IS its creation.
        assert!(
            created.get("createdAt").is_some(),
            "case {:?}: expected a createdAt, got {created:?}",
            case.label
        );
        assert_eq!(
            created.get("updatedAt"),
            created.get("createdAt"),
            "case {:?}: expected the creation reported as the last update, got {:?}",
            case.label,
            created.get("updatedAt")
        );
        // Provisioning has been accepted and has not finished: the environment is being
        // created, and the CREATE deployment that provisions it is under way.
        assert_eq!(
            created["status"].as_str(),
            Some(ENVIRONMENT_STATUS_CREATING),
            "case {:?}: expected the accepted status, got {:?}",
            case.label,
            created["status"]
        );
        assert_eq!(
            created["lastDeployment"]["deploymentType"].as_str(),
            Some("CREATE"),
            "case {:?}: expected the create deployment, got {:?}",
            case.label,
            created["lastDeployment"]
        );
        assert_eq!(
            (
                created["lastDeployment"]["deploymentStatus"].as_str(),
                created["lastDeployment"]["isDeploymentComplete"].as_bool(),
            ),
            (Some("IN_PROGRESS"), Some(false)),
            "case {:?}: expected a deployment still under way, got {:?}",
            case.label,
            created["lastDeployment"]
        );

        // The read resolves the minted id and reports the record the create answered, so the
        // response came from the store rather than from the request. The status and the
        // deployment it carries are the ones the clock has reached by then, which the next
        // case asserts on; every other member is the create's own.
        let got = read_environment(&dz, &domain, &id).await;
        assert_eq!(
            got.status, 200,
            "case {:?}: reading the environment back: expected 200, got {} {:?}",
            case.label, got.status, got.body
        );
        for member in [
            "id",
            "domainId",
            "projectId",
            "name",
            "description",
            "createdBy",
            "createdAt",
            "environmentProfileId",
            "environmentBlueprintId",
            "awsAccountId",
            "awsAccountRegion",
            "provider",
            "provisioningProperties",
            "glossaryTerms",
            "environmentConfigurationId",
            "environmentConfigurationName",
        ] {
            assert_eq!(
                got.body.get(member),
                created.get(member),
                "case {:?}: expected the read to report {member} as the create did ({:?}), got {:?}",
                case.label,
                created.get(member),
                got.body.get(member)
            );
        }
    }

    // An environment belongs to the domain it was created in: another domain resolves none of
    // its ids, and an id nothing minted resolves nowhere.
    let elsewhere = dz.available_domain("environments-elsewhere").await;
    for (label, domain, id) in [
        ("another domain", elsewhere.as_str(), minted[0].as_str()),
        ("an id nothing created", domain.as_str(), "notanenvironment"),
    ] {
        let answer = read_environment(&dz, domain, id).await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (404, "ResourceNotFoundException"),
            "case {label:?}: expected a miss, got {} {:?}",
            answer.status,
            answer.body
        );
    }
}

#[tokio::test]
async fn the_clock_finishes_provisioning_an_environment_and_its_deployment() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-provisioning").await;
    let project = dz.project(&domain, "provisioning project").await;
    let catalog = blueprints(&dz, &domain).await;
    let blueprint = catalog[0]["id"].as_str().unwrap_or_default().to_string();
    let profile = create_profile(
        &dz,
        &domain,
        &project,
        &blueprint,
        "provisioning profile",
        None,
    )
    .await;

    // Both ways of naming the blueprint, so the transition is the environment's own and not
    // something one of the two paths does.
    let cases = vec![
        (
            "made from a profile",
            json!({
                "name": "settles from a profile",
                "projectIdentifier": project,
                "environmentProfileIdentifier": profile,
            }),
        ),
        (
            "made from a blueprint",
            json!({
                "name": "settles from a blueprint",
                "projectIdentifier": project,
                "environmentBlueprintIdentifier": blueprint,
            }),
        ),
    ];
    for (label, body) in cases {
        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/environments"),
                Some(body),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {label:?}: creating the environment: expected 201, got {} {:?}",
            created.status, created.body
        );
        let id = created.s("id");

        // The clock owes the environment its settled status: a read materialises it, and
        // nothing had to be written for that to happen. This create supplied no environment
        // role — it takes none at all — so the status the environment settles in is the one a
        // role-less environment earns, whichever blueprint provisioned it.
        let settled =
            await_environment_status(&dz, &domain, &id, ENVIRONMENT_STATUS_DISABLED).await;
        assert_eq!(
            (
                settled.body["lastDeployment"]["deploymentStatus"].as_str(),
                settled.body["lastDeployment"]["isDeploymentComplete"].as_bool(),
            ),
            (Some("SUCCESSFUL"), Some(true)),
            "case {label:?}: expected the deployment to have landed, got {:?}",
            settled.body["lastDeployment"]
        );
        // The deployment reported is still the one the create minted, not a second one.
        assert_eq!(
            settled.body["lastDeployment"]["deploymentId"],
            created.body["lastDeployment"]["deploymentId"],
            "case {label:?}: expected the create's own deployment, got {:?}",
            settled.body["lastDeployment"]
        );
        // The settle is a CHANGE of the environment, so its last update is no longer its
        // creation, while its creation instant stays put.
        assert_eq!(
            settled.body.get("createdAt"),
            created.body.get("createdAt"),
            "case {label:?}: expected the creation instant to stay put, got {:?}",
            settled.body.get("createdAt")
        );
        assert_ne!(
            settled.body.get("updatedAt"),
            settled.body.get("createdAt"),
            "case {label:?}: expected the settle reported as the last update, got {:?}",
            settled.body.get("updatedAt")
        );
        // And a second read reports the same settled environment: the read did not move it on
        // again.
        let again = read_environment(&dz, &domain, &id).await;
        assert_eq!(
            again.body, settled.body,
            "case {label:?}: expected a second read to report the same environment, got {:?}",
            again.body
        );
    }
}

#[tokio::test]
async fn a_member_no_answer_could_report_is_refused_naming_that_member() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-member-refusals").await;
    let project = dz.project(&domain, "refusal project").await;
    let catalog = blueprints(&dz, &domain).await;
    let blueprint = catalog[0]["id"].as_str().unwrap_or_default().to_string();

    // One row per member this create takes as an unconstrained `String` that every report of
    // an environment carries as a constrained shape, each sent a value that shape does not
    // admit — a character outside the pattern, and a length past the bound. The expected
    // sentence is the one the service's own refusal module words, so a handler that worded a
    // refusal its own way instead of through that module fails here.
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "a name outside EnvironmentName's pattern",
            json!({ "name": "no/slashes/allowed" }),
            // `EnvironmentName` is `@sensitive`, so the clause names the member alone.
            pattern_violation_message("name", ENVIRONMENT_NAME_PATTERN, None),
        ),
        (
            "an empty name",
            json!({ "name": "" }),
            length_violation_message("name", Some(ENVIRONMENT_NAME_LEAST_LEN), None),
        ),
        (
            "a name past EnvironmentName's length",
            json!({ "name": "e".repeat(65) }),
            length_violation_message("name", None, Some(ENVIRONMENT_NAME_MOST_LEN)),
        ),
        (
            "a name whose letters are outside the ASCII word class",
            json!({ "name": "na\u{ef}ve environment" }),
            pattern_violation_message("name", ENVIRONMENT_NAME_PATTERN, None),
        ),
        (
            "a description past Description's length",
            json!({ "name": "long description", "description": "d".repeat(2049) }),
            length_violation_message("description", None, Some(DESCRIPTION_MOST_LEN)),
        ),
        (
            "an account that is not twelve digits",
            json!({ "name": "bad account", "environmentAccountIdentifier": "12345" }),
            pattern_violation_message(
                "environmentAccountIdentifier",
                AWS_ACCOUNT_ID_PATTERN,
                Some("12345"),
            ),
        ),
        (
            "a Region outside AwsRegion's pattern",
            json!({ "name": "bad region", "environmentAccountRegion": "Nowhere" }),
            pattern_violation_message("environmentAccountRegion", AWS_REGION_PATTERN, Some("Nowhere")),
        ),
        (
            "a configuration id outside EnvironmentConfigurationId's pattern",
            json!({ "name": "bad configuration", "environmentConfigurationId": "no spaces here" }),
            // `EnvironmentConfigurationId` is `@sensitive` too.
            pattern_violation_message(
                "environmentConfigurationId",
                ENVIRONMENT_CONFIGURATION_ID_PATTERN,
                None,
            ),
        ),
    ];
    for (label, members, expected) in cases {
        let mut body = json!({
            "projectIdentifier": project,
            "environmentBlueprintIdentifier": blueprint,
        });
        for (member, value) in members.as_object().into_iter().flatten() {
            body[member.as_str()] = value.clone();
        }
        let refused = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/environments"),
                Some(body),
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (400, "ValidationException"),
            "case {label:?}: expected the member refusal, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.body.get("message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {label:?}: expected {expected:?}, got {:?}",
            refused.body
        );
    }

    // And the values those rows are the negatives of are ADMITTED, so the refusals above are
    // about the constraint and not about the member being rejected outright.
    let admitted = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/environments"),
            Some(json!({
                "name": "e".repeat(64),
                "description": "d".repeat(2048),
                "projectIdentifier": project,
                "environmentBlueprintIdentifier": blueprint,
                "environmentAccountIdentifier": "123456789012",
                "environmentAccountRegion": "ap-southeast-2",
                "environmentConfigurationId": "a-configuration_1",
            })),
        )
        .await;
    assert_eq!(
        admitted.status, 201,
        "expected the bounds themselves to be admitted, got {} {:?}",
        admitted.status, admitted.body
    );
}

#[tokio::test]
async fn an_environment_needs_a_stored_project_a_blueprint_to_provision_it_and_a_served_domain() {
    let dz = Emulator::new();
    let domain = dz.available_domain("environment-refusals").await;
    let project = dz.project(&domain, "refusal project").await;
    let catalog = blueprints(&dz, &domain).await;
    let blueprint = catalog[0]["id"].as_str().unwrap_or_default().to_string();
    let profile = create_profile(&dz, &domain, &project, &blueprint, "refusal profile", None).await;
    // A domain at the newer version, created the same way otherwise, so the only thing that
    // differs in the version row is the version.
    let v2 = dz.available_v2_domain("environment-refusals-v2").await;
    let v2_project = dz.project(&v2, "newer version project").await;

    struct Refusal {
        label: &'static str,
        domain: String,
        body: Value,
        expected: (u16, &'static str),
        message: Option<&'static str>,
    }
    let cases = vec![
        Refusal {
            label: "a project the domain does not hold",
            domain: domain.clone(),
            body: json!({
                "name": "no project",
                "projectIdentifier": "notaproject",
                "environmentProfileIdentifier": profile,
            }),
            expected: (404, "ResourceNotFoundException"),
            message: None,
        },
        Refusal {
            label: "an environment profile the domain does not hold",
            domain: domain.clone(),
            body: json!({
                "name": "no profile",
                "projectIdentifier": project,
                "environmentProfileIdentifier": "notaprofile",
            }),
            expected: (404, "ResourceNotFoundException"),
            message: None,
        },
        Refusal {
            label: "a blueprint the domain does not hold",
            domain: domain.clone(),
            body: json!({
                "name": "no blueprint",
                "projectIdentifier": project,
                "environmentBlueprintIdentifier": "notablueprint",
            }),
            expected: (404, "ResourceNotFoundException"),
            message: None,
        },
        Refusal {
            label: "neither a profile nor a blueprint",
            domain: domain.clone(),
            body: json!({
                "name": "nothing to provision it",
                "projectIdentifier": project,
            }),
            expected: (400, "ValidationException"),
            message: Some(ENVIRONMENT_PROFILE_OR_BLUEPRINT_REQUIRED_MESSAGE),
        },
        Refusal {
            label: "both members sent empty, which names neither",
            domain: domain.clone(),
            body: json!({
                "name": "empty references",
                "projectIdentifier": project,
                "environmentProfileIdentifier": "",
                "environmentBlueprintIdentifier": "",
            }),
            expected: (400, "ValidationException"),
            message: Some(ENVIRONMENT_PROFILE_OR_BLUEPRINT_REQUIRED_MESSAGE),
        },
        Refusal {
            label: "a blueprint identifier in a domain of the newer version",
            domain: v2.clone(),
            body: json!({
                "name": "newer version blueprint",
                "projectIdentifier": v2_project,
                "environmentBlueprintIdentifier": blueprint,
            }),
            expected: (400, "ValidationException"),
            message: Some(ENVIRONMENT_BLUEPRINT_V1_ONLY_MESSAGE),
        },
        Refusal {
            label: "a domain this store serves none of",
            // `DomainId` is `^dzd[-_][a-zA-Z0-9_-]{1,36}$`, so this is a well-formed
            // identifier no domain was created under.
            domain: "dzd_notadomainatall".to_string(),
            body: json!({
                "name": "no domain",
                "projectIdentifier": project,
                "environmentProfileIdentifier": profile,
            }),
            expected: (403, "AccessDeniedException"),
            message: None,
        },
    ];
    for case in cases {
        let answer = dz
            .call(
                "POST",
                &format!("/v2/domains/{}/environments", case.domain),
                Some(case.body),
            )
            .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            case.expected,
            "case {:?}: expected {:?}, got {} {:?}",
            case.label,
            case.expected,
            answer.status,
            answer.body
        );
        if let Some(expected) = case.message {
            assert_eq!(
                answer.body.get("message").and_then(Value::as_str),
                Some(expected),
                "case {:?}: expected {expected:?}, got {:?}",
                case.label,
                answer.body
            );
        }
    }

    // A read scoped to a domain this store serves none of is denied before anything else about
    // the request is looked at.
    let denied = read_environment(&dz, "dzd_notadomainatall", "anything").await;
    assert_eq!(
        (denied.status, denied.error_code.as_str()),
        (403, "AccessDeniedException"),
        "expected the domain-scoped denial, got {} {:?}",
        denied.status,
        denied.body
    );
}
