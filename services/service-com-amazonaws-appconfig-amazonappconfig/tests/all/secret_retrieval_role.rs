// SPDX-License-Identifier: CC0-1.0

//! The read AppConfig makes at a `secretsmanager://` configuration source THROUGH the
//! configuration profile's retrieval role, driven end to end with Secrets Manager and IAM mounted
//! beside AppConfig on one engine.
//!
//! RULE: `RetrievalRoleArn` is "the ARN of an IAM role with permission to access the configuration
//! at the specified LocationUri" (`smithy_query(query="doc",
//! shape="CreateConfigurationProfileRequest", member="RetrievalRoleArn")`), so a profile whose
//! configuration lives in a secret is REACHED through that role before it is recorded: AppConfig
//! takes the role on and reads the secret's value through it. Two things follow, and this suite
//! states each over a table:
//!
//! * the create is refused when that read cannot be MADE — AppConfig cannot take the role on,
//!   because the trust policy the role carries does not admit it, or the permissions in force on
//!   the role do not carry `secretsmanager:GetSecretValue` on the secret — and the refusal of a
//!   withheld read carries the answer Secrets Manager gave that call, inside the envelope the SDK
//!   layer states around a caught service exception;
//! * the create is refused when the read finds NO SECRET VALUE — this Region holds no such secret,
//!   or holds one that is scheduled for deletion, whose "details, including the encrypted secret
//!   value, is not accessible" — as the resource that was not found, naming the location the
//!   request spelled.
//!
//! Every role is created with IAM's own `CreateRole` and `PutRolePolicy` and every secret written
//! through Secrets Manager's own wire: the operations a client uses, so nothing here reaches into
//! another service's store. What the account's IAM does NOT state is no evidence either way, so a
//! role this account holds nothing under refuses nothing.
//!
//! The rows differ along what each rule generalises over: which document withholds the read and how
//! (no statement at all, a statement scoped to another secret, an explicit deny, a role carrying no
//! policy, a role the account does not hold, a trust policy admitting another service), and the
//! state of the secret the location names (held, never created, scheduled for deletion) under both
//! spellings Secrets Manager resolves a secret by.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{account, create_application, json_call, Answer};
use crate::monitored_deployment_rollback::{given_role, iam_query, APPCONFIG_PRINCIPAL};
use crate::secret_sourced_configuration::secrets;

/// The name of the SESSION AppConfig opens on the retrieval role, which is the principal Secrets
/// Manager names in a refusal of a call made under it; see
/// `state::source_retrieval::RETRIEVAL_SESSION_NAME`.
const SESSION_NAME: &str = "AwsAppConfig-ConfigurationRetriever";

/// The IAM action a read of a secret's value performs, as IAM publishes it ("Actions defined by
/// AWS Secrets Manager", IAM Service Authorization Reference).
const GET_SECRET_VALUE: &str = "secretsmanager:GetSecretValue";

/// What a refusal relayed from Secrets Manager ends with: the envelope of a caught service
/// exception closes with the proxy the call was made through, which is none.
const RELAY_TAIL: &str = "; Proxy: null)";

/// The value every secret below holds.
const SECRET_VALUE: &str = r#"{"useNewBackend": true}"#;

/// AppConfig, Secrets Manager and IAM on ONE engine, the way the assembled emulator mounts them:
/// the secret a profile points at and the role it is read through are records of this emulator's
/// own services.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::appconfig_workflow::router_on(&engine);
    router.register_service(
        service_com_amazonaws_secretsmanager_secretsmanager::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// Create the secret `name` holding [`SECRET_VALUE`], answering the ARN Secrets Manager persisted
/// for it.
async fn given_secret(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    // "If you generate a raw HTTP request you must generate a ClientRequestToken yourself"
    // (`CreateSecretRequest$ClientRequestToken`), and that token IS the new version's id.
    let token = format!("{name}-secret-token-aaaaaaaaaaaaaaaaaaaa");
    let created = secrets(
        router,
        "CreateSecret",
        &json!({
            "Name": name,
            "SecretString": SECRET_VALUE,
            "ClientRequestToken": token,
        }),
    )
    .await;
    assert_eq!(
        created.status,
        200,
        "case {case:?}: CreateSecret({name:?}) must succeed, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created
        .string("ARN")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSecret({name:?}) answered no ARN"))
}

/// Create one IAM role AppConfig may assume — or that `principal` alone may assume — carrying the
/// inline permissions policy `statements`, and no policy at all for an empty list, which is a role
/// that states permissions nowhere.
async fn given_retrieval_role(
    router: &MultiServiceRouter,
    name: &str,
    principal: &str,
    statements: Vec<Value>,
) -> String {
    let arn = given_role(router, name, principal).await;
    if !statements.is_empty() {
        let document = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
        iam_query(
            router,
            "PutRolePolicy",
            &[
                ("RoleName", name),
                ("PolicyName", "retrieval"),
                ("PolicyDocument", &document),
            ],
        )
        .await;
    }
    arn
}

/// One `Allow` statement granting `actions` on `resource`.
fn allow(actions: &[&str], resource: &str) -> Value {
    json!({ "Effect": "Allow", "Action": actions, "Resource": resource })
}

/// One `Deny` statement withholding `actions` on `resource`.
fn deny(actions: &[&str], resource: &str) -> Value {
    json!({ "Effect": "Deny", "Action": actions, "Resource": resource })
}

/// `CreateConfigurationProfile` for the configuration at `location_uri`, read through `role_arn`.
async fn create_profile(
    router: &MultiServiceRouter,
    application: &str,
    name: &str,
    location_uri: &str,
    role_arn: &str,
) -> Answer {
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/configurationprofiles"),
        &json!({
            "Name": name,
            "LocationUri": location_uri,
            "RetrievalRoleArn": role_arn,
            "Type": "AWS.Freeform",
        }),
    )
    .await
}

/// What `GetConfigurationProfile` reports for `profile`, which is what an accepted create has to
/// be readable as.
async fn read_profile(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    profile: &str,
) -> Value {
    let answered = json_call(
        router,
        "GET",
        &format!("/applications/{application}/configurationprofiles/{profile}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {case:?}: GetConfigurationProfile must answer 200, got {} / {}",
        answered.status,
        String::from_utf8_lossy(&answered.body)
    );
    answered.json()
}

/// The `Message` of a refusal, with the status and the error code asserted first.
fn refusal_message(case: &str, answer: &Answer, status: u16, class: &str) -> String {
    assert_eq!(
        answer.status,
        status,
        "case {case:?}: expected the modelled {status}, got {} / {}",
        answer.status,
        String::from_utf8_lossy(&answer.body)
    );
    let code = answer.error_code();
    assert!(
        code.ends_with(class),
        "case {case:?}: expected {class}, got {code:?}"
    );
    answer.string("Message").unwrap_or_default()
}

/// One row of the grant table: the trust policy and the permissions the retrieval role carries,
/// and what the create is answered.
struct GrantRow {
    case: &'static str,
    /// The service the role's trust policy admits.
    trusted: &'static str,
    /// The role's inline statements, built over the ARN of the secret the profile points at; an
    /// empty list is a role carrying no permissions policy at all.
    statements: fn(&str) -> Vec<Value>,
    /// Whether the role is created in IAM at all: a value naming a role this account's IAM holds
    /// nothing under establishes nothing about the trust or the grants.
    held: bool,
    /// The refusal the create must answer — `None` for a create that must be accepted.
    refused: Option<Refusal>,
}

/// What a refused create must answer.
enum Refusal {
    /// AppConfig could not take the role on, so no call was made.
    Unassumable,
    /// Secrets Manager refused the read, with the clause naming which of IAM's rules withheld it.
    ReadWithheld(Clause),
}

/// Which of IAM's rules the relayed denial names; see `::service_common::iam_authorization`.
enum Clause {
    /// No identity-based policy allows the action at all.
    NothingAllows,
    /// A statement denies it outright.
    ExplicitDeny,
}

impl Clause {
    /// The clause as the shared evaluator words it.
    fn sentence(&self) -> String {
        match self {
            Self::NothingAllows => ::service_common::iam_authorization::no_identity_policy_allows(
                GET_SECRET_VALUE,
            ),
            Self::ExplicitDeny => {
                ::service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
            }
        }
    }
}

/// The statements the AppConfig User Guide's own retrieval-role policy carries for a
/// secret-sourced configuration: the read of the value, on the secret the profile points at.
fn every_read(secret_arn: &str) -> Vec<Value> {
    vec![allow(&[GET_SECRET_VALUE], secret_arn)]
}

/// RULE (above): the permissions in force on the retrieval role, and the trust policy it carries,
/// decide the read AppConfig makes at the secret — so a create is accepted only where that read
/// would be answered, and each refusal carries what the call was answered with.
#[tokio::test]
async fn the_create_reaches_the_secret_through_the_retrieval_role() {
    let router = emulator();
    let secret_arn = given_secret(&router, "setup", "retrieval-grants").await;
    let application = create_application(&router, "secret-retrieval-grants").await;
    let location_uri = "secretsmanager://retrieval-grants";

    let rows: &[GrantRow] = &[
        GrantRow {
            case: "the read granted on the secret itself",
            trusted: APPCONFIG_PRINCIPAL,
            statements: every_read,
            held: true,
            refused: None,
        },
        GrantRow {
            case: "the read granted over every resource",
            trusted: APPCONFIG_PRINCIPAL,
            statements: |_| vec![allow(&[GET_SECRET_VALUE], "*")],
            held: true,
            refused: None,
        },
        GrantRow {
            case: "no secretsmanager:GetSecretValue statement at all",
            trusted: APPCONFIG_PRINCIPAL,
            statements: |secret_arn| vec![allow(&["secretsmanager:DescribeSecret"], secret_arn)],
            held: true,
            refused: Some(Refusal::ReadWithheld(Clause::NothingAllows)),
        },
        GrantRow {
            case: "the read granted on another secret",
            trusted: APPCONFIG_PRINCIPAL,
            statements: |_| {
                vec![allow(
                    &[GET_SECRET_VALUE],
                    "arn:aws:secretsmanager:us-east-1:000000000000:secret:somewhere-else-AbCdEf",
                )]
            },
            held: true,
            refused: Some(Refusal::ReadWithheld(Clause::NothingAllows)),
        },
        GrantRow {
            case: "an explicit deny of the read beside the grant of it",
            trusted: APPCONFIG_PRINCIPAL,
            statements: |secret_arn| {
                let mut statements = every_read(secret_arn);
                statements.push(deny(&[GET_SECRET_VALUE], secret_arn));
                statements
            },
            held: true,
            refused: Some(Refusal::ReadWithheld(Clause::ExplicitDeny)),
        },
        GrantRow {
            case: "a role carrying no permissions policy at all",
            trusted: APPCONFIG_PRINCIPAL,
            statements: |_| Vec::new(),
            held: true,
            refused: Some(Refusal::ReadWithheld(Clause::NothingAllows)),
        },
        GrantRow {
            case: "a role whose trust policy admits another service",
            trusted: "ec2.amazonaws.com",
            statements: every_read,
            held: true,
            refused: Some(Refusal::Unassumable),
        },
        GrantRow {
            case: "a role this account's IAM holds nothing under, which establishes nothing",
            trusted: APPCONFIG_PRINCIPAL,
            statements: |_| Vec::new(),
            held: false,
            refused: None,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let role_name = format!("secret-retrieval-{index}");
        let role_arn = if row.held {
            given_retrieval_role(
                &router,
                &role_name,
                row.trusted,
                (row.statements)(&secret_arn),
            )
            .await
        } else {
            crate::appconfig_workflow::RETRIEVAL_ROLE.to_string()
        };
        let answer = create_profile(
            &router,
            &application,
            &format!("profile-{index}"),
            location_uri,
            &role_arn,
        )
        .await;
        let Some(refused) = &row.refused else {
            assert_eq!(
                answer.status,
                201,
                "case {case:?}: the create must be accepted, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            // Round trip: an accepted profile is one the service holds, read back through its own
            // reader.
            let id = answer
                .string("Id")
                .unwrap_or_else(|| panic!("case {case:?}: the create answered no Id"));
            let stored = read_profile(&router, case, &application, &id).await;
            assert_eq!(
                stored["LocationUri"],
                json!(location_uri),
                "case {case:?}: expected the profile to be held at {location_uri:?}, got {stored}"
            );
            assert_eq!(
                stored["RetrievalRoleArn"],
                json!(role_arn),
                "case {case:?}: expected the profile to be held with {role_arn:?}, got {stored}"
            );
            continue;
        };
        let message = refusal_message(case, &answer, 400, "BadRequestException");
        match refused {
            Refusal::Unassumable => assert_eq!(
                message,
                format!("Error trying to assume role {role_arn}"),
                "case {case:?}: expected the sentence for a role AppConfig cannot take on, got \
                 {message:?}"
            ),
            Refusal::ReadWithheld(clause) => {
                let opening = format!(
                    "User: arn:aws:sts::{}:assumed-role/{role_name}/{SESSION_NAME} is not \
                     authorized to perform: {GET_SECRET_VALUE} on resource: {secret_arn} {} \
                     (Service: AWSSecretsManager; Status Code: 400; Error Code: \
                     AccessDeniedException; Request ID: ",
                    account(),
                    clause.sentence(),
                );
                assert!(
                    message.starts_with(&opening) && message.ends_with(RELAY_TAIL),
                    "case {case:?}: expected the refusal to open with {opening:?} and close with \
                     {RELAY_TAIL:?}, got {message:?}"
                );
            }
        }
    }
}

/// One row of the secret-state table: how the location names the secret, and whether the create is
/// accepted.
struct SecretRow {
    case: &'static str,
    /// The name Secrets Manager holds the secret under; `None` for a location naming a secret this
    /// Region holds nothing under.
    created: Option<&'static str>,
    /// Whether the secret is then scheduled for deletion.
    deleted: bool,
    /// Whether the location names the secret by its ARN rather than by its name.
    by_arn: bool,
    /// Whether the create must be refused for there being no secret value to read.
    refused: bool,
}

/// RULE (above): a profile whose configuration lives in a secret is created only where that
/// secret's value can be READ, so a location naming a secret this Region holds nothing under, and
/// one naming a secret that is scheduled for deletion, are refused as the resource that was not
/// found — naming the location the request spelled, whichever spelling it used.
#[tokio::test]
async fn a_secret_backed_profile_needs_a_secret_whose_value_can_be_read() {
    let router = emulator();
    let application = create_application(&router, "secret-retrieval-states").await;

    let rows: &[SecretRow] = &[
        SecretRow {
            case: "a secret this Region holds, named by its name",
            created: Some("held-by-name"),
            deleted: false,
            by_arn: false,
            refused: false,
        },
        SecretRow {
            case: "a secret this Region holds, named by its ARN",
            created: Some("held-by-arn"),
            deleted: false,
            by_arn: true,
            refused: false,
        },
        SecretRow {
            case: "a name no secret was ever created under",
            created: None,
            deleted: false,
            by_arn: false,
            refused: true,
        },
        SecretRow {
            case: "a secret scheduled for deletion, named by its name",
            created: Some("scheduled-by-name"),
            deleted: true,
            by_arn: false,
            refused: true,
        },
        SecretRow {
            case: "a secret scheduled for deletion, named by its ARN",
            created: Some("scheduled-by-arn"),
            deleted: true,
            by_arn: true,
            refused: true,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = row.created.unwrap_or("nothing-was-created-here");
        let arn = match row.created {
            Some(name) => given_secret(&router, case, name).await,
            // The ARN a secret of that name would carry, which this Region still holds nothing
            // under: the six characters Secrets Manager appends are its own, so an absent secret
            // is named by the spelling a client has for it.
            None => format!(
                "arn:aws:secretsmanager:us-east-1:{}:secret:{name}-AbCdEf",
                account()
            ),
        };
        if row.deleted {
            let scheduled = secrets(&router, "DeleteSecret", &json!({ "SecretId": name })).await;
            assert_eq!(
                scheduled.status,
                200,
                "case {case:?}: DeleteSecret({name:?}) must succeed, got {} / {}",
                scheduled.status,
                String::from_utf8_lossy(&scheduled.body)
            );
        }
        let location_uri = if row.by_arn {
            format!("secretsmanager://{arn}")
        } else {
            format!("secretsmanager://{name}")
        };
        // The role is one this account's IAM holds nothing under, so nothing about the grants is
        // established and the row turns on the secret alone.
        let answer = create_profile(
            &router,
            &application,
            &format!("secret-state-profile-{index}"),
            &location_uri,
            crate::appconfig_workflow::RETRIEVAL_ROLE,
        )
        .await;
        if !row.refused {
            assert_eq!(
                answer.status,
                201,
                "case {case:?}: the create must be accepted, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            continue;
        }
        let message = refusal_message(case, &answer, 404, "ResourceNotFoundException");
        assert_eq!(
            message,
            format!("Secret {location_uri} not found"),
            "case {case:?}: expected AppConfig's own sentence naming the location the request \
             spelled, got {message:?}"
        );
    }
}
