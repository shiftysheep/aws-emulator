// SPDX-License-Identifier: CC0-1.0

//! What a CloudFormation stack that declares Amazon RDS resources leaves behind: the OPTION
//! GROUP it declared, and the ENDPOINTS it publishes for a DB instance and a DB cluster.
//!
//! The rules under test:
//!
//! * **A resource type a stack declares is created in the service that OWNS it**, so that
//!   service's own read resolves it after the stack reports `CREATE_COMPLETE`. For
//!   `AWS::RDS::OptionGroup` that service is Amazon RDS and that read is
//!   `DescribeOptionGroups`, and the options the declaration asked for are the ones the group
//!   then carries — a DB instance in the same stack naming the group is what proves the
//!   group is resolvable where a client's own instance would resolve it.
//! * **An endpoint a stack publishes for a resource is the one the owning service published
//!   for it**, read off that service rather than computed: a client takes the address and the
//!   port out of a stack output and CONNECTS to them, so a value of another shape is an
//!   address nothing answers on. `AWS::RDS::DBInstance` publishes `Endpoint.Address` and
//!   `Endpoint.Port`, and `AWS::RDS::DBCluster` those two plus `ReadEndpoint.Address`.
//! * **An endpoint a stack publishes is an address a client of this emulator can DIAL**: the
//!   value is what a client opens a connection to, so the host it carries has to be a host of
//!   this emulator's own — the interface the core bound the resource's listeners on — served on
//!   the port published beside it. A name announced beneath a zone is answered by no resolver
//!   on the machine a client runs on, so a stack that publishes one reports a database nothing
//!   can reach while it answers `CREATE_COMPLETE`.
//! * **A property the owning service REFUSES is the resource's own failure**, in that
//!   service's words: a declared `AssociatedRoles` entry naming a role IAM holds nothing
//!   under cannot be associated, so the DB instance fails with Amazon RDS's own sentence for
//!   a role integration it cannot perform and the stack rolls back.
//!
//! Three crates have to agree for these to hold — CloudFormation deploys the estate, Amazon
//! RDS owns the resources and their endpoints, and IAM answers for the role — so the suite
//! lives here rather than in any one of them.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, blocks_of, element, elements, form_encode, opt_element};
use crate::rds_cluster_one_database_behind_both_doors::{
    dialable_pair, Session, ENGINE_VERSION as PLAINTEXT_ENGINE_VERSION,
    MASTER_PASSWORD as ENGINE_PASSWORD, MASTER_USER as ENGINE_USER,
};

/// The Region every request here is signed for, and so the Region the estate lives in.
const REGION: &str = "us-west-2";

/// The master user every DB resource below is created with, and its password — test
/// credentials, and the only place in this suite they appear.
const MASTER_USER: &str = "emuadmin";
const MASTER_PASSWORD: &str = "emu-Secret-99";

/// The class and the storage a declared DB instance is offered with.
const INSTANCE_CLASS: &str = "db.t3.micro";
const ALLOCATED_STORAGE: &str = "20";

/// The engine and the major version the declared option group is for, and an option that
/// engine publishes (`DescribeOptionGroupOptions`, which is where a client reads them).
const OPTION_GROUP_ENGINE: &str = "mysql";
const OPTION_GROUP_MAJOR_VERSION: &str = "8.0";
const DECLARED_OPTION: &str = "MEMCACHED";

/// The statuses a stack settles in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";

/// The `ResourceStatus` a resource whose create failed reports.
const RESOURCE_CREATE_FAILED: &str = "CREATE_FAILED";

/// What Amazon RDS answers for a role it cannot act under: ONE fixed sentence, spelled out
/// here rather than taken from the code under test.
const ROLE_NOT_TRUSTED: &str = "IAM role ARN value is invalid or does not include the \
                                required permissions for: AWS_ROLE_INTEGRATION";

/// How long one poll waits before the next, and how many are made: every transition waited
/// for here is owed on another service's own clock, so the suite waits for the CONDITION
/// rather than for a span, with a budget far longer than the spans themselves so a loaded
/// host does not decide the outcome.
const POLL: Duration = Duration::from_millis(50);
/// See [`POLL`].
const POLLS: usize = 2_400;

/// The emulator as it is ASSEMBLED, on one engine: the CloudFormation provisioner's own calls
/// are dispatched back into this same router, so the resources it creates are the ones these
/// reads resolve.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature is never checked here, as in every other suite of this crate; the
    // credential scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what
/// routes the request and what each handler reads its Region from.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One awsQuery call of `service`, answered with the HTTP status and the XML body.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One CloudFormation call over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "cloudformation", "2010-05-15", action, members).await
}

/// One Amazon RDS call over its awsQuery wire, answered with the status and the body.
async fn rds(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "rds", "2014-10-31", action, members).await
}

/// Deploy `body` as the stack `stack` and answer the status it settled in, with the stack's
/// own answer.
async fn deploy(router: &MultiServiceRouter, stack: &str, body: &str) -> (String, String) {
    let (status, answered) = cloudformation(
        router,
        "CreateStack",
        &[
            ("StackName", stack),
            ("TemplateBody", body),
            ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateStack {stack:?}: expected HTTP 200, got {status} with body {answered}"
    );
    let mut last = stack_state(router, stack).await;
    for _ in 0..POLLS {
        if !last.0.ends_with("_IN_PROGRESS") {
            return last;
        }
        tokio::time::sleep(POLL).await;
        last = stack_state(router, stack).await;
    }
    last
}

/// The `StackStatus` the stack reports now, with the answer it was read from.
async fn stack_state(router: &MultiServiceRouter, stack: &str) -> (String, String) {
    let (status, body) = cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "DescribeStacks {stack:?}: expected HTTP 200, got {status} with body {body}"
    );
    (opt_element(&body, "StackStatus").unwrap_or_default(), body)
}

/// The value the stack published under the output `key`, read out of the stack's `Outputs`
/// block so no other repeated `member` of the answer is mistaken for one.
fn output(answered: &str, key: &str) -> Option<String> {
    let outputs = block_of(answered, "Outputs")?;
    blocks_of(outputs, "member")
        .into_iter()
        .find(|member| opt_element(member, "OutputKey").as_deref() == Some(key))
        .and_then(|member| opt_element(member, "OutputValue"))
}

/// Every `ResourceStatusReason` the stack has recorded, so a deployment that did not settle
/// where the case says reports WHY.
async fn failure_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, events) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    elements(&events, "ResourceStatusReason")
}

/// Rule: the option group a stack declares exists in Amazon RDS afterwards, carrying the
/// engine, the major version and the options its declaration asked for — and a DB instance of
/// the same stack resolves it by name.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cfn_option_group_is_created_in_amazon_rds() {
    const STACK: &str = "xsvc-rds-option-group";
    let router = build_router();
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "an option group and a DB instance configured from it",
        "Resources": {
            "Options": {
                "Type": "AWS::RDS::OptionGroup",
                "Properties": {
                    "EngineName": OPTION_GROUP_ENGINE,
                    "MajorEngineVersion": OPTION_GROUP_MAJOR_VERSION,
                    "OptionGroupDescription": "the stack's own option group",
                    "OptionConfigurations": [{ "OptionName": DECLARED_OPTION }],
                },
            },
            "DbInstance": {
                "Type": "AWS::RDS::DBInstance",
                "Properties": {
                    "DBInstanceIdentifier": format!("{STACK}-db"),
                    "Engine": OPTION_GROUP_ENGINE,
                    "DBInstanceClass": INSTANCE_CLASS,
                    "AllocatedStorage": ALLOCATED_STORAGE,
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": MASTER_PASSWORD,
                    "OptionGroupName": { "Ref": "Options" },
                },
            },
        },
        "Outputs": {
            "OptionGroupName": { "Value": { "Ref": "Options" } },
        },
    })
    .to_string();

    let (settled, answered) = deploy(&router, STACK, &template).await;
    assert_eq!(
        settled,
        CREATE_COMPLETE,
        "expected the stack to settle in {CREATE_COMPLETE}, got {settled:?} with resource \
         failures {:?}",
        failure_reasons(&router, STACK).await
    );
    let name = output(&answered, "OptionGroupName")
        .unwrap_or_else(|| panic!("expected the stack to publish its option group's name"));

    // Amazon RDS's OWN read of the group: the service that holds an option group is where a
    // client resolves one, so this is what proves the stack created it there.
    let (status, body) = rds(&router, "DescribeOptionGroups", &[("OptionGroupName", &name)]).await;
    assert_eq!(
        status, 200,
        "expected Amazon RDS to hold the option group {name:?}, got {status} with {body}"
    );
    for (member, expected) in [
        ("EngineName", OPTION_GROUP_ENGINE),
        ("MajorEngineVersion", OPTION_GROUP_MAJOR_VERSION),
    ] {
        let reported = element(&body, member);
        assert_eq!(
            reported, expected,
            "expected the group's {member} to be {expected:?}, got {reported:?} in {body}"
        );
    }
    let options = elements(&body, "OptionName");
    assert!(
        options.iter().any(|option| option == DECLARED_OPTION),
        "expected the declared option {DECLARED_OPTION:?} on the group, got {options:?}"
    );
}

/// One resource kind the endpoint rule holds for: the type, the properties it is declared
/// with, the attributes it publishes and the members the owning service reports them as.
struct EndpointCase {
    case: &'static str,
    stack: &'static str,
    resource_type: &'static str,
    /// The engine the resource runs: RDS for MySQL for the instance, Aurora PostgreSQL for
    /// the cluster.
    engine: &'static str,
    /// `(stack output, the `Fn::GetAtt` attribute, the describe's own member)` triples.
    published: &'static [(&'static str, &'static str, &'static str)],
    /// The describe that answers for the resource, and the member addressing it.
    describe: &'static str,
    identifier_member: &'static str,
}

const ENDPOINT_CASES: &[EndpointCase] = &[
    EndpointCase {
        case: "a DB instance",
        stack: "xsvc-rds-endpoint-instance",
        resource_type: "AWS::RDS::DBInstance",
        engine: "mysql",
        // The instance reports its endpoint as the `Endpoint` STRUCTURE, whose `Address` and
        // `Port` the type publishes under the same two names.
        published: &[
            ("EndpointAddress", "Endpoint.Address", "Address"),
            ("EndpointPort", "Endpoint.Port", "Port"),
        ],
        describe: "DescribeDBInstances",
        identifier_member: "DBInstanceIdentifier",
    },
    EndpointCase {
        case: "a DB cluster",
        stack: "xsvc-rds-endpoint-cluster",
        resource_type: "AWS::RDS::DBCluster",
        engine: "aurora-postgresql",
        // The cluster reports both endpoints as SCALAR members of its own structure.
        published: &[
            ("EndpointAddress", "Endpoint.Address", "Endpoint"),
            ("EndpointPort", "Endpoint.Port", "Port"),
            ("ReaderAddress", "ReadEndpoint.Address", "ReaderEndpoint"),
        ],
        describe: "DescribeDBClusters",
        identifier_member: "DBClusterIdentifier",
    },
];

/// Rule: every endpoint a stack publishes for an RDS resource is the value the owning service
/// publishes for that resource, so a client that dials a stack output reaches the database.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cfn_rds_resource_publishes_the_endpoint_amazon_rds_published() {
    for endpoint_case in ENDPOINT_CASES {
        let case = endpoint_case.case;
        let router = build_router();
        let stack = endpoint_case.stack;
        let identifier = format!("{stack}-rsc");

        let mut properties = json!({
            endpoint_case.identifier_member: identifier,
            "Engine": endpoint_case.engine,
            "MasterUsername": MASTER_USER,
            "MasterUserPassword": MASTER_PASSWORD,
        });
        if endpoint_case.resource_type == "AWS::RDS::DBInstance" {
            properties["DBInstanceClass"] = Value::String(INSTANCE_CLASS.to_string());
            properties["AllocatedStorage"] = Value::String(ALLOCATED_STORAGE.to_string());
        }
        let mut outputs = serde_json::Map::new();
        for (output_key, attribute, _) in endpoint_case.published {
            outputs.insert(
                (*output_key).to_string(),
                json!({ "Value": { "Fn::GetAtt": ["Resource", attribute] } }),
            );
        }
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Description": "a database resource whose endpoint the stack publishes",
            "Resources": {
                "Resource": {
                    "Type": endpoint_case.resource_type,
                    "Properties": properties,
                },
            },
            "Outputs": Value::Object(outputs),
        })
        .to_string();

        let (settled, answered) = deploy(&router, stack, &template).await;
        assert_eq!(
            settled,
            CREATE_COMPLETE,
            "case {case:?}: expected the stack to settle in {CREATE_COMPLETE}, got {settled:?} \
             with resource failures {:?}",
            failure_reasons(&router, stack).await
        );

        // What the OWNING service publishes for the resource, which is what the stack's
        // outputs have to carry.
        let (status, body) = rds(
            &router,
            endpoint_case.describe,
            &[(endpoint_case.identifier_member, &identifier)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon RDS to resolve {identifier:?}, got {status} with \
             {body}"
        );
        // A DB instance carries its two values inside its `Endpoint` structure; a DB cluster
        // carries them as members of its own.
        let reported_in = block_of(&body, "Endpoint")
            .filter(|_| endpoint_case.resource_type == "AWS::RDS::DBInstance")
            .unwrap_or(&body);
        for (output_key, attribute, member) in endpoint_case.published {
            let published = element(reported_in, member);
            assert!(
                !published.is_empty(),
                "case {case:?}: expected Amazon RDS to publish {member} for {identifier:?}, got \
                 {body}"
            );
            let in_output = output(&answered, output_key).unwrap_or_else(|| {
                panic!("case {case:?}: expected the stack to publish {output_key}")
            });
            assert_eq!(
                in_output, published,
                "case {case:?}: expected {attribute} to be the {member} Amazon RDS published \
                 ({published:?}), got {in_output:?}"
            );
        }
    }
}

/// The database the clusters below are declared with, which the sessions opened on their
/// published endpoints log in on.
const CLUSTER_DATABASE: &str = "stackdb";

/// One cluster whose published endpoints are DIALLED, as the stack declares it.
struct DialledCluster {
    case: &'static str,
    stack: &'static str,
    /// The `Port` the declaration asks for, or `None` for a cluster declared without one —
    /// which runs on the engine family's published default. It is reported as the cluster's
    /// `Endpoint.Port` either way, that member being "the port that the database engine is
    /// listening on", so the row states what the stack must publish.
    declared_port: Option<&'static str>,
    /// The `Endpoint.Port` the stack publishes: the port the declaration asked for, and the
    /// Aurora PostgreSQL default ("RDS for PostgreSQL and Aurora PostgreSQL - 5432",
    /// `CreateDBClusterMessage$Port`) for a declaration carrying none.
    published_port: &'static str,
    /// The class a member DB instance the same stack declares is offered with, or `None` for a
    /// cluster the stack leaves with no member at all — a cluster mints its endpoints itself,
    /// so both shapes publish a pair.
    member_class: Option<&'static str>,
    /// The table the session on the writer endpoint creates, which the one on the reader
    /// endpoint reads back.
    table: &'static str,
}

/// The rows span what the rule generalises over: the cluster's MEMBERSHIP (none, and one
/// member DB instance the same stack declares), and the PORT its declaration names (none, so
/// the engine family's default, and one of its own) — the pair a client composes out of the
/// outputs has to be dialable in every one of them.
const DIALLED_CLUSTERS: &[DialledCluster] = &[
    DialledCluster {
        case: "a cluster the stack declares with no member instance",
        stack: "xsvc-rds-dialled-bare",
        declared_port: None,
        published_port: "5432",
        member_class: None,
        table: "bare_cluster_rows",
    },
    DialledCluster {
        case: "a cluster with a member instance and a port of its own",
        stack: "xsvc-rds-dialled-member",
        declared_port: Some("5433"),
        published_port: "5433",
        member_class: Some("db.r5.large"),
        table: "member_cluster_rows",
    },
];

/// The address half of the rule: a published endpoint names a host of THIS emulator's — the
/// interface the core bound the cluster's listeners on — rather than a name announced beneath a
/// zone, which no resolver on the machine a client runs on answers.
///
/// Either an address literal in the loopback block (bracketed where it is an IPv6 one), which is
/// where the core binds, or the single label a front door of this emulator is reached at. A name
/// with a zone beneath it is a value no client can be told to dial.
fn assert_own_host(case: &str, which: &str, host: &str) {
    let literal = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>();
    match literal {
        Ok(address) => assert!(
            address.is_loopback(),
            "case {case:?}: expected the {which} endpoint to name the interface this emulator \
             answers the cluster on, got {host:?}"
        ),
        Err(_) => assert!(
            !host.contains('.'),
            "case {case:?}: expected the {which} endpoint to be a host this emulator is reached \
             at, not a name announced beneath a zone, got {host:?}"
        ),
    }
}

/// Rule: every endpoint a stack publishes for a DB cluster is an address a client of this
/// emulator can open a connection to — a host of its own, served on the port published beside it
/// — so a client that reads `Endpoint.Address`/`Endpoint.Port` or `ReadEndpoint.Address` out of
/// the stack's outputs and dials them reaches the cluster's engine.
///
/// Asserted from the OUTPUTS ALONE, which is the position a client of the stack is in: nothing
/// is read out of Amazon RDS's own store, the pair is dialled over a real TCP connection, and a
/// row written through the writer endpoint is read back through the reader endpoint — which a
/// host nothing on this machine resolves, or one nothing answers on, could not pass.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cfn_cluster_endpoint_output_is_dialled_by_a_client_of_the_stack() {
    /// What the row the writer endpoint writes carries, and what the reader endpoint reads.
    const ROW: &str = "dialled the stack output";

    for cluster in DIALLED_CLUSTERS {
        let case = cluster.case;
        let router = build_router();
        let identifier = format!("{}-cluster", cluster.stack);
        let mut properties = json!({
            "DBClusterIdentifier": identifier,
            "Engine": "aurora-postgresql",
            "EngineVersion": PLAINTEXT_ENGINE_VERSION,
            "DatabaseName": CLUSTER_DATABASE,
            "MasterUsername": ENGINE_USER,
            "MasterUserPassword": ENGINE_PASSWORD,
        });
        if let Some(port) = cluster.declared_port {
            properties["Port"] = Value::String(port.to_string());
        }
        let mut resources = serde_json::Map::new();
        resources.insert(
            "Cluster".to_string(),
            json!({ "Type": "AWS::RDS::DBCluster", "Properties": properties }),
        );
        if let Some(class) = cluster.member_class {
            resources.insert(
                "Member".to_string(),
                json!({
                    "Type": "AWS::RDS::DBInstance",
                    "Properties": {
                        "DBInstanceIdentifier": format!("{identifier}-m1"),
                        "DBClusterIdentifier": { "Ref": "Cluster" },
                        "Engine": "aurora-postgresql",
                        "DBInstanceClass": class,
                    },
                }),
            );
        }
        let template = json!({
            "AWSTemplateFormatVersion": "2010-09-09",
            "Description": "a DB cluster whose connection endpoints the stack publishes",
            "Resources": Value::Object(resources),
            "Outputs": {
                "EndpointAddress": { "Value": { "Fn::GetAtt": ["Cluster", "Endpoint.Address"] } },
                "EndpointPort": { "Value": { "Fn::GetAtt": ["Cluster", "Endpoint.Port"] } },
                "ReaderAddress": {
                    "Value": { "Fn::GetAtt": ["Cluster", "ReadEndpoint.Address"] },
                },
            },
        })
        .to_string();

        let (settled, answered) = deploy(&router, cluster.stack, &template).await;
        assert_eq!(
            settled,
            CREATE_COMPLETE,
            "case {case:?}: expected the stack to settle in {CREATE_COMPLETE}, got {settled:?} \
             with resource failures {:?}",
            failure_reasons(&router, cluster.stack).await
        );

        // The coordinates a client builds out of the outputs, and nothing else.
        let published = |key: &str| {
            output(&answered, key)
                .unwrap_or_else(|| panic!("case {case:?}: expected the stack to publish {key}"))
        };
        let reported_port = published("EndpointPort");
        assert_eq!(
            reported_port, cluster.published_port,
            "case {case:?}: expected the port the cluster's engine is listening on to be \
             {:?}, got {reported_port:?}",
            cluster.published_port
        );
        let port: u16 = reported_port.parse().unwrap_or_else(|_| {
            panic!("case {case:?}: expected a port a client can dial, got {reported_port:?}")
        });
        let writer = published("EndpointAddress");
        let reader = published("ReaderAddress");
        let (writer_host, _) = dialable_pair(&writer, port);
        let (reader_host, _) = dialable_pair(&reader, port);
        assert_own_host(case, "writer", &writer_host);
        assert_own_host(case, "reader", &reader_host);
        assert_eq!(
            writer_host, reader_host,
            "case {case:?}: both paths are answered on one interface, so the reader's host is \
             the writer's, got {writer:?} and {reader:?}"
        );

        // And the published pairs really are dialable by a client holding only these outputs:
        // the write path takes the row, and the read path of the same cluster reads it back.
        let table = cluster.table;
        let mut writing = Session::open(case, &writer, port, CLUSTER_DATABASE).await;
        let create = format!("CREATE TABLE {table} (id integer PRIMARY KEY, note varchar(64))");
        writing.served(case, &create).await;
        let insert = format!("INSERT INTO {table} (id, note) VALUES (1, '{ROW}')");
        writing.served(case, &insert).await;
        let mut reading = Session::open(case, &reader, port, CLUSTER_DATABASE).await;
        let rows = reading
            .served(case, &format!("SELECT note FROM {table} WHERE id = 1"))
            .await;
        let read = rows
            .first()
            .and_then(|row| row.first())
            .and_then(Option::as_deref);
        assert_eq!(
            read,
            Some(ROW),
            "case {case:?}: expected the reader endpoint to read the row the writer endpoint \
             wrote, got {rows:?}"
        );
    }
}

/// Rule: a declared `AssociatedRoles` entry the owning service will not associate is the DB
/// instance's own failure, reported in that service's words — here a role ARN of the modelled
/// form that IAM holds nothing under, which Amazon RDS cannot act under for any feature.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cfn_db_instance_fails_on_a_role_iam_does_not_hold() {
    const STACK: &str = "xsvc-rds-roles-absent";
    const DB_INSTANCE: &str = "DbInstance";
    let router = build_router();
    let identifier = format!("{STACK}-db");
    let template = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Description": "a DB instance declaring a role that does not exist",
        "Resources": {
            DB_INSTANCE: {
                "Type": "AWS::RDS::DBInstance",
                "Properties": {
                    "DBInstanceIdentifier": identifier,
                    "Engine": "postgres",
                    "DBInstanceClass": INSTANCE_CLASS,
                    "AllocatedStorage": ALLOCATED_STORAGE,
                    "MasterUsername": MASTER_USER,
                    "MasterUserPassword": MASTER_PASSWORD,
                    "AssociatedRoles": [{
                        "RoleArn": format!("arn:aws:iam::000000000000:role/{STACK}-nowhere"),
                        "FeatureName": "s3Import",
                    }],
                },
            },
        },
    })
    .to_string();

    let (settled, _) = deploy(&router, STACK, &template).await;
    assert_eq!(
        settled,
        ROLLBACK_COMPLETE,
        "expected the stack to settle in {ROLLBACK_COMPLETE}, got {settled:?} with resource \
         failures {:?}",
        failure_reasons(&router, STACK).await
    );

    let (_, events) = cloudformation(&router, "DescribeStackEvents", &[("StackName", STACK)]).await;
    let reason = blocks_of(&events, "member")
        .into_iter()
        .find(|member| {
            element(member, "LogicalResourceId") == DB_INSTANCE
                && element(member, "ResourceStatus") == RESOURCE_CREATE_FAILED
        })
        .map(|member| element(member, "ResourceStatusReason"))
        .unwrap_or_else(|| {
            panic!("expected a {RESOURCE_CREATE_FAILED} event for {DB_INSTANCE}, got {events}")
        });
    assert!(
        reason.contains(ROLE_NOT_TRUSTED),
        "expected the DB instance's reason to carry {ROLE_NOT_TRUSTED:?}, got {reason:?}"
    );

    // And the rollback took the instance away again, so the stack publishes no database
    // carrying a half-made association.
    let (status, body) = rds(
        &router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", &identifier)],
    )
    .await;
    assert_eq!(
        status, 404,
        "expected Amazon RDS to hold no instance {identifier:?} after the rollback, got {status} \
         with {body}"
    );
}
