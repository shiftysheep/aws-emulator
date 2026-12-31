// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TAGS a blue/green deployment carries over its two environments, and
//! for the grant a `SwitchoverBlueGreenDeployment` is decided by when that grant is conditioned
//! on the deployment's own tags.
//!
//! The rules under test:
//!
//! * a blue/green deployment keeps the production tag set on production: creating the deployment
//!   copies the blue database's tags onto the green database it clones and adds the service tag
//!   naming the deployment, the `Tags` the create carries go on the DEPLOYMENT, the two databases
//!   carry INDEPENDENT tag sets from then on — a tag written on or taken off one of them is a
//!   write about that database alone — and the switchover exchanges the two databases' tag sets
//!   with their names, so the database reached by the production name carries the tags production
//!   carried and the one renamed out of the way keeps the set it has always carried;
//! * a request that names a blue/green deployment is authorized over that deployment's ARN with
//!   the tags the deployment holds answered as `aws:ResourceTag/<key>`, so a grant conditioned on
//!   a tag the deployment does not carry does not permit the switchover, and nothing is switched
//!   over for a refused call;
//! * a request that addresses its resource by ARN — `ListTagsForResource$ResourceName` here — is
//!   authorized over THAT resource with THAT resource's own tags, so a grant conditioned on a tag
//!   only one of the two environments carries reaches that one and is refused on the other.
//!
//! The tables span what the rules generalise over: both kinds of database a deployment pairs (DB
//! instances and DB clusters), tag sets differing in count, order and value form (an empty value,
//! a value carrying spaces and non-ASCII text), and each way a tag-conditioned document decides a
//! call (the value it requires, another value, the tag absent, a pattern match, and a
//! tag-conditioned `Deny` beside a wildcard `Allow`).

use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_rds_amazonrdsv19::state::{
    BLUE_GREEN_DEPLOYMENT_ID_TAG_KEY, BLUE_GREEN_STATUS_AVAILABLE,
    BLUE_GREEN_STATUS_SWITCHOVER_COMPLETED,
};

use crate::db_instance_engine_endpoint::{
    available_instance, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{
    call, emulator, expect_ok, optional_text, subtrees, text, texts, REGION,
};
use crate::identity_based_authorization::{
    emulator as iam_emulator, member, rds_as, session_of, ACCESS_DENIED, ACCOUNT_KEY_ID,
    DENIED_STATUS,
};
use crate::lifecycle_poll_loops::poll_until;

/// The account id every generated emulator presents, which the ARNs below are read against.
const ACCOUNT: &str = "000000000000";

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// Which kind of database a deployment pairs: the two `CreateBlueGreenDeployment$Source` accepts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Databases {
    Instances,
    Clusters,
}

impl Databases {
    /// The ARN of the database `identifier` names, as `Source` carries it.
    fn arn(self, identifier: &str) -> String {
        match self {
            Self::Instances => format!("arn:aws:rds:{REGION}:{ACCOUNT}:db:{identifier}"),
            Self::Clusters => format!("arn:aws:rds:{REGION}:{ACCOUNT}:cluster:{identifier}"),
        }
    }

    /// The report that reads one of them back.
    fn describe(self) -> &'static str {
        match self {
            Self::Instances => "DescribeDBInstances",
            Self::Clusters => "DescribeDBClusters",
        }
    }

    /// The member that names one in that report's request.
    fn identifier_member(self) -> &'static str {
        match self {
            Self::Instances => "DBInstanceIdentifier",
            Self::Clusters => "DBClusterIdentifier",
        }
    }

    /// The member carrying the status it reports.
    fn status_member(self) -> &'static str {
        match self {
            Self::Instances => "DBInstanceStatus",
            Self::Clusters => "Status",
        }
    }
}

/// The ARN of the blue/green deployment `identifier` names, as Amazon RDS spells it
/// ("Resource types defined by Amazon RDS": `…:deployment:${BlueGreenDeploymentIdentifier}`).
fn deployment_arn(identifier: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:deployment:{identifier}")
}

/// Create the blue database of kind `kind` and poll it to `available`.
async fn available_blue(router: &MultiServiceRouter, case: &str, kind: Databases, identifier: &str) {
    match kind {
        Databases::Instances => {
            available_instance(router, identifier, "mysql", &params!["EngineVersion" => "8.0.39"])
                .await;
        }
        Databases::Clusters => {
            expect_ok(
                case,
                call(
                    router,
                    "CreateDBCluster",
                    &params![
                        "DBClusterIdentifier" => identifier,
                        "Engine" => "aurora-mysql",
                        "MasterUsername" => MASTER_USER,
                        "MasterUserPassword" => MASTER_PASSWORD,
                    ],
                )
                .await,
            );
        }
    }
    poll_database_until(router, case, kind, identifier, "available").await;
}

/// Poll the report of `kind` until the database `identifier` reports `status`, answering the body
/// it settled on.
async fn poll_database_until(
    router: &MultiServiceRouter,
    case: &str,
    kind: Databases,
    identifier: &str,
    status: &str,
) -> String {
    let request = params![kind.identifier_member() => identifier];
    let (body, _) = poll_until(
        case,
        &format!("{identifier} reaching {status}"),
        || call(router, kind.describe(), &request),
        |http_status, body| http_status == 200 && text(body, kind.status_member()) == status,
    )
    .await;
    body
}

/// Poll `DescribeBlueGreenDeployments` until the deployment `identifier` reports `status`.
async fn poll_deployment_until(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    status: &str,
) {
    let request = params!["BlueGreenDeploymentIdentifier" => identifier];
    poll_until(
        case,
        &format!("deployment {identifier} reaching {status}"),
        || call(router, "DescribeBlueGreenDeployments", &request),
        |http_status, body| http_status == 200 && text(body, "Status") == status,
    )
    .await;
}

/// The awsQuery parameters carrying `tags` on a call that takes a `TagList`.
fn tag_params(prefix: &str, tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .enumerate()
        .flat_map(|(index, (key, value))| {
            [
                (format!("{prefix}.{}.Key", index + 1), (*key).to_string()),
                (format!("{prefix}.{}.Value", index + 1), (*value).to_string()),
            ]
        })
        .collect()
}

/// `AddTagsToResource` for `resource_name`.
async fn add_tags(
    router: &MultiServiceRouter,
    case: &str,
    resource_name: &str,
    tags: &[(&str, &str)],
) {
    let mut request = vec![("ResourceName".to_string(), resource_name.to_string())];
    request.extend(tag_params("Tags.Tag", tags));
    expect_ok(case, call(router, "AddTagsToResource", &request).await);
}

/// `RemoveTagsFromResource` for `resource_name`.
async fn remove_tags(
    router: &MultiServiceRouter,
    case: &str,
    resource_name: &str,
    keys: &[&str],
) {
    let mut request = vec![("ResourceName".to_string(), resource_name.to_string())];
    for (index, key) in keys.iter().enumerate() {
        request.push((format!("TagKeys.member.{}", index + 1), (*key).to_string()));
    }
    expect_ok(case, call(router, "RemoveTagsFromResource", &request).await);
}

/// The `(Key, Value)` of every tag `ListTagsForResource` reports for `resource_name`, in the
/// order it reports them.
async fn listed_tags(
    router: &MultiServiceRouter,
    case: &str,
    resource_name: &str,
) -> Vec<(String, String)> {
    let body = expect_ok(
        case,
        call(
            router,
            "ListTagsForResource",
            &[("ResourceName", resource_name)],
        )
        .await,
    );
    subtrees(&body, "Tag")
        .iter()
        .map(|tag| {
            (
                optional_text(tag, "Key").unwrap_or_default(),
                optional_text(tag, "Value").unwrap_or_default(),
            )
        })
        .collect()
}

/// `tags` as the pairs a report of them answers with.
fn expected_tags(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// Assert that each of the two databases of a standing deployment reports exactly the tag set it
/// is expected to carry, after the write `wrote` names.
///
/// Both are read after every write, because the rule under test is that a write against one ARN
/// is a write about that database ALONE: a leak shows as the other database's set having changed.
async fn assert_tag_sets(
    router: &MultiServiceRouter,
    case: &str,
    wrote: &str,
    blue: (&str, &[(String, String)]),
    green: (&str, &[(String, String)]),
) {
    for (what, (arn, expected)) in [("blue", blue), ("green", green)] {
        let listed = listed_tags(router, case, arn).await;
        assert_eq!(
            listed,
            expected.to_vec(),
            "case {case:?}: after {wrote}, the {what} database must carry {expected:?}, got \
             {listed:?}"
        );
    }
}

/// `CreateBlueGreenDeployment` over `source_arn` carrying `tags`, answering the identifier the
/// service assigned the deployment and the identifier of the green database it cloned.
async fn create_deployment(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    source_arn: &str,
    tags: &[(&str, &str)],
) -> (String, String) {
    let mut request: Vec<(String, String)> = vec![
        ("BlueGreenDeploymentName".to_string(), name.to_string()),
        ("Source".to_string(), source_arn.to_string()),
    ];
    request.extend(tag_params("Tags.Tag", tags));
    let created = expect_ok(
        case,
        call(router, "CreateBlueGreenDeployment", &request).await,
    );
    let green = text(&created, "Target")
        .rsplit(':')
        .next()
        .expect("the target ARN names the green database")
        .to_string();
    (
        text(&created, "BlueGreenDeploymentIdentifier"),
        green,
    )
}

/// One row of the tag-propagation table.
struct TagCase {
    case: &'static str,
    kind: Databases,
    /// The tags the BLUE database carries when the deployment is created, in the order it
    /// carries them.
    blue: &'static [(&'static str, &'static str)],
    /// The tags the create carries for the DEPLOYMENT itself.
    deployment: &'static [(&'static str, &'static str)],
    /// The tag staged on the GREEN database after the deployment was created.
    staged: (&'static str, &'static str),
}

/// The rows: both kinds of database, tag sets differing in count and order, and values of
/// different forms — an empty value, a value with spaces and non-ASCII text.
const TAG_CASES: &[TagCase] = &[
    TagCase {
        case: "DB instances, three blue tags",
        kind: Databases::Instances,
        blue: &[
            ("owner", "platform"),
            ("cost-centre", "ledger 42"),
            ("описание", "производство"),
        ],
        deployment: &[("change", "CHG-1")],
        staged: ("green-note", "staged"),
    },
    TagCase {
        case: "DB clusters, one blue tag with an empty value",
        kind: Databases::Clusters,
        blue: &[("stage", "")],
        deployment: &[("change", "CHG-2"), ("approval", "granted")],
        staged: ("green-note", "pre-switchover"),
    },
];

#[tokio::test]
async fn the_production_tag_set_follows_the_name_production_is_reached_by() {
    for TagCase {
        case,
        kind,
        blue,
        deployment,
        staged,
    } in TAG_CASES
    {
        let router = emulator();
        let blue_name = "emu-bluegreen-tags";
        let retired = format!("{blue_name}-old1");
        let source_arn = kind.arn(blue_name);
        available_blue(&router, case, *kind, blue_name).await;
        add_tags(&router, case, &source_arn, blue).await;

        let (identifier, green) =
            create_deployment(&router, case, "emuTagged", &source_arn, deployment).await;
        let green_arn = kind.arn(&green);
        poll_database_until(&router, case, *kind, &green, "available").await;
        poll_deployment_until(&router, case, &identifier, BLUE_GREEN_STATUS_AVAILABLE).await;

        // The green database was cloned from the blue one, tags included, and carries the
        // service tag naming the deployment that provisioned it; the `Tags` the create carried
        // are the DEPLOYMENT's.
        let mut green_now = expected_tags(blue);
        green_now.push((
            BLUE_GREEN_DEPLOYMENT_ID_TAG_KEY.to_string(),
            identifier.clone(),
        ));
        let on_green = listed_tags(&router, case, &green_arn).await;
        assert_eq!(
            on_green, green_now,
            "case {case:?}: the green database must carry the blue database's tags and the \
             deployment's own service tag, got {on_green:?}"
        );
        let on_deployment = listed_tags(&router, case, &deployment_arn(&identifier)).await;
        assert_eq!(
            on_deployment,
            expected_tags(deployment),
            "case {case:?}: the deployment must carry the tags the create assigned it, got \
             {on_deployment:?}"
        );
        let on_blue = listed_tags(&router, case, &source_arn).await;
        assert_eq!(
            on_blue,
            expected_tags(blue),
            "case {case:?}: the blue database keeps its own tags, got {on_blue:?}"
        );

        // The two databases carry independent tag sets from the moment the green one was
        // created: a tag written on the blue database after that, a tag taken off it again, and
        // a tag of its CREATION set taken off it are each a write about the blue database
        // alone, and the green database keeps the set it was created with.
        let mut blue_now = expected_tags(blue);
        let blue_only = ("release", "written-after-the-create");
        add_tags(&router, case, &source_arn, &[blue_only]).await;
        blue_now.push((blue_only.0.to_string(), blue_only.1.to_string()));
        assert_tag_sets(
            &router,
            case,
            "a tag written on the blue database alone",
            (&source_arn, &blue_now),
            (&green_arn, &green_now),
        )
        .await;

        remove_tags(&router, case, &source_arn, &[blue_only.0]).await;
        blue_now.retain(|(key, _)| key != blue_only.0);
        assert_tag_sets(
            &router,
            case,
            "that tag taken off the blue database again",
            (&source_arn, &blue_now),
            (&green_arn, &green_now),
        )
        .await;

        let shared = blue[0].0;
        remove_tags(&router, case, &source_arn, &[shared]).await;
        blue_now.retain(|(key, _)| key != shared);
        assert_tag_sets(
            &router,
            case,
            "a creation tag taken off the blue database",
            (&source_arn, &blue_now),
            (&green_arn, &green_now),
        )
        .await;

        // A tag staged on the green environment while it is being tested is the green
        // environment's own.
        add_tags(&router, case, &green_arn, &[*staged]).await;
        green_now.push((staged.0.to_string(), staged.1.to_string()));
        assert_tag_sets(
            &router,
            case,
            "a tag staged on the green database alone",
            (&source_arn, &blue_now),
            (&green_arn, &green_now),
        )
        .await;

        expect_ok(
            case,
            call(
                &router,
                "SwitchoverBlueGreenDeployment",
                &params!["BlueGreenDeploymentIdentifier" => identifier.clone()],
            )
            .await,
        );
        poll_deployment_until(
            &router,
            case,
            &identifier,
            BLUE_GREEN_STATUS_SWITCHOVER_COMPLETED,
        )
        .await;
        poll_database_until(&router, case, *kind, blue_name, "available").await;
        poll_database_until(&router, case, *kind, &retired, "available").await;

        // Production is reached by the name it has always been reached by, and carries the tag
        // set production carried at the switchover: that set was asserted on the database that
        // took production over, so the tag staged on the green environment alone — and the
        // service tag the green database was provisioned with — stop being carried there.
        let on_production = listed_tags(&router, case, &source_arn).await;
        assert_eq!(
            on_production, blue_now,
            "case {case:?}: production must carry the production tag set after the switchover, \
             got {on_production:?}"
        );
        // And the database renamed out of the way keeps the tags it has always carried:
        // nothing was taken off it.
        let on_retired = listed_tags(&router, case, &kind.arn(&retired)).await;
        assert_eq!(
            on_retired, blue_now,
            "case {case:?}: the retired database must keep the tags it has always carried, got \
             {on_retired:?}"
        );
        assert!(
            !on_retired.iter().any(|(key, _)| key == staged.0)
                && !on_production.iter().any(|(key, _)| key == staged.0),
            "case {case:?}: the tag staged on the green environment alone stops being carried, \
             got {on_production:?} and {on_retired:?}"
        );
        // The deployment's own tags are untouched by the switchover.
        let on_deployment = listed_tags(&router, case, &deployment_arn(&identifier)).await;
        assert_eq!(
            on_deployment,
            expected_tags(deployment),
            "case {case:?}: the deployment keeps the tags it was created with, got \
             {on_deployment:?}"
        );
    }
}

/// The action a tag-conditioned grant below covers.
const SWITCHOVER_ACTION: &str = "rds:SwitchoverBlueGreenDeployment";

/// The tag key every document below is conditioned on, and the value it admits.
const APPROVAL_KEY: &str = "approval";
const APPROVED: &str = "granted";

/// A one-statement document: `effect` on the switchover over every resource, under `condition`.
fn conditioned(effect: &str, condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Action":"{SWITCHOVER_ACTION}","Resource":"*","Condition":{condition}}}]}}"#
    )
}

/// The clause a refusal closes with when no readable statement allows the action.
fn no_allow_reason() -> String {
    format!("because no identity-based policy allows the {SWITCHOVER_ACTION} action")
}

/// One row of the tag-conditioned authorization table.
struct GrantCase {
    case: &'static str,
    /// The tags the DEPLOYMENT carries.
    tags: &'static [(&'static str, &'static str)],
    /// The documents in force on the calling role, built from [`conditioned`].
    documents: fn() -> Vec<(&'static str, String)>,
    /// Whether the switchover is served; a refused one is this gate's 403.
    served: bool,
    /// The clause the refusal closes with, for a row that is refused.
    reason: fn() -> String,
}

/// The rows: every way a document conditioned on the deployment's tags decides the call.
fn grant_cases() -> Vec<GrantCase> {
    vec![
        GrantCase {
            case: "the approval tag with the value the grant requires",
            tags: &[(APPROVAL_KEY, APPROVED)],
            documents: || {
                vec![(
                    "allow-approved",
                    conditioned(
                        "Allow",
                        r#"{"StringEquals":{"aws:ResourceTag/approval":"granted"}}"#,
                    ),
                )]
            },
            served: true,
            reason: String::new,
        },
        GrantCase {
            case: "the approval tag carrying another value",
            tags: &[(APPROVAL_KEY, "pending")],
            documents: || {
                vec![(
                    "allow-approved",
                    conditioned(
                        "Allow",
                        r#"{"StringEquals":{"aws:ResourceTag/approval":"granted"}}"#,
                    ),
                )]
            },
            served: false,
            reason: no_allow_reason,
        },
        GrantCase {
            case: "a deployment carrying no approval tag at all",
            tags: &[("change", "CHG-3")],
            documents: || {
                vec![(
                    "allow-approved",
                    conditioned(
                        "Allow",
                        r#"{"StringEquals":{"aws:ResourceTag/approval":"granted"}}"#,
                    ),
                )]
            },
            served: false,
            reason: no_allow_reason,
        },
        GrantCase {
            case: "a grant matching the approval tag by pattern",
            tags: &[(APPROVAL_KEY, "granted-by-change-board")],
            documents: || {
                vec![(
                    "allow-approved",
                    conditioned("Allow", r#"{"StringLike":{"aws:ResourceTag/approval":"gra*"}}"#),
                )]
            },
            served: true,
            reason: String::new,
        },
        GrantCase {
            // Amazon RDS publishes its own resource-tag key family beside the global one,
            // named after the ARN's resource type ("Condition keys for Amazon RDS", IAM
            // Service Authorization Reference), so a document written in that spelling
            // decides the same call the same way.
            case: "a grant written under this service's own key family",
            tags: &[(APPROVAL_KEY, APPROVED)],
            documents: || {
                vec![(
                    "allow-approved",
                    conditioned(
                        "Allow",
                        r#"{"StringEquals":{"rds:deployment-tag/approval":"granted"}}"#,
                    ),
                )]
            },
            served: true,
            reason: String::new,
        },
        GrantCase {
            case: "that same family requiring a value the deployment does not carry",
            tags: &[(APPROVAL_KEY, "pending")],
            documents: || {
                vec![(
                    "allow-approved",
                    conditioned(
                        "Allow",
                        r#"{"StringEquals":{"rds:deployment-tag/approval":"granted"}}"#,
                    ),
                )]
            },
            served: false,
            reason: no_allow_reason,
        },
        GrantCase {
            case: "a tag-conditioned deny beside a grant of the whole service",
            tags: &[(APPROVAL_KEY, APPROVED), ("freeze", "on")],
            documents: || {
                vec![
                    (
                        "allow-rds",
                        r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Action":"rds:*","Resource":"*"}]}"#
                            .to_string(),
                    ),
                    (
                        "deny-frozen",
                        conditioned("Deny", r#"{"StringEquals":{"aws:ResourceTag/freeze":"on"}}"#),
                    ),
                ]
            },
            served: false,
            reason: || "with an explicit deny in an identity-based policy".to_string(),
        },
    ]
}

/// Stand the blue instance and a deployment of it up as the account's own credential, answering
/// the deployment's identifier and the ARN of the green database it cloned, once the deployment
/// is `AVAILABLE`.
///
/// `blue_tags` go on the BLUE instance before the deployment is created, so they are part of the
/// set the green database is cloned with; `tags` are the deployment's own.
async fn deployment_ready_for(
    router: &MultiServiceRouter,
    case: &str,
    blue_name: &str,
    blue_tags: &[(&str, &str)],
    tags: &[(&str, &str)],
) -> (String, String) {
    let source_arn = Databases::Instances.arn(blue_name);
    expect_ok(
        case,
        rds_as(
            router,
            ACCOUNT_KEY_ID,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", blue_name),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
            ],
        )
        .await,
    );
    let blue_request = [("DBInstanceIdentifier", blue_name)];
    poll_until(
        case,
        &format!("{blue_name} reaching available"),
        || {
            rds_as(
                router,
                ACCOUNT_KEY_ID,
                "DescribeDBInstances",
                &blue_request,
            )
        },
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;

    // The tags the BLUE instance carries when the deployment is created, written through the
    // account's own credential so the write itself is never the thing under test.
    if !blue_tags.is_empty() {
        let mut request: Vec<(String, String)> =
            vec![("ResourceName".to_string(), source_arn.clone())];
        request.extend(tag_params("Tags.Tag", blue_tags));
        let sent: Vec<(&str, &str)> = request
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        expect_ok(
            case,
            rds_as(router, ACCOUNT_KEY_ID, "AddTagsToResource", &sent).await,
        );
    }

    let mut request: Vec<(String, String)> = vec![
        (
            "BlueGreenDeploymentName".to_string(),
            format!("emu{}", blue_name.replace('-', "")),
        ),
        ("Source".to_string(), source_arn.clone()),
    ];
    request.extend(tag_params("Tags.Tag", tags));
    let sent: Vec<(&str, &str)> = request
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let created = expect_ok(
        case,
        rds_as(
            router,
            ACCOUNT_KEY_ID,
            "CreateBlueGreenDeployment",
            &sent,
        )
        .await,
    );
    let identifier = text(&created, "BlueGreenDeploymentIdentifier");
    // The green environment has to be there before production can move to it, so both the green
    // database and the deployment are polled for the CONDITION the switchover needs.
    let green = text(&created, "Target")
        .rsplit(':')
        .next()
        .expect("the target ARN names the green database")
        .to_string();
    let green_request = [("DBInstanceIdentifier", green.as_str())];
    poll_until(
        case,
        &format!("{green} reaching available"),
        || {
            rds_as(
                router,
                ACCOUNT_KEY_ID,
                "DescribeDBInstances",
                &green_request,
            )
        },
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
    let request = [("BlueGreenDeploymentIdentifier", identifier.as_str())];
    poll_until(
        case,
        &format!("deployment {identifier} reaching {BLUE_GREEN_STATUS_AVAILABLE}"),
        || {
            rds_as(
                router,
                ACCOUNT_KEY_ID,
                "DescribeBlueGreenDeployments",
                &request,
            )
        },
        |status, body| status == 200 && text(body, "Status") == BLUE_GREEN_STATUS_AVAILABLE,
    )
    .await;
    (identifier, Databases::Instances.arn(&green))
}

#[tokio::test]
async fn a_switchover_is_decided_by_the_deployments_own_resource_tags() {
    let router = iam_emulator();
    for (index, row) in grant_cases().into_iter().enumerate() {
        let case = row.case;
        let blue_name = format!("emu-bgd-grant-{index}");
        let identifier = deployment_ready_for(&router, case, &blue_name, &[], row.tags)
            .await
            .0;
        let role = format!("rds-bgd-grant-{index}");
        let (akid, principal) =
            session_of(&router, case, &role, &(row.documents)()).await;

        let (status, body) = rds_as(
            &router,
            &akid,
            "SwitchoverBlueGreenDeployment",
            &[("BlueGreenDeploymentIdentifier", identifier.as_str())],
        )
        .await;
        if row.served {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the switchover to be served, got {status} {body}"
            );
            let reported = texts(&body, "Status");
            assert!(
                !reported.is_empty(),
                "case {case:?}: the served switchover reports the deployment's status, got {body}"
            );
            continue;
        }

        assert_eq!(
            status, DENIED_STATUS,
            "case {case:?}: expected HTTP {DENIED_STATUS}, got {status} {body}"
        );
        assert_eq!(
            member(&body, "Code"),
            ACCESS_DENIED,
            "case {case:?}: expected {ACCESS_DENIED}, got {body}"
        );
        assert_eq!(
            member(&body, "Message"),
            format!(
                "User: {principal} is not authorized to perform: {SWITCHOVER_ACTION} on resource: \
                 {} {}",
                deployment_arn(&identifier),
                (row.reason)()
            ),
            "case {case:?}: expected IAM's refusal naming the deployment, got {body}"
        );

        // Nothing was switched over: the deployment is still waiting to be, production is still
        // the database it has always been, and no database was renamed out of the way.
        let (status, reported) = rds_as(
            &router,
            ACCOUNT_KEY_ID,
            "DescribeBlueGreenDeployments",
            &[("BlueGreenDeploymentIdentifier", identifier.as_str())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the deployment must still be readable, got {status} {reported}"
        );
        assert_eq!(
            text(&reported, "Status"),
            BLUE_GREEN_STATUS_AVAILABLE,
            "case {case:?}: the refused switchover must leave the deployment available, got \
             {reported}"
        );
        let (status, retired) = rds_as(
            &router,
            ACCOUNT_KEY_ID,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &format!("{blue_name}-old1"))],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the refused switchover must have renamed nothing, got {status} \
             {retired}"
        );
    }
}

// A tag REPORT over each environment's own ARN, decided by the tags that database itself carries

/// The action the tag-scoped grants below cover.
const LIST_TAGS_ACTION: &str = "rds:ListTagsForResource";

/// A one-statement document allowing the tag report over every resource, under `condition`.
fn may_list_tags_under(condition: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"Allow","Action":"{LIST_TAGS_ACTION}","Resource":"*","Condition":{condition}}}]}}"#
    )
}

/// The clause a tag report's refusal closes with when no readable statement allows it.
fn no_list_tags_allow_reason() -> String {
    format!("because no identity-based policy allows the {LIST_TAGS_ACTION} action")
}

/// The tag the BLUE database of the table below carries from before the deployment existed, which
/// the green database is therefore cloned with.
const CLONED_TAG: (&str, &str) = ("owner", "platform");

/// The tag written on the BLUE database AFTER the deployment exists: the green database does not
/// carry it.
const BLUE_ONLY_TAG: (&str, &str) = ("release", "r-7");

/// The tag staged on the GREEN database alone while it is being tested.
const GREEN_ONLY_TAG: (&str, &str) = ("green-note", "staged");

/// One row of the tag-scoped read table: the clause the role's one grant is conditioned on —
/// built from the deployment's identifier, which is what a clause about the service tag names —
/// and whether the read of each environment's ARN is served.
struct ScopedReadCase {
    case: &'static str,
    condition: fn(&str) -> String,
    blue_served: bool,
    green_served: bool,
}

/// The rows: every way a grant conditioned on one database's tags decides the report of each
/// database's, spanning a key only blue carries, a key only green carries, a key both carry, a
/// value neither carries, the ABSENCE of a key, the service tag the green database alone carries,
/// and this service's own resource-tag key family beside the global one.
const SCOPED_READ_CASES: &[ScopedReadCase] = &[
    ScopedReadCase {
        case: "the tag written on blue after the deployment existed",
        condition: |_| r#"{"StringEquals":{"aws:ResourceTag/release":"r-7"}}"#.to_string(),
        blue_served: true,
        green_served: false,
    },
    ScopedReadCase {
        case: "the tag staged on green alone",
        condition: |_| r#"{"StringEquals":{"aws:ResourceTag/green-note":"staged"}}"#.to_string(),
        blue_served: false,
        green_served: true,
    },
    ScopedReadCase {
        case: "a tag both databases carry from the clone",
        condition: |_| r#"{"StringEquals":{"aws:ResourceTag/owner":"platform"}}"#.to_string(),
        blue_served: true,
        green_served: true,
    },
    ScopedReadCase {
        case: "that key required with a value neither carries",
        condition: |_| r#"{"StringEquals":{"aws:ResourceTag/owner":"finance"}}"#.to_string(),
        blue_served: false,
        green_served: false,
    },
    ScopedReadCase {
        case: "the absence of the blue-only key",
        condition: |_| r#"{"Null":{"aws:ResourceTag/release":"true"}}"#.to_string(),
        blue_served: false,
        green_served: true,
    },
    ScopedReadCase {
        case: "the service tag naming the deployment",
        condition: |identifier| {
            format!(
                r#"{{"StringEquals":{{"aws:ResourceTag/{BLUE_GREEN_DEPLOYMENT_ID_TAG_KEY}":"{identifier}"}}}}"#
            )
        },
        blue_served: false,
        green_served: true,
    },
    ScopedReadCase {
        case: "the green-only key under this service's own key family",
        condition: |_| r#"{"StringEquals":{"rds:db-tag/green-note":"staged"}}"#.to_string(),
        blue_served: false,
        green_served: true,
    },
];

#[tokio::test]
async fn a_tag_report_is_decided_by_the_tags_the_addressed_database_carries() {
    let router = iam_emulator();
    let setup = "the deployment the rows read over";
    let blue_name = "emu-bgd-scoped-read";
    let (identifier, green_arn) = deployment_ready_for(
        &router,
        setup,
        blue_name,
        &[CLONED_TAG],
        &[("change", "CHG-9")],
    )
    .await;
    let blue_arn = Databases::Instances.arn(blue_name);
    // One tag on each database AFTER the deployment exists, so the two sets differ: the rows
    // below are about which database a grant conditioned on one of them reaches.
    for (arn, tag) in [(&blue_arn, BLUE_ONLY_TAG), (&green_arn, GREEN_ONLY_TAG)] {
        let request = [
            ("ResourceName", arn.as_str()),
            ("Tags.Tag.1.Key", tag.0),
            ("Tags.Tag.1.Value", tag.1),
        ];
        expect_ok(
            setup,
            rds_as(&router, ACCOUNT_KEY_ID, "AddTagsToResource", &request).await,
        );
    }

    for (index, row) in SCOPED_READ_CASES.iter().enumerate() {
        let case = row.case;
        let document = may_list_tags_under(&(row.condition)(&identifier));
        let role = format!("rds-tag-read-{index}");
        let (akid, principal) =
            session_of(&router, case, &role, &[("allow-tag-read", document)]).await;

        for (what, arn, served) in [
            ("blue", &blue_arn, row.blue_served),
            ("green", &green_arn, row.green_served),
        ] {
            let (status, body) = rds_as(
                &router,
                &akid,
                "ListTagsForResource",
                &[("ResourceName", arn.as_str())],
            )
            .await;
            if served {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the report of the {what} database's tags must be served, got \
                     {status} {body}"
                );
                continue;
            }
            assert_eq!(
                status, DENIED_STATUS,
                "case {case:?}: the report of the {what} database's tags must be refused with \
                 HTTP {DENIED_STATUS}, got {status} {body}"
            );
            assert_eq!(
                member(&body, "Code"),
                ACCESS_DENIED,
                "case {case:?}: expected {ACCESS_DENIED} on the {what} database, got {body}"
            );
            assert_eq!(
                member(&body, "Message"),
                format!(
                    "User: {principal} is not authorized to perform: {LIST_TAGS_ACTION} on \
                     resource: {arn} {}",
                    no_list_tags_allow_reason()
                ),
                "case {case:?}: expected IAM's refusal naming the {what} database, got {body}"
            );
        }
    }
}
