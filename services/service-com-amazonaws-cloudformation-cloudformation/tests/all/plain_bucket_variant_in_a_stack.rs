// SPDX-License-Identifier: CC0-1.0

//! A stack that declares the PLAIN `AWS::S3::Bucket` — alone, or beside the bucket variants
//! two other services own — really creates it.
//!
//! RULE under test: **CloudFormation provisions every resource a template declares through the
//! API of the service that OWNS its type, and a declaration carrying no `Properties` member at
//! all is the minimal legal form of one whose properties are all optional — CloudFormation
//! mints the physical name such a resource is created under — so the stack settles
//! `CREATE_COMPLETE` with a `CREATE_COMPLETE` row for every resource it declares, whatever
//! resources of OTHER services stand beside it, and only a name the owning service REFUSES
//! fails the resource and rolls the stack back.**
//!
//! For an `AWS::S3::Bucket` that means: the minted name is one Amazon S3 holds a bucket under
//! (`service_common::s3_bucket_name::is_well_formed`, which is the published general purpose
//! bucket naming rules this workspace reads once), in CloudFormation's documented
//! `<stack name>-<logical id>-<unique id>` form wherever that bound leaves room for all three
//! segments; `Ref` returns that bucket name; Amazon S3 itself answers for the bucket; and
//! `ListStacks` under the `CREATE_COMPLETE`/`UPDATE_COMPLETE` filter reports the stack, so a
//! per-variant breakdown of an estate counts it.
//!
//! The rows differ along what the rule generalises over: the FORM the declaration takes (no
//! `Properties` member, an empty one, a stated `BucketName`), the Region the stack deploys in,
//! how long the stack name is — so the minted name is carried whole in one row and fitted to
//! the published bound in another — whether the template declares the vector-bucket and
//! table-bucket variants beside the plain bucket, and, as the negative, a stated name Amazon S3
//! refuses, which is the one row that rolls back.
//!
//! Amazon S3 Vectors is mounted by THIS suite's own router beside the services the shared
//! harness mounts, the shape `ci_estate_stack_deployment.rs` uses: `rolled_back_resource_records`
//! pins what a stack does when that owning service is NOT there, so the shared harness
//! deliberately leaves it out. Nothing here sleeps for a stack: every wait polls the reporting
//! operation until the status it waits for appears.
//!
//! What this adds to the suites beside it: `ci_estate_stack_deployment.rs` deploys a bucket
//! declared without `Properties` as ONE resource of a CI estate, and
//! `bucket_created_in_the_stacks_own_region.rs` deploys a NAMED bucket per Region. Neither reads
//! the MINTED name against Amazon S3's published bound (the row whose stack name leaves no room
//! for both segments), nor the three bucket variants of three services in ONE template — with
//! each published handle driving the service that owns it, including an S3 Tables operation
//! keyed by the table bucket ARN beyond the one read — nor `ListStacks` under the live filter,
//! which is the read a per-variant count of an estate makes, nor the rolled-back negative beside
//! them.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call_in, member, reported_failures, router_with_engine, settled_stack, xml_text, xml_texts,
    AMBIENT_ACCESS_KEY_ID,
};
use crate::s3tables_table_bucket_physical_id::{encoded, s3tables_get};
use crate::stack_lifecycle::{output_value, ACCOUNT_ID};
use crate::stack_resource_provisioning::s3_in;
use crate::stack_resources::wire_resources;
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical ids the templates here declare their resources under.
const PLAIN: &str = "Data";
const VECTORS: &str = "Vectors";
const TABLES: &str = "Tables";

/// The output every template publishes the plain bucket's `Ref` through.
const REF_OUTPUT: &str = "BucketName";

/// The resource types the three bucket variants are declared as.
const BUCKET: &str = "AWS::S3::Bucket";
const VECTOR_BUCKET: &str = "AWS::S3Vectors::VectorBucket";
const TABLE_BUCKET: &str = "AWS::S3Tables::TableBucket";

/// How many characters the unique segment of a minted name carries
/// (`state::template::naming_rules::GENERATED_NAME_DIGEST_CHARS`), which is what decides
/// whether `<stack name>-<logical id>-<unique id>` still fits inside Amazon S3's published
/// 63-character bound.
const MINTED_UNIQUE_CHARS: usize = 12;

/// The FORM a row's `AWS::S3::Bucket` declaration takes.
#[derive(Debug, Clone, Copy)]
enum Declaration {
    /// `{"Type": "AWS::S3::Bucket"}` — no `Properties` member at all, the minimal legal form
    /// of a declaration whose properties are every one optional.
    NoProperties,
    /// The member, stated empty.
    EmptyProperties,
    /// A `BucketName` the template itself states.
    Named(&'static str),
}

/// What the stack must settle on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// Everything the template declared was created.
    Created,
    /// The bucket's own create was refused, so the stack unwound.
    RolledBack,
}

/// One row: a template, the Region it deploys in, and what the rule says must come of it.
struct Row {
    case: &'static str,
    region: &'static str,
    stack: &'static str,
    declaration: Declaration,
    /// Whether the template declares the vector bucket and the table bucket beside the plain
    /// one — resources of two OTHER services, which the rollback of a failed bucket would take
    /// away again.
    variants: bool,
    outcome: Outcome,
}

const ROWS: &[Row] = &[
    Row {
        case: "a bucket declared with no Properties member at all",
        region: "us-east-1",
        stack: "cfn-plain-bucket-minimal",
        declaration: Declaration::NoProperties,
        variants: false,
        outcome: Outcome::Created,
    },
    Row {
        case: "a bucket declared with an empty Properties member, outside the default Region",
        region: "us-west-2",
        stack: "cfn-plain-bucket-empty-properties",
        declaration: Declaration::EmptyProperties,
        variants: false,
        outcome: Outcome::Created,
    },
    Row {
        case: "a bucket whose name the template states",
        region: "eu-central-1",
        stack: "cfn-plain-bucket-named",
        declaration: Declaration::Named("cfn-plain-bucket-stated-name"),
        variants: false,
        outcome: Outcome::Created,
    },
    Row {
        case: "an unnamed bucket beside the vector-bucket and table-bucket variants",
        region: "us-east-1",
        stack: "cfn-bucket-variants",
        declaration: Declaration::NoProperties,
        variants: true,
        outcome: Outcome::Created,
    },
    Row {
        case: "a stack name too long for the minted name to carry both segments whole",
        region: "ap-southeast-2",
        stack: "cfn-plain-bucket-whose-stack-name-leaves-no-room-for-the-segments",
        declaration: Declaration::NoProperties,
        variants: false,
        outcome: Outcome::Created,
    },
    Row {
        case: "a stated bucket name Amazon S3 refuses",
        region: "us-east-1",
        stack: "cfn-plain-bucket-refused-name",
        declaration: Declaration::Named("Not_A_Valid_Bucket_Name"),
        variants: false,
        outcome: Outcome::RolledBack,
    },
];

/// The harness's own services plus Amazon S3 Vectors, all on ONE engine the way
/// `core/router/src/lib.rs` mounts them: a vector bucket a template declares is really created
/// there.
fn estate_router() -> MultiServiceRouter {
    let (mut router, engine) = router_with_engine();
    router
        .register_service(service_com_amazonaws_s3vectors_s3vectors::EmulatedService::new(engine));
    router
}

/// The vector bucket a row declares beside the plain bucket.
fn vector_bucket_name(stack: &str) -> String {
    format!("{stack}-vec")
}

/// The table bucket a row declares beside the plain bucket.
fn table_bucket_name(stack: &str) -> String {
    format!("{stack}-tab")
}

/// A vector bucket's ARN, the handle `AWS::S3Vectors::VectorBucket`'s `Ref` publishes: a total
/// function of the Region, the account and the name, so a case that knows what the template
/// declared knows the handle without reading it out of the answer being checked.
fn vector_bucket_arn(region: &str, name: &str) -> String {
    format!("arn:aws:s3vectors:{region}:{ACCOUNT_ID}:bucket/{name}")
}

/// A table bucket's ARN, the handle `AWS::S3Tables::TableBucket`'s `Ref` publishes.
fn table_bucket_arn(region: &str, name: &str) -> String {
    format!("arn:aws:s3tables:{region}:{ACCOUNT_ID}:bucket/{name}")
}

/// The template one row deploys: the plain bucket in the form the row declares it, the two
/// other variants where the row asks for them, and one output per declared resource.
fn template_of(row: &Row) -> String {
    let mut resources = Map::new();
    let mut outputs = Map::new();
    let plain = match row.declaration {
        Declaration::NoProperties => json!({"Type": BUCKET, "DeletionPolicy": "Delete"}),
        Declaration::EmptyProperties => {
            json!({"Type": BUCKET, "DeletionPolicy": "Delete", "Properties": {}})
        }
        Declaration::Named(name) => json!({
            "Type": BUCKET,
            "DeletionPolicy": "Delete",
            "Properties": {"BucketName": name},
        }),
    };
    resources.insert(PLAIN.to_string(), plain);
    outputs.insert(REF_OUTPUT.to_string(), json!({"Value": {"Ref": PLAIN}}));
    if row.variants {
        resources.insert(
            VECTORS.to_string(),
            json!({
                "Type": VECTOR_BUCKET,
                "Properties": {"VectorBucketName": vector_bucket_name(row.stack)},
            }),
        );
        resources.insert(
            TABLES.to_string(),
            json!({
                "Type": TABLE_BUCKET,
                "Properties": {"TableBucketName": table_bucket_name(row.stack)},
            }),
        );
        outputs.insert("VectorBucket".to_string(), json!({"Value": {"Ref": VECTORS}}));
        outputs.insert("TableBucket".to_string(), json!({"Value": {"Ref": TABLES}}));
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// The `(ResourceStatus, PhysicalResourceId)` the stack reports for each of its resources,
/// keyed by logical id.
async fn reported_resources(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String, String)> {
    let (code, body) = call_in(
        router,
        region,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResources must answer 200, got {code} {body}"
    );
    wire_resources(&body)
        .into_iter()
        .map(|resource| {
            (
                resource.logical_id.unwrap_or_default(),
                resource.status.unwrap_or_default(),
                resource.physical_id.unwrap_or_default(),
            )
        })
        .collect()
}

/// One resource's row out of [`reported_resources`].
fn row_for<'a>(
    case: &str,
    reported: &'a [(String, String, String)],
    logical_id: &str,
) -> &'a (String, String, String) {
    reported
        .iter()
        .find(|(id, _, _)| id == logical_id)
        .unwrap_or_else(|| {
            panic!("case {case:?}: no row for {logical_id:?}, the stack reported {reported:?}")
        })
}

/// Whether `ListStacks` under the filter a client counting live stacks uses reports `stack`.
async fn listed_as_live(router: &MultiServiceRouter, region: &str, stack: &str) -> bool {
    let (code, body) = call_in(
        router,
        region,
        "ListStacks",
        &[
            member("StackStatusFilter.member.1", status::CREATE_COMPLETE),
            member("StackStatusFilter.member.2", status::UPDATE_COMPLETE),
        ],
    )
    .await;
    assert_eq!(code, 200, "ListStacks must answer 200, got {code} {body}");
    xml_texts(&body, "StackName").iter().any(|name| name == stack)
}

/// `s3vectors GetVectorBucket` by the ARN the stack published, as the status and body that
/// service answered — the read that says the handle resolves to a bucket it really holds.
async fn get_vector_bucket(router: &MultiServiceRouter, region: &str, arn: &str) -> (u16, String) {
    let host = format!("s3vectors.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/GetVectorBucket"))
        .header("host", host.clone())
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/s3vectors/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(
            json!({"vectorBucketArn": arn}).to_string(),
        ))
        .expect("a well-formed Amazon S3 Vectors request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// One request on Amazon S3 Tables' own `restJson1` wire — the method and URI its operation's
/// `@http` trait binds — as the status and body that service answered.
///
/// `s3tables_table_bucket_physical_id::s3tables_get` is the GET-only caller this target already
/// has; the namespace create below is a `PUT`, so this one carries the method and the body.
async fn s3tables_request(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
    body: &Value,
) -> (u16, String) {
    let host = format!("s3tables.{region}.amazonaws.com");
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host.clone())
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/s3tables/\
                 aws4_request, SignedHeaders=host, Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed Amazon S3 Tables request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, answered)
}

#[tokio::test]
async fn a_stack_declaring_the_plain_bucket_variant_creates_it() {
    let router = estate_router();

    for row in ROWS {
        let Row {
            case,
            region,
            stack,
            declaration,
            variants,
            outcome,
        } = row;
        let template = template_of(row);

        let (code, body) = call_in(
            &router,
            region,
            "CreateStack",
            &[member("StackName", stack), member("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );

        let described = settled_stack(case, &router, region, stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();
        let expected = match outcome {
            Outcome::Created => status::CREATE_COMPLETE,
            Outcome::RolledBack => status::ROLLBACK_COMPLETE,
        };
        if settled != expected {
            let failures = reported_failures(&router, region, stack).await;
            panic!(
                "case {case:?}: the stack must settle {expected}, got {settled:?}; the stack \
                 recorded {failures:?}"
            );
        }

        if *outcome == Outcome::RolledBack {
            // The one row the owning service refuses: the bucket's own create FAILED, with the
            // sentence Amazon S3 publishes for a name it holds no bucket under, and nothing
            // exists under the name the template asked for. What the create recorded is on the
            // stack's EVENTS: the rollback took the resource record itself away again.
            let failures = reported_failures(&router, region, stack).await;
            assert!(
                failures.iter().any(|(logical_id, reported, reason)| {
                    logical_id == PLAIN
                        && reported == resource_status::CREATE_FAILED
                        && reason.contains(
                            service_com_amazonaws_s3_amazons3::state::INVALID_BUCKET_NAME_MESSAGE,
                        )
                }),
                "case {case:?}: the bucket must be reported {} with what Amazon S3 answered, got \
                 {failures:?}",
                resource_status::CREATE_FAILED
            );
            let Declaration::Named(refused) = declaration else {
                panic!("case {case:?}: the refused row states the name it is refused for");
            };
            // ...and Amazon S3 holds no bucket for the stack: the refused name is not among the
            // buckets it reports, and neither is one minted from the stack's own name. Read
            // through `ListBuckets`, which reports the buckets that EXIST — a `HeadBucket` of
            // the refused name would be answered by the name rule rather than by the store.
            let listed = s3_in(&router, region, AMBIENT_ACCESS_KEY_ID, "GET", "/", &[]).await;
            assert_eq!(
                listed.status, 200,
                "case {case:?}: ListBuckets must answer 200, got {} {}",
                listed.status, listed.body
            );
            let names = xml_texts(&listed.body, "Name");
            let minted_prefix = format!("{}-", stack.to_ascii_lowercase());
            assert!(
                !names.iter().any(|name| name == refused
                    || name.starts_with(&minted_prefix)),
                "case {case:?}: Amazon S3 must hold no bucket of the rolled-back stack, it \
                 reports {names:?}"
            );
            assert!(
                !listed_as_live(&router, region, stack).await,
                "case {case:?}: a rolled-back stack must not be listed as live"
            );
            continue;
        }

        let reported = reported_resources(case, &router, region, stack).await;
        let (_, _, plain_id) = row_for(case, &reported, PLAIN);

        // Every resource the template declared came up.
        for (logical_id, reported_status, _) in &reported {
            assert_eq!(
                reported_status, resource_status::CREATE_COMPLETE,
                "case {case:?}: {logical_id} must be {}, got {reported_status:?}",
                resource_status::CREATE_COMPLETE
            );
        }

        // The bucket's physical id is the NAME — "Ref returns the bucket name" — which is the
        // one the template stated, or the one CloudFormation minted for a declaration that
        // stated none.
        match declaration {
            Declaration::Named(name) => assert_eq!(
                plain_id, name,
                "case {case:?}: the bucket must be created under the stated name, got \
                 {plain_id:?}"
            ),
            Declaration::NoProperties | Declaration::EmptyProperties => {
                assert!(
                    ::service_common::s3_bucket_name::is_well_formed(plain_id),
                    "case {case:?}: the minted name must be one Amazon S3 holds a bucket under, \
                     got {plain_id:?}"
                );
                // `<stack name>-<logical id>-<unique id>`, wherever the published bound leaves
                // room for all three segments; where it does not, the fitted name keeps the
                // unique segment and is held to the bound alone.
                let whole = format!(
                    "{}-{}-",
                    stack.to_ascii_lowercase(),
                    PLAIN.to_ascii_lowercase()
                );
                if whole.len() + MINTED_UNIQUE_CHARS
                    <= ::service_common::s3_bucket_name::MAX_BUCKET_NAME_CHARS
                {
                    assert!(
                        plain_id.starts_with(&whole),
                        "case {case:?}: the minted name must open with {whole:?}, got {plain_id:?}"
                    );
                }
            }
        }
        assert_eq!(
            output_value(&described, REF_OUTPUT).as_deref(),
            Some(plain_id.as_str()),
            "case {case:?}: the Ref output must be the bucket the stack created, got {:?}",
            output_value(&described, REF_OUTPUT)
        );

        // ...and Amazon S3 itself holds that bucket, at the Region the stack deployed in.
        let held = s3_in(
            &router,
            region,
            AMBIENT_ACCESS_KEY_ID,
            "HEAD",
            &format!("/{plain_id}"),
            &[],
        )
        .await;
        assert_eq!(
            held.status, 200,
            "case {case:?}: Amazon S3 must hold {plain_id} at the {region} endpoint, got {} {}",
            held.status, held.body
        );

        // A live stack is what a per-variant count of an estate reads.
        assert!(
            listed_as_live(&router, region, stack).await,
            "case {case:?}: ListStacks must report the created stack under the live filter"
        );

        if !variants {
            continue;
        }
        // The two variants the OTHER services own stand beside it: each is tracked by the ARN
        // its type publishes, and the service that owns it answers for that ARN — which a
        // rollback caused by the plain bucket would have taken away again.
        let vector_arn = vector_bucket_arn(region, &vector_bucket_name(stack));
        let (_, vector_status, vector_id) = row_for(case, &reported, VECTORS);
        assert_eq!(
            vector_id, &vector_arn,
            "case {case:?}: the vector bucket must be tracked by {vector_arn}, got {vector_id:?} \
             ({vector_status})"
        );
        let (code, answered) = get_vector_bucket(&router, region, &vector_arn).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetVectorBucket({vector_arn}) must answer 200, got {code} {answered}"
        );

        let table_arn = table_bucket_arn(region, &table_bucket_name(stack));
        let (_, table_status, table_id) = row_for(case, &reported, TABLES);
        assert_eq!(
            table_id, &table_arn,
            "case {case:?}: the table bucket must be tracked by {table_arn}, got {table_id:?} \
             ({table_status})"
        );
        let (code, answered) =
            s3tables_get(&router, &format!("/buckets/{}", encoded(&table_arn))).await;
        assert_eq!(
            code, 200,
            "case {case:?}: GetTableBucket({table_arn}) must answer 200, got {code} {answered}"
        );
        // ...and the handle is accepted wherever that service KEYS an operation by it, not only
        // by the one read: a namespace created under the published ARN
        // (`PUT /namespaces/{tableBucketARN}`) is reported by the listing addressed with the same
        // value (`GET /namespaces/{tableBucketARN}`). The name is in the set that service's own
        // namespace rules admit (lowercase letters, digits and the underscore).
        let namespace = "stack_handle_namespace";
        let (code, answered) = s3tables_request(
            &router,
            region,
            "PUT",
            &format!("/namespaces/{}", encoded(&table_arn)),
            &json!({"namespace": [namespace]}),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateNamespace on {table_arn} must answer 200, got {code} {answered}"
        );
        let (code, listed) = s3tables_request(
            &router,
            region,
            "GET",
            &format!("/namespaces/{}", encoded(&table_arn)),
            &Value::Null,
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: ListNamespaces on {table_arn} must answer 200, got {code} {listed}"
        );
        assert!(
            listed.contains(namespace),
            "case {case:?}: the listing addressed by the published handle must report \
             {namespace:?}, got {listed}"
        );
    }
}
