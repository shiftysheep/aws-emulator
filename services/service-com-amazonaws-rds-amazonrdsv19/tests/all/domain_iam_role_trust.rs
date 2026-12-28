// SPDX-License-Identifier: CC0-1.0

//! Joining a database to an Active Directory DOMAIN, end to end over the wire this service
//! speaks (`awsQuery`), with the IAM role and its trust policy held by the IAM service and the
//! directory itself created through the Directory Service control plane — both mounted on the
//! SAME engine, so the documents and the directories under test are the ones those services
//! wrote.
//!
//! THE RULE UNDER TEST: a join names two things, and each is resolved against the plane that
//! owns it before anything is written.
//!
//! * `DomainIAMRoleName` is "the name of the IAM role to use when making API calls to the
//!   Directory Service", so the role it names has to be one the Directory Service integration
//!   principal (`directoryservice.rds.amazonaws.com`) can assume. A role this account's IAM
//!   holds whose trust policy withholds that principal — one trusting only
//!   `rds.amazonaws.com`, one naming another service, one that denies it, one that grants it
//!   another action — is refused with HTTP 400 `InvalidParameterCombination` and the fixed
//!   sentence Amazon RDS reports an unusable domain role with; a role IAM holds no record of
//!   is no evidence about the role, since a domain role is routinely provisioned out of band.
//! * `Domain` on the operations that MOVE a database to a domain is documented as a directory
//!   that "must be created prior to this operation", so an id the account holds no directory
//!   for is refused with the modelled `DomainNotFoundFault` (HTTP 404) naming it, and `none` —
//!   the value that takes the database OUT of its domain — names no directory to resolve.
//! * The two halves are taken in ORDER, and the role half is taken for every request naming a
//!   directory to join: a `Domain` that names one with NO `DomainIAMRoleName` beside it is an
//!   incomplete join, refused with that same role sentence before the directory id is resolved
//!   at all, so "no role supplied" and "no such directory" stay two distinguishable answers.
//!
//! Either refusal leaves the resource exactly as it was: no cluster is created and no domain
//! membership moves.
//!
//! The rows span what the rules generalise over: WHICH principals a trust names (the
//! integration's own, Amazon RDS's alone, the published pair, another service entirely), the
//! FORM each element takes (one string or a list, the exact action or a wildcard, the casing
//! IAM compares case-insensitively), the EFFECT (an allow, and a deny beside an allow), whether
//! the document is about the assume at all, whether IAM holds the role at all, and — for the
//! domain — a directory the account holds, one it never held, one it has deleted again, and
//! the removal value. The rules are driven through an operation of each surface that carries
//! them: the cluster modification the recorded instance was made against, the cluster create,
//! and a DB instance modification.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_directoryservice_directoryservice_20150416 as ds;

use crate::db_instances::{call, expect_error, expect_ok, subtrees, text, REGION};
use crate::identity_based_authorization::iam_call;
use crate::lifecycle_poll_loops::poll_until;

/// The service principal a domain role's trust policy has to admit, spelled out here rather
/// than imported from the implementation, so a wrong constant there cannot make this pass.
const DIRECTORY_SERVICE_PRINCIPAL: &str = "directoryservice.rds.amazonaws.com";

/// The principal an ASSOCIATED role of a DB cluster trusts, which is NOT what a domain join
/// needs: the recorded instance of this defect names a role trusting only this one.
const RDS_PRINCIPAL: &str = "rds.amazonaws.com";

/// The Query API code, status and sentence an unusable domain role is refused with, written
/// out here for the same reason the principal above is.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";
const REFUSED_STATUS: u16 = 400;
const ROLE_REFUSAL: &str =
    "IAM role provided is not valid, please check that the role exists and has the correct \
     policies";

/// The modelled fault a `Domain` the account holds no directory for is refused with, and the
/// status it carries.
const DOMAIN_NOT_FOUND: &str = "DomainNotFoundFault";
const NOT_FOUND_STATUS: u16 = 404;

/// The value that takes a database out of its current domain rather than naming one.
const DOMAIN_REMOVAL: &str = "none";

/// The `X-Amz-Target` prefix the Directory Service front door routes on: that service's
/// `awsJson1_1` protocol names the operation in this header.
const DS_TARGET_PREFIX: &str = "DirectoryService_20150416";

/// A password satisfying the `Password` pattern every Directory Service create carries.
const DIRECTORY_PASSWORD: &str = "Passw0rd!2345";

/// The sentence a `Domain` naming no directory of the account is refused with, built from the
/// id the REQUEST sent.
fn expected_domain_refusal(domain: &str) -> String {
    format!("Requested domain {domain} does not exist")
}

/// A trust policy with one statement, as a client sends one.
fn trust(effect: &str, action: &str, service: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Principal":{{"Service":{service}}},"Action":{action}}}]}}"#
    )
}

/// A trust policy with TWO statements, so an explicit deny can sit beside an allow of the
/// same principal.
fn trust_pair(first: &str, second: &str, service: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{first}","Principal":{{"Service":"{service}"}},"Action":"sts:AssumeRole"}},{{"Effect":"{second}","Principal":{{"Service":"{service}"}},"Action":"sts:AssumeRole"}}]}}"#
    )
}

/// This service, the holder of IAM roles and the owner of directories over ONE shared engine —
/// the same engine the assembled router builds, which is what gives a join's role and its
/// directory an owner to be resolved against.
pub(crate) fn emulator_with_directory_service() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Verifying signatures is the emulator's concern, not this service's; these tests sign
    // nothing, so the scope header is read for the key id and the Region alone.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_rds_amazonrdsv19::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(ds::EmulatedService::new(Arc::clone(&engine)));
    router
}

/// One `awsJson1_1` call to the Directory Service front door, as a client makes it.
async fn ds_call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let host = format!("ds.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{DS_TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/ds/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=unverified"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create a Simple AD directory through `ds:CreateDirectory` and answer the id that service
/// minted — the directory a join can name, created by the plane that owns directories.
pub(crate) async fn create_directory(router: &MultiServiceRouter, name: &str) -> String {
    let body = json!({ "Name": name, "Password": DIRECTORY_PASSWORD, "Size": "Small" });
    let (status, parsed) = ds_call(router, "CreateDirectory", &body).await;
    assert_eq!(
        status, 200,
        "setup {name:?}: Directory Service must create the directory, got {status} / {parsed}"
    );
    parsed["DirectoryId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup {name:?}: the create answered no DirectoryId: {parsed}"))
        .to_string()
}

/// Delete a directory through `ds:DeleteDirectory`.
pub(crate) async fn delete_directory(router: &MultiServiceRouter, directory_id: &str) {
    let (status, parsed) =
        ds_call(router, "DeleteDirectory", &json!({ "DirectoryId": directory_id })).await;
    assert_eq!(
        status, 200,
        "setup {directory_id}: Directory Service must delete the directory, got {status} / \
         {parsed}"
    );
}

/// What a row expects of the call that names its role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The role carries the trust the join needs — or IAM says nothing about it — so the
    /// request is served and the membership it asks for is recorded.
    Served,
    /// IAM answered that it holds the role and its trust withholds the integration, so the
    /// request is refused and nothing moves.
    Refused,
}

/// One row: the role a request names, the trust policy IAM holds for it (none at all for a
/// role this account's IAM was never asked to create), and what the call must answer.
struct Row {
    case: &'static str,
    role: &'static str,
    /// The `AssumeRolePolicyDocument` the role is created with, or `None` to create no role.
    document: Option<String>,
    expect: Expect,
}

/// The table, built once: each document is a form of the one rule's input.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the trust the integration needs, as plain strings",
            role: "emu-domain-trusted",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                &format!("\"{DIRECTORY_SERVICE_PRINCIPAL}\""),
            )),
            expect: Expect::Served,
        },
        Row {
            // The recorded instance of this defect.
            case: "a trust naming only the Amazon RDS principal",
            role: "emu-domain-rds-only",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                &format!("\"{RDS_PRINCIPAL}\""),
            )),
            expect: Expect::Refused,
        },
        Row {
            case: "the published pair, as a list of services",
            role: "emu-domain-both",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                &format!("[\"{RDS_PRINCIPAL}\",\"{DIRECTORY_SERVICE_PRINCIPAL}\"]"),
            )),
            expect: Expect::Served,
        },
        Row {
            case: "a wildcard action and a principal in another case",
            role: "emu-domain-wildcard",
            document: Some(trust(
                "Allow",
                "\"sts:*\"",
                "\"DirectoryService.RDS.AmazonAWS.com\"",
            )),
            expect: Expect::Served,
        },
        Row {
            case: "an explicit deny of the integration beside an allow of it",
            role: "emu-domain-denied",
            document: Some(trust_pair("Allow", "Deny", DIRECTORY_SERVICE_PRINCIPAL)),
            expect: Expect::Refused,
        },
        Row {
            case: "a trust naming another service entirely",
            role: "emu-domain-other-service",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                "\"ec2.amazonaws.com\"",
            )),
            expect: Expect::Refused,
        },
        Row {
            case: "the integration named, but only for tagging a session",
            role: "emu-domain-other-action",
            document: Some(trust(
                "Allow",
                "\"sts:TagSession\"",
                &format!("\"{DIRECTORY_SERVICE_PRINCIPAL}\""),
            )),
            expect: Expect::Refused,
        },
        Row {
            // A domain role is routinely provisioned out of band, so a name this emulator's
            // IAM holds nothing under is no evidence about the role.
            case: "a role this account's IAM holds nothing under",
            role: "emu-domain-unheld",
            document: None,
            expect: Expect::Served,
        },
    ]
}

/// Create the roles the rows name, each with the trust policy its row states.
async fn provision_roles(router: &MultiServiceRouter, rows: &[Row]) {
    for row in rows {
        let Some(document) = &row.document else {
            continue;
        };
        let (status, created) = iam_call(
            router,
            "CreateRole",
            &[
                ("RoleName", row.role),
                ("AssumeRolePolicyDocument", document.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the role must be created, got {status} {created}",
            row.case
        );
    }
}

/// The `(Domain, IAMRoleName)` the cluster reports as its membership, or `None` for a cluster
/// that reports none.
async fn cluster_membership(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> Option<(String, String)> {
    let described = expect_ok(
        case,
        call(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await,
    );
    subtrees(&described, "DomainMembership")
        .first()
        .map(|membership| (text(membership, "Domain"), text(membership, "IAMRoleName")))
}

/// Create an Aurora DB cluster and poll it to `available`, the state a modification is served
/// in.
pub(crate) async fn available_cluster(router: &MultiServiceRouter, case: &str, identifier: &str) {
    expect_ok(
        case,
        call(
            router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier),
                ("Engine", "aurora-postgresql"),
            ],
        )
        .await,
    );
    let query = [("DBClusterIdentifier", identifier)];
    poll_until(
        case,
        &format!("{identifier} reaching available"),
        || call(router, "DescribeDBClusters", &query),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// Create a DB instance and poll it to `available`.
pub(crate) async fn available_instance(router: &MultiServiceRouter, case: &str, identifier: &str) {
    expect_ok(
        case,
        call(
            router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", identifier),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
                ("AllocatedStorage", "20"),
                ("MasterUsername", "emuadmin"),
                ("MasterUserPassword", "emu-password-1"),
            ],
        )
        .await,
    );
    let query = [("DBInstanceIdentifier", identifier)];
    poll_until(
        case,
        &format!("{identifier} reaching available"),
        || call(router, "DescribeDBInstances", &query),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
}

/// RULE: a `ModifyDBCluster` that joins the cluster to a domain is served only where the role
/// it names is one IAM holds no record of or one whose trust policy admits the Directory
/// Service integration; a role whose stored trust withholds it is refused with HTTP 400
/// `InvalidParameterCombination` and the one sentence an unusable domain role carries, and the
/// cluster's domain membership is left exactly as it was.
#[tokio::test]
async fn the_domain_role_trust_decides_every_cluster_modification() {
    let router = emulator_with_directory_service();
    let table = rows();
    provision_roles(&router, &table).await;
    // The DIRECTORY every row names: a real one of the account, created by the plane that owns
    // directories, so a row is decided by its ROLE alone.
    let domain = create_directory(&router, "emu-domain-roles.example.com").await;
    let cluster = "emu-domain-modify";
    available_cluster(&router, "the cluster under test", cluster).await;

    // Nothing is joined before the first served row, which is what a refused row has to leave
    // behind.
    let mut expected = cluster_membership(&router, "before any join", cluster).await;
    assert_eq!(
        expected, None,
        "the cluster must report no domain membership before any join"
    );

    for row in &table {
        let answered = call(
            &router,
            "ModifyDBCluster",
            &[
                ("DBClusterIdentifier", cluster),
                ("Domain", domain.as_str()),
                ("DomainIAMRoleName", row.role),
                ("ApplyImmediately", "true"),
            ],
        )
        .await;
        match row.expect {
            Expect::Served => {
                let body = expect_ok(row.case, answered);
                assert_eq!(
                    text(&body, "IAMRoleName"),
                    row.role,
                    "case {:?}: the accepted modification must report the role it joined \
                     under, got {body}",
                    row.case
                );
                expected = Some((domain.clone(), row.role.to_string()));
            }
            Expect::Refused => {
                let body = expect_error(
                    row.case,
                    answered,
                    REFUSED_STATUS,
                    INVALID_PARAMETER_COMBINATION,
                );
                assert_eq!(
                    text(&body, "Message"),
                    ROLE_REFUSAL,
                    "case {:?}: expected the sentence an unusable domain role carries, got \
                     {body}",
                    row.case
                );
            }
        }
        let membership = cluster_membership(&router, row.case, cluster).await;
        assert_eq!(
            membership, expected,
            "case {:?}: expected the membership {expected:?}, got {membership:?}",
            row.case
        );
    }
}

/// RULE, on the create: a `CreateDBCluster` naming a domain role whose stored trust withholds
/// the Directory Service integration is refused the same way and creates NO cluster, while one
/// naming a trusted role creates a cluster reporting that membership.
#[tokio::test]
async fn a_create_naming_an_untrusted_domain_role_creates_nothing() {
    let router = emulator_with_directory_service();
    let table = rows();
    provision_roles(&router, &table).await;
    let domain = create_directory(&router, "emu-domain-creates.example.com").await;

    for row in &table {
        let identifier = format!("emu-domain-create-{}", row.role);
        let answered = call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier.as_str()),
                ("Engine", "aurora-postgresql"),
                ("Domain", domain.as_str()),
                ("DomainIAMRoleName", row.role),
            ],
        )
        .await;
        match row.expect {
            Expect::Served => {
                let body = expect_ok(row.case, answered);
                assert_eq!(
                    text(&body, "Domain"),
                    domain,
                    "case {:?}: the created cluster must report the domain it joined, got \
                     {body}",
                    row.case
                );
                let membership = cluster_membership(&router, row.case, &identifier).await;
                assert_eq!(
                    membership,
                    Some((domain.clone(), row.role.to_string())),
                    "case {:?}: the created cluster must read back joined, got {membership:?}",
                    row.case
                );
            }
            Expect::Refused => {
                let body = expect_error(
                    row.case,
                    answered,
                    REFUSED_STATUS,
                    INVALID_PARAMETER_COMBINATION,
                );
                assert_eq!(
                    text(&body, "Message"),
                    ROLE_REFUSAL,
                    "case {:?}: expected the sentence an unusable domain role carries, got \
                     {body}",
                    row.case
                );
                let (status, described) = call(
                    &router,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", identifier.as_str())],
                )
                .await;
                assert_eq!(
                    status, NOT_FOUND_STATUS,
                    "case {:?}: a refused create must leave no cluster behind, got {status} \
                     {described}",
                    row.case
                );
            }
        }
    }
}

/// One row of the domain table: the `Domain` a move names and whether the account holds a
/// directory for it.
struct DomainRow {
    case: &'static str,
    /// The value the request sends.
    domain: String,
    /// `Some(message)` when the move must be refused with that sentence.
    refusal: Option<String>,
    /// The membership the resource reports once the call has been answered.
    membership: Option<String>,
}

/// RULE: `Domain` on a move names a directory that "must be created prior to this operation",
/// so a directory the account HOLDS is joined, the removal value takes the database out of its
/// domain, and an id the account holds no directory for — one never created, or one deleted
/// again — is refused with the modelled `DomainNotFoundFault` naming it, leaving the
/// membership as it was.
#[tokio::test]
async fn a_move_resolves_its_domain_against_the_directories_the_account_holds() {
    let router = emulator_with_directory_service();
    let table = rows();
    provision_roles(&router, &table).await;
    let role = "emu-domain-trusted";
    let held = create_directory(&router, "emu-domain-held.example.com").await;
    let second = create_directory(&router, "emu-domain-second.example.com").await;
    let deleted = create_directory(&router, "emu-domain-deleted.example.com").await;
    delete_directory(&router, &deleted).await;
    let cluster = "emu-domain-resolution";
    available_cluster(&router, "the cluster under test", cluster).await;

    let domain_rows = vec![
        DomainRow {
            case: "a directory the account holds",
            domain: held.clone(),
            refusal: None,
            membership: Some(held.clone()),
        },
        DomainRow {
            case: "a second directory the account holds",
            domain: second.clone(),
            refusal: None,
            membership: Some(second.clone()),
        },
        DomainRow {
            // The recorded instance's directory id: well formed, never created.
            case: "an id of the published form the account never held",
            domain: "d-1234567890".to_string(),
            refusal: Some(expected_domain_refusal("d-1234567890")),
            membership: Some(second.clone()),
        },
        DomainRow {
            case: "an id of hex letters the account never held",
            domain: "d-abcdefabcd".to_string(),
            refusal: Some(expected_domain_refusal("d-abcdefabcd")),
            membership: Some(second.clone()),
        },
        DomainRow {
            case: "a directory the account created and deleted again",
            domain: deleted.clone(),
            refusal: Some(expected_domain_refusal(&deleted)),
            membership: Some(second.clone()),
        },
        DomainRow {
            case: "the value that removes the cluster from its domain",
            domain: DOMAIN_REMOVAL.to_string(),
            refusal: None,
            membership: None,
        },
    ];

    for row in &domain_rows {
        let answered = call(
            &router,
            "ModifyDBCluster",
            &[
                ("DBClusterIdentifier", cluster),
                ("Domain", row.domain.as_str()),
                ("DomainIAMRoleName", role),
                ("ApplyImmediately", "true"),
            ],
        )
        .await;
        match &row.refusal {
            None => {
                expect_ok(row.case, answered);
            }
            Some(message) => {
                let body =
                    expect_error(row.case, answered, NOT_FOUND_STATUS, DOMAIN_NOT_FOUND);
                assert_eq!(
                    text(&body, "Message"),
                    *message,
                    "case {:?}: expected the sentence naming the directory the account holds \
                     none for, got {body}",
                    row.case
                );
            }
        }
        let membership = cluster_membership(&router, row.case, cluster)
            .await
            .map(|(domain, _role)| domain);
        assert_eq!(
            membership, row.membership,
            "case {:?}: expected the cluster to report the membership {:?}, got {membership:?}",
            row.case, row.membership
        );
    }
}

/// RULE, on the DB INSTANCE surface: the same two halves are resolved there, so a
/// `ModifyDBInstance` naming a role whose stored trust withholds the integration, and one
/// naming a directory the account holds none for, are refused the same way and leave the
/// instance's domain membership exactly as it was.
#[tokio::test]
async fn a_db_instance_move_is_held_to_the_same_two_rules() {
    let router = emulator_with_directory_service();
    let table = rows();
    provision_roles(&router, &table).await;
    let held = create_directory(&router, "emu-domain-instance.example.com").await;
    let instance = "emu-domain-instance";
    available_instance(&router, "the instance under test", instance).await;

    let refused = table
        .iter()
        .find(|row| row.expect == Expect::Refused)
        .expect("the table states a refused row");
    let served = table
        .iter()
        .find(|row| row.expect == Expect::Served && row.document.is_some())
        .expect("the table states a served row with a trust document");

    // The role half: the recorded trust defect, answered before the domain is resolved.
    let body = expect_error(
        refused.case,
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", instance),
                ("Domain", held.as_str()),
                ("DomainIAMRoleName", refused.role),
                ("ApplyImmediately", "true"),
            ],
        )
        .await,
        REFUSED_STATUS,
        INVALID_PARAMETER_COMBINATION,
    );
    assert_eq!(
        text(&body, "Message"),
        ROLE_REFUSAL,
        "case {:?}: expected the sentence an unusable domain role carries, got {body}",
        refused.case
    );

    // The domain half: a trusted role naming a directory the account holds none for.
    let absent = "d-9999999999";
    let body = expect_error(
        "an absent directory on the instance surface",
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", instance),
                ("Domain", absent),
                ("DomainIAMRoleName", served.role),
                ("ApplyImmediately", "true"),
            ],
        )
        .await,
        NOT_FOUND_STATUS,
        DOMAIN_NOT_FOUND,
    );
    assert_eq!(
        text(&body, "Message"),
        expected_domain_refusal(absent),
        "expected the sentence naming the directory the account holds none for, got {body}"
    );

    let described = expect_ok(
        "the instance after two refusals",
        call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", instance)],
        )
        .await,
    );
    assert!(
        subtrees(&described, "DomainMembership").is_empty(),
        "a refused move must leave the instance unjoined, got {described}"
    );

    // And the move both halves admit is served and reads back.
    let joined = expect_ok(
        served.case,
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", instance),
                ("Domain", held.as_str()),
                ("DomainIAMRoleName", served.role),
                ("ApplyImmediately", "true"),
            ],
        )
        .await,
    );
    assert_eq!(
        text(&joined, "Domain"),
        held,
        "case {:?}: the accepted move must report the domain it joined, got {joined}",
        served.case
    );
}

/// What the call a pairing row makes must answer.
#[derive(Debug, Clone)]
enum Answer {
    /// The join is incomplete: no role accompanies the directory it names, so the role half
    /// refuses it before the directory is resolved at all.
    RoleRefusal,
    /// The role half passed, so the call reached the directory lookup and the directory the
    /// account holds none for refuses it with this sentence.
    DomainRefusal(String),
    /// Nothing refuses the call.
    Served,
}

/// One row of the pairing table: the `Domain` a request carries, the `DomainIAMRoleName` beside
/// it (`None` for a request that sends the member at all), and what the call must answer.
struct PairingRow {
    case: &'static str,
    domain: String,
    role: Option<&'static str>,
    answer: Answer,
}

/// Assert what a pairing row's answer says, and hand back nothing: the refusals share their
/// sentences with the tables above, which is the point — a join refused for its role half reads
/// exactly like one naming an unusable role.
fn assert_pairing(case: &str, answered: (u16, String), expected: &Answer) {
    match expected {
        Answer::RoleRefusal => {
            let body = expect_error(case, answered, REFUSED_STATUS, INVALID_PARAMETER_COMBINATION);
            assert_eq!(
                text(&body, "Message"),
                ROLE_REFUSAL,
                "case {case:?}: expected the sentence an unusable domain role carries, got {body}"
            );
        }
        Answer::DomainRefusal(message) => {
            let body = expect_error(case, answered, NOT_FOUND_STATUS, DOMAIN_NOT_FOUND);
            assert_eq!(
                text(&body, "Message"),
                *message,
                "case {case:?}: expected the sentence naming the directory the account holds \
                 none for, got {body}"
            );
        }
        Answer::Served => {
            expect_ok(case, answered);
        }
    }
}

/// RULE: a domain join names BOTH halves — the directory and the role Amazon RDS makes its
/// Directory Service calls under — so a request whose `Domain` names a directory to join and
/// carries no `DomainIAMRoleName` is refused as the role not being valid (HTTP 400
/// `InvalidParameterCombination`) BEFORE the directory id is resolved, and only a request whose
/// role half has passed reaches the directory lookup and its `DomainNotFoundFault`. A `Domain`
/// that names no directory — the removal value, an empty one — asks for no join, so it needs no
/// role.
#[tokio::test]
async fn a_domain_with_no_role_is_refused_before_the_directory_is_resolved() {
    let router = emulator_with_directory_service();
    let table = rows();
    provision_roles(&router, &table).await;
    let trusted = "emu-domain-trusted";
    let held = create_directory(&router, "emu-domain-pairing.example.com").await;
    let cluster = "emu-domain-pairing";
    available_cluster(&router, "the cluster under test", cluster).await;

    // Two ids of the published form the account holds no directory for: the id a request
    // missing its role half names is not what decides that refusal.
    let absent = "d-5555555555";
    let other_absent = "d-abcdef0123";

    let pairing_rows = vec![
        PairingRow {
            // The recorded instance: a directory id the account never held, sent with no role.
            case: "an id the account holds no directory for, with no role at all",
            domain: absent.to_string(),
            role: None,
            answer: Answer::RoleRefusal,
        },
        PairingRow {
            case: "a directory the account DOES hold, with no role at all",
            domain: held.clone(),
            role: None,
            answer: Answer::RoleRefusal,
        },
        PairingRow {
            case: "a second absent id, with no role at all",
            domain: other_absent.to_string(),
            role: None,
            answer: Answer::RoleRefusal,
        },
        PairingRow {
            // An empty member names no role, exactly as an absent one does.
            case: "a directory the account holds, with an empty role name",
            domain: held.clone(),
            role: Some(""),
            answer: Answer::RoleRefusal,
        },
        PairingRow {
            // Removing the cluster from its domain asks for no join, so it asks for no role.
            case: "the value that removes the cluster from its domain, with no role",
            domain: DOMAIN_REMOVAL.to_string(),
            role: None,
            answer: Answer::Served,
        },
        PairingRow {
            // The role half passes, so the SECOND gate answers — the order under test.
            case: "an absent id under a trusted role",
            domain: absent.to_string(),
            role: Some(trusted),
            answer: Answer::DomainRefusal(expected_domain_refusal(absent)),
        },
        PairingRow {
            case: "a second absent id under a trusted role",
            domain: other_absent.to_string(),
            role: Some(trusted),
            answer: Answer::DomainRefusal(expected_domain_refusal(other_absent)),
        },
        PairingRow {
            // Both halves named and both resolvable: the join is served.
            case: "a directory the account holds under a trusted role",
            domain: held.clone(),
            role: Some(trusted),
            answer: Answer::Served,
        },
    ];

    for row in &pairing_rows {
        let mut params: Vec<(&str, &str)> = vec![
            ("DBClusterIdentifier", cluster),
            ("Domain", row.domain.as_str()),
            ("ApplyImmediately", "true"),
        ];
        if let Some(role) = row.role {
            params.push(("DomainIAMRoleName", role));
        }
        assert_pairing(row.case, call(&router, "ModifyDBCluster", &params).await, &row.answer);
        // Only the last row joins anything; every row before it must leave the cluster
        // unjoined, whichever half refused it.
        let membership = cluster_membership(&router, row.case, cluster).await;
        let expected = match &row.answer {
            Answer::Served if row.domain == held => Some((held.clone(), trusted.to_string())),
            _ => None,
        };
        assert_eq!(
            membership, expected,
            "case {:?}: expected the membership {expected:?}, got {membership:?}",
            row.case
        );
    }
}

/// RULE, on the other surfaces that take the pair: the same gate is taken wherever a request
/// asks for a domain join, so a create or a DB instance modification naming a `Domain` with no
/// `DomainIAMRoleName` is refused the same way and records nothing.
#[tokio::test]
async fn the_role_half_is_required_on_every_surface_that_joins_a_domain() {
    let router = emulator_with_directory_service();
    let held = create_directory(&router, "emu-domain-surfaces.example.com").await;
    let absent = "d-7777777777";

    // The cluster create: a domain with no role creates no cluster.
    let cluster = "emu-domain-create-no-role";
    assert_pairing(
        "CreateDBCluster naming a domain with no role",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", cluster),
                ("Engine", "aurora-postgresql"),
                ("Domain", held.as_str()),
            ],
        )
        .await,
        &Answer::RoleRefusal,
    );
    let (status, described) = call(
        &router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", cluster)],
    )
    .await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "a create refused for its role half must leave no cluster behind, got {status} \
         {described}"
    );

    // The instance create, with an id the account holds no directory for: the role half is
    // taken first, so the refusal is the role's and not the directory's.
    let instance = "emu-domain-create-instance-no-role";
    assert_pairing(
        "CreateDBInstance naming a domain with no role",
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", instance),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
                ("AllocatedStorage", "20"),
                ("MasterUsername", "emuadmin"),
                ("MasterUserPassword", "emu-password-1"),
                ("Domain", absent),
            ],
        )
        .await,
        &Answer::RoleRefusal,
    );
    let (status, described) = call(
        &router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", instance)],
    )
    .await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "a create refused for its role half must leave no instance behind, got {status} \
         {described}"
    );

    // And the DB instance modification: refused for the role half, leaving the instance
    // unjoined.
    let moved = "emu-domain-pairing-instance";
    available_instance(&router, "the instance under test", moved).await;
    assert_pairing(
        "ModifyDBInstance naming a domain with no role",
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", moved),
                ("Domain", held.as_str()),
                ("ApplyImmediately", "true"),
            ],
        )
        .await,
        &Answer::RoleRefusal,
    );
    let described = expect_ok(
        "the instance after the refused move",
        call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", moved)],
        )
        .await,
    );
    assert!(
        subtrees(&described, "DomainMembership").is_empty(),
        "a move refused for its role half must leave the instance unjoined, got {described}"
    );
}
