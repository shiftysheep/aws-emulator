// SPDX-License-Identifier: CC0-1.0

//! A vector bucket a CloudFormation stack provisioned is ENUMERABLE in Amazon S3 Vectors, not
//! merely readable by the identifier the stack published.
//!
//! The rule under test: **a resource a stack reports as created exists in the state of the
//! service that owns it, so every read path that service publishes for that kind of resource
//! reports it — its LISTING enumerates it exactly once, carrying the same identifying members
//! the by-identifier read reports (the provisioned name, the ARN that name mints, and the
//! creation time it was minted with), and the same listing narrowed by `prefix` or cut into
//! pages by `maxResults` reports exactly that set.** Two crates have to agree for that to hold
//! (CloudFormation makes the create call, S3 Vectors serves it and the listing), so the suite
//! lives here rather than in either crate; it is the enumeration half of the rule
//! `cloudformation_provisions_s3vectors_resources.rs` pins about the by-identifier read, and it
//! reuses that suite's router and wire callers so both drive the SAME emulator.
//!
//! The rows differ along what the rule generalises over: how MANY vector buckets one stack
//! declares, whether each is NAMED or left for CloudFormation to generate a name, and the form
//! and LENGTH of the declared name — the three-character minimum, a dotted name, and the
//! sixty-three-character maximum of the name form that service publishes for a vector bucket
//! (`[a-z0-9][a-z0-9-.]{1,61}[a-z0-9]` with `@length(min: 3, max: 63)`, from `VectorBucketName`
//! and the pattern on `VectorBucketArn` in its Smithy model).
//!
//! Every expected value is computed here from what the row declares, except the GENERATED name
//! of a declaration that names nothing, which is CloudFormation's to compute: what is checked
//! about it is that the listing reports the name the stack's own handle carries. The creation
//! time is a per-run value, so what is checked is its TYPE and that both read paths report the
//! same instant for one bucket, never a particular instant.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

// The XML element readers this crate writes ONCE (`tests/all/query_wire.rs`): "Nothing new
// should write another one — call this module."
use super::query_wire::{opt_element, physical_ids_of};
// The two-service router and the two wire callers the provisioning suite for these types
// already writes, so both suites drive the SAME emulator through the same calls.
use super::cloudformation_provisions_s3vectors_resources::{build_router, cloudformation, s3vectors};

/// The Region these rows deploy in, which is the Region their vector buckets are created in
/// and the one their ARNs carry.
const REGION: &str = "us-east-1";

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a poll waits for a stack to reach a terminal status. The create's clock-owed span
/// falls due shortly after the call that opened it; this bound is generous enough that a loaded
/// machine does not read a status that is merely not due yet.
const TERMINAL_WAIT: Duration = Duration::from_secs(30);

/// How often that poll asks, which is how a client watches a stack.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The statuses a `CreateStack` can SETTLE at, as `StackStatus` spells them.
const TERMINAL_STATUSES: &[&str] = &[
    "CREATE_COMPLETE",
    "CREATE_FAILED",
    "ROLLBACK_COMPLETE",
    "ROLLBACK_FAILED",
];

/// How many pages of a listing this suite drains before it gives up on it. These rows deploy a
/// handful of vector buckets, so the bound is only there so a token the service failed to retire
/// cannot loop forever.
const MAX_LISTING_PAGES: usize = 64;

/// A prefix no bucket any row deploys begins with, used to check that `prefix` really narrows
/// the walk rather than being ignored.
const UNUSED_PREFIX: &str = "zzz-no-such-vector-bucket";

/// One row of the table: the vector buckets one stack declares, each by its logical id and the
/// name the template gives it — or `None` for a declaration that names none, whose bucket
/// carries the name CloudFormation generated.
struct Row {
    case: &'static str,
    declared: Vec<(&'static str, Option<String>)>,
}

impl Row {
    /// The template this row deploys: one `AWS::S3Vectors::VectorBucket` per declaration, with
    /// `VectorBucketName` only where the row names one.
    fn template(&self) -> String {
        let mut resources = Map::new();
        for (logical_id, name) in &self.declared {
            let mut resource = json!({ "Type": "AWS::S3Vectors::VectorBucket" });
            if let Some(name) = name {
                resource["Properties"] = json!({ "VectorBucketName": name });
            }
            resources.insert((*logical_id).to_string(), resource);
        }
        json!({ "Resources": resources }).to_string()
    }
}

/// A name of exactly `length` characters inside the form S3 Vectors publishes for a vector
/// bucket: an opening alphanumeric, a filled middle of lowercase letters, and a closing
/// alphanumeric — so a row can state the published MAXIMUM without writing out 63 characters.
fn name_of_length(length: usize) -> String {
    let mut name = String::with_capacity(length);
    name.push('c');
    while name.len() + 1 < length {
        let next = (b'a' + (name.len() % 26) as u8) as char;
        name.push(next);
    }
    name.push('9');
    name
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one named vector bucket",
            declared: vec![("Vectors", Some("cfn-listed-probe".to_string()))],
        },
        Row {
            case: "two vector buckets in one stack, one of them dotted",
            declared: vec![
                ("VectorsOne", Some("cfn-listed-duo-one".to_string())),
                ("VectorsTwo", Some("cfn.listed.duo.two".to_string())),
            ],
        },
        Row {
            case: "a vector bucket the template does not name",
            declared: vec![("Vectors", None)],
        },
        Row {
            case: "a named bucket at the published minimum length beside a generated one",
            declared: vec![
                ("Shortest", Some(name_of_length(3))),
                ("Generated", None),
            ],
        },
        Row {
            case: "a named bucket at the published maximum length",
            declared: vec![("Longest", Some(name_of_length(63)))],
        },
    ]
}

/// A vector bucket's ARN in `region`: the total function of the Region, the account and the
/// name that the pattern on `VectorBucketArn` publishes
/// (`^arn:aws[-a-z0-9]*:s3vectors:[a-z0-9-]+:[0-9]{12}:bucket/[a-z0-9][a-z0-9-.]{1,61}[a-z0-9]$`).
fn bucket_arn(region: &str, name: &str) -> String {
    format!("arn:aws:s3vectors:{region}:{ACCOUNT}:bucket/{name}")
}

/// The bucket NAME a vector-bucket ARN carries.
fn name_in(arn: &str) -> String {
    arn.rsplit_once("bucket/")
        .map(|(_, name)| name.to_string())
        .unwrap_or_default()
}

/// Poll `DescribeStacks` until the stack SETTLES, and answer the terminal status it settled at
/// beside the answer it was read from — which is how a client waits for a stack.
async fn settled_status(
    router: &MultiServiceRouter,
    case: &str,
    stack_name: &str,
) -> (String, String) {
    let deadline = Instant::now() + TERMINAL_WAIT;
    loop {
        let (status, described) =
            cloudformation(router, REGION, "DescribeStacks", &[("StackName", stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks on {stack_name:?}, got {status} \
             with body {described}"
        );
        let reached = opt_element(&described, "StackStatus").unwrap_or_default();
        if TERMINAL_STATUSES.contains(&reached.as_str()) {
            return (reached, described);
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack_name:?} to settle at a terminal status within \
             {TERMINAL_WAIT:?}, it is still {reached:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every `vectorBuckets` member `ListVectorBuckets` reports for one request, drained through
/// `nextToken` so a bucket is never missed because it fell on a later page — in the order the
/// pages reported them, so a duplicate is visible.
async fn listed_buckets(
    router: &MultiServiceRouter,
    case: &str,
    prefix: Option<&str>,
    max_results: Option<i64>,
) -> Vec<Value> {
    let mut listed = Vec::new();
    let mut next_token: Option<String> = None;
    for _ in 0..MAX_LISTING_PAGES {
        let mut request = Map::new();
        if let Some(prefix) = prefix {
            request.insert("prefix".to_string(), json!(prefix));
        }
        if let Some(max_results) = max_results {
            request.insert("maxResults".to_string(), json!(max_results));
        }
        if let Some(token) = &next_token {
            request.insert("nextToken".to_string(), json!(token));
        }
        let (status, answered) = s3vectors(
            router,
            REGION,
            "ListVectorBuckets",
            &Value::Object(request),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListVectorBuckets (prefix {prefix:?}, \
             maxResults {max_results:?}), got {status} with body {answered}"
        );
        let page = answered
            .get("vectorBuckets")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the required vectorBuckets list, got {answered}"
                )
            });
        listed.extend(page.iter().cloned());
        next_token = answered
            .get("nextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if next_token.is_none() {
            return listed;
        }
    }
    panic!(
        "case {case:?}: ListVectorBuckets still offered a nextToken after {MAX_LISTING_PAGES} \
         pages, so the listing was not drained"
    );
}

/// The `vectorBucketName` of each listed member, in the order they were reported.
fn names_of(case: &str, listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|bucket| {
            bucket
                .get("vectorBucketName")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the required vectorBucketName on every listed \
                         bucket, got {bucket}"
                    )
                })
                .to_string()
        })
        .collect()
}

/// The creation time `GetVectorBucket` reports for one bucket, read by the ARN the stack
/// published.
async fn creation_time_of(router: &MultiServiceRouter, case: &str, arn: &str) -> f64 {
    let (status, answered) = s3vectors(
        router,
        REGION,
        "GetVectorBucket",
        &json!({ "vectorBucketArn": arn }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetVectorBucket on {arn:?}, got {status} with body \
         {answered}"
    );
    answered
        .get("vectorBucket")
        .and_then(|bucket| bucket.get("creationTime"))
        .and_then(Value::as_f64)
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a numeric creationTime from the read, got {answered}")
        })
}

/// Every row: each vector bucket the stack provisioned is enumerated by `ListVectorBuckets`
/// exactly once, with the name the stack provisioned, that name's ARN and the same creation
/// time the by-identifier read reports; `prefix` narrows the walk to the buckets whose names
/// begin with it; and `maxResults` pages over exactly the same set.
#[tokio::test]
async fn a_stack_provisioned_vector_bucket_is_enumerable() {
    let router = build_router();
    // Every bucket deployed so far, so a prefix assertion knows the whole set a narrowed walk
    // must report rather than only this row's own.
    let mut deployed: BTreeMap<String, String> = BTreeMap::new();

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let stack_name = format!("s3vectors-listed-{index}");
        let template = row.template();

        let (status, body) = cloudformation(
            &router,
            REGION,
            "CreateStack",
            &[("StackName", &stack_name), ("TemplateBody", &template)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {body}"
        );
        let (reached, described) = settled_status(&router, case, &stack_name).await;
        assert_eq!(
            reached, "CREATE_COMPLETE",
            "case {case:?}: expected the stack to reach CREATE_COMPLETE, got {reached:?} in \
             {described}"
        );

        // The handles the stack published, which are the vector-bucket ARNs this type's `Ref`
        // returns — and so the names it provisioned.
        let (status, resources) = cloudformation(
            &router,
            REGION,
            "DescribeStackResources",
            &[("StackName", &stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with body \
             {resources}"
        );
        let reported = physical_ids_of(&resources);
        let mut provisioned: Vec<(String, String)> = Vec::new();
        for (logical_id, declared) in &row.declared {
            let physical_id = reported.get(*logical_id).unwrap_or_else(|| {
                panic!("case {case:?}: no physical id for {logical_id:?} in {resources}")
            });
            let name = match declared {
                Some(declared) => declared.clone(),
                None => name_in(physical_id),
            };
            let arn = bucket_arn(REGION, &name);
            assert_eq!(
                physical_id, &arn,
                "case {case:?}: expected the stack to publish the vector bucket ARN {arn:?} for \
                 {logical_id:?}, got {physical_id:?}"
            );
            provisioned.push((name, arn));
        }
        deployed.extend(provisioned.iter().cloned());

        // Every provisioned bucket is enumerated, ONCE, with the members the summary requires.
        let listed = listed_buckets(&router, case, None, None).await;
        let names = names_of(case, &listed);
        for (name, arn) in &provisioned {
            let occurrences = names.iter().filter(|listed| *listed == name).count();
            assert_eq!(
                occurrences, 1,
                "case {case:?}: expected the listing to report {name:?} exactly once, it reports \
                 it {occurrences} time(s) in {names:?}"
            );
            let summary = listed
                .iter()
                .find(|bucket| {
                    bucket.get("vectorBucketName").and_then(Value::as_str) == Some(name.as_str())
                })
                .expect("the member just counted");
            assert_eq!(
                summary.get("vectorBucketArn").and_then(Value::as_str),
                Some(arn.as_str()),
                "case {case:?}: expected the listed {name:?} to carry the ARN {arn:?}, got \
                 {summary}"
            );
            // The creation time is a per-run value: what the rule fixes is that the summary
            // carries one of the modelled type and that it is the SAME instant the
            // by-identifier read reports for the same bucket.
            let listed_time = summary
                .get("creationTime")
                .and_then(Value::as_f64)
                .unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected a numeric creationTime on the listed {name:?}, \
                         got {summary}"
                    )
                });
            assert!(
                listed_time > 0.0,
                "case {case:?}: expected a creation time after the epoch for {name:?}, got \
                 {listed_time}"
            );
            let read_time = creation_time_of(&router, case, arn).await;
            assert_eq!(
                listed_time, read_time,
                "case {case:?}: expected the listing and the read to report one creation time for \
                 {name:?}, got {listed_time} and {read_time}"
            );
        }

        // `prefix` narrows the walk: asking for exactly one name reports that bucket alone, and
        // asking for a leading fragment reports every deployed bucket under it.
        for (name, _) in &provisioned {
            let narrowed = names_of(case, &listed_buckets(&router, case, Some(name), None).await);
            assert_eq!(
                narrowed,
                vec![name.clone()],
                "case {case:?}: expected the listing under the prefix {name:?} to be that bucket \
                 alone, got {narrowed:?}"
            );
            let fragment: String = name.chars().take(4).collect();
            let expected: BTreeSet<String> = deployed
                .keys()
                .filter(|held| held.starts_with(&fragment))
                .cloned()
                .collect();
            let under: BTreeSet<String> = names_of(
                case,
                &listed_buckets(&router, case, Some(&fragment), None).await,
            )
            .into_iter()
            .collect();
            assert_eq!(
                under, expected,
                "case {case:?}: expected the listing under the prefix {fragment:?} to be \
                 {expected:?}, got {under:?}"
            );
        }
        let absent = names_of(
            case,
            &listed_buckets(&router, case, Some(UNUSED_PREFIX), None).await,
        );
        assert!(
            absent.is_empty(),
            "case {case:?}: expected no vector bucket under the prefix {UNUSED_PREFIX:?}, got \
             {absent:?}"
        );

        // ...and a listing cut into single-bucket pages reports exactly the same set, so a
        // client that discovers buckets by paging sees every one the stacks provisioned.
        let paged: BTreeSet<String> =
            names_of(case, &listed_buckets(&router, case, None, Some(1)).await)
                .into_iter()
                .collect();
        let whole: BTreeSet<String> = names.into_iter().collect();
        assert_eq!(
            paged, whole,
            "case {case:?}: expected paging with maxResults=1 to report the same vector buckets \
             as one page, got {paged:?} against {whole:?}"
        );
        let all_deployed: BTreeSet<String> = deployed.keys().cloned().collect();
        assert!(
            whole.is_superset(&all_deployed),
            "case {case:?}: expected every vector bucket deployed so far to be enumerable, the \
             listing reports {whole:?} and the stacks provisioned {all_deployed:?}"
        );
    }
}
