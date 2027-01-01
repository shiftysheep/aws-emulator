// SPDX-License-Identifier: CC0-1.0

//! A `sagemaker` ARN named by `TagResources` or `UntagResources` is resolved — and written —
//! against AMAZON SAGEMAKER'S OWN state.
//!
//! THE RULE: this API tags resources that are not its own, so the tag set a batch write edits
//! is the OWNING service's own tag set for the named resource, and an ARN absent from
//! `FailedResourcesMap` really carries the submitted pairs. The other half of the same rule is
//! the error channel: `FailureInfo` carries "any valid error code returned by the Amazon Web
//! Services service that hosts the resource that the ARN key represents" beside "the HTTP
//! status code of the common error" and "the error message that accompanies the failure"
//! (`smithy_query(query="shape",shape="FailureInfo")`), so a well-formed ARN the hosting
//! service holds no resource for is an entry keyed by THAT ARN alone — carrying that service's
//! own status, code and sentence — while every other ARN of the same request is written and
//! the call still answers HTTP 200.
//!
//! For Amazon SageMaker the refusal is the one its own `AddTags`, `DeleteTags` and `ListTags`
//! answer an unresolvable `ResourceArn` with: HTTP 400 under the code `ValidationException`,
//! stating the not-found sentence of the resource FAMILY the ARN names. Each row of the absent
//! table below therefore carries its family's own template, and every one of them is also
//! compared against what SageMaker's own `ListTags` answers for the same ARN, so the two paths
//! cannot word one fact differently.
//!
//! The suite spans the taggable KINDS a `sagemaker` ARN can name — five live ones across four
//! not-found templates, plus the generic fallback — and both of this API's batch writes,
//! because the rule is about the ARN rather than about the call.
//!
//! The tagging wire and the `GetResources` readers are the sibling suite's
//! ([`crate::elb_tagged_resource_index`]), reused rather than copied.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_resourcegroupstaggingapi_resourcegroupstaggingapi_20170126::EmulatedService as TaggingService;
use service_com_amazonaws_sagemaker_sagemaker as owner_sagemaker;
use smithy_server_runtime::MultiServiceRouter;

use crate::elb_tagged_resource_index::{account, expected, page_arns, resources_for, tagging, REGION};

/// The `X-Amz-Target` prefix of the SageMaker service shape, as that model names it.
const SAGEMAKER_TARGET_PREFIX: &str = "SageMaker";

/// The SigV4 signing name Amazon SageMaker is routed on (`aws.auth#sigv4$name`).
const SAGEMAKER: &str = "sagemaker";

/// The tag every resource below is CREATED with, so a write through this API is shown to
/// merge into the set SageMaker already held rather than to replace it.
const BASELINE: (&str, &str) = ("sim2real", "tag-dispatch");

/// The first pair every batch below writes.
const WRITTEN: (&str, &str) = ("sim2real-stage", "shadow");

/// The second pair, so a removal is shown to drop ONE key and leave the others alone.
const SECOND: (&str, &str) = ("team", "ranking");

/// A router carrying this API and Amazon SageMaker over ONE engine — the arrangement
/// `core/router` builds — so the resources are created and read back through SageMaker's OWN
/// wire.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The tests exercise handler behaviour, not SigV4: the `Authorization` header below is
    // present because it is what routes a request to a signing name, not to be verified.
    router.set_request_authentication(false);
    router.register_service(TaggingService::new(Arc::clone(&engine)));
    router.register_service(owner_sagemaker::EmulatedService::new(engine));
    router
}

/// One Amazon SageMaker operation, over the `awsJson1_1` wire that model publishes.
async fn sm(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("{SAGEMAKER_TARGET_PREFIX}.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{SAGEMAKER}/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "SageMaker {operation} answered a body that is not JSON ({error}): {}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, parsed)
}

/// One Amazon SageMaker operation that must answer 200.
async fn sm_ok(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let (status, parsed) = sm(router, operation, body).await;
    assert_eq!(
        status, 200,
        "SageMaker {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Create one resource through SageMaker's own create and answer the ARN it reports in
/// `member`, so the value this API is asked to tag is the one a client holds.
async fn created(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    member: &str,
) -> String {
    let answered = sm_ok(router, operation, body).await;
    answered[member]
        .as_str()
        .unwrap_or_else(|| panic!("SageMaker {operation} reported no {member}: {answered}"))
        .to_string()
}

/// The tag map SageMaker's OWN `ListTags` reports for one ARN.
async fn sm_tags(router: &MultiServiceRouter, arn: &str) -> BTreeMap<String, String> {
    let listed = sm_ok(router, "ListTags", json!({ "ResourceArn": arn })).await;
    listed["Tags"]
        .as_array()
        .unwrap_or_else(|| panic!("a ListTags body with no Tags: {listed}"))
        .iter()
        .map(|tag| {
            (
                tag["Key"].as_str().expect("Tag.Key").to_string(),
                tag["Value"].as_str().expect("Tag.Value").to_string(),
            )
        })
        .collect()
}

/// What SageMaker's own `ListTags` answers for an ARN it holds no tag set for: the HTTP
/// status, the wire error code and the sentence — the three fields a `FailureInfo` carries.
async fn sm_tag_refusal(router: &MultiServiceRouter, arn: &str) -> (u16, String, String) {
    let (status, body) = sm(router, "ListTags", json!({ "ResourceArn": arn })).await;
    // The awsJson error envelope names the shape in `__type`, which may carry a namespace.
    let code = body["__type"]
        .as_str()
        .unwrap_or_else(|| panic!("a ListTags error body with no __type: {body}"))
        .rsplit('#')
        .next()
        .expect("a non-empty __type")
        .to_string();
    let message = body
        .get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a ListTags error body with no message: {body}"))
        .to_string();
    (status, code, message)
}

/// The five taggable SageMaker resource kinds this suite spans, each created through that
/// service's OWN create with [`BASELINE`], as `(case, ARN)`.
///
/// `suffix` keeps the names of one test's resources apart from another's.
async fn live_resources(router: &MultiServiceRouter, suffix: &str) -> Vec<(&'static str, String)> {
    let tags = json!([{ "Key": BASELINE.0, "Value": BASELINE.1 }]);
    let experiment_name = format!("experiment-{suffix}");
    vec![
        (
            "an experiment",
            created(
                router,
                "CreateExperiment",
                json!({ "ExperimentName": experiment_name, "Tags": tags }),
                "ExperimentArn",
            )
            .await,
        ),
        (
            "a trial of that experiment",
            created(
                router,
                "CreateTrial",
                json!({
                    "TrialName": format!("trial-{suffix}"),
                    "ExperimentName": experiment_name,
                    "Tags": tags,
                }),
                "TrialArn",
            )
            .await,
        ),
        (
            "a lineage context",
            created(
                router,
                "CreateContext",
                json!({
                    "ContextName": format!("context-{suffix}"),
                    "ContextType": "Sim2RealStage",
                    "Source": { "SourceUri": "https://sim2real.example.com/contexts/one" },
                    "Tags": tags,
                }),
                "ContextArn",
            )
            .await,
        ),
        (
            "a model package group",
            created(
                router,
                "CreateModelPackageGroup",
                json!({
                    "ModelPackageGroupName": format!("group-{suffix}"),
                    "Tags": tags,
                }),
                "ModelPackageGroupArn",
            )
            .await,
        ),
        (
            "a code repository",
            created(
                router,
                "CreateCodeRepository",
                json!({
                    "CodeRepositoryName": format!("repo-{suffix}"),
                    "GitConfig": { "RepositoryUrl": "https://sim2real.example.com/repo.git" },
                    "Tags": tags,
                }),
                "CodeRepositoryArn",
            )
            .await,
        ),
    ]
}

/// The `FailedResourcesMap` of a batch answer, as `ARN -> (StatusCode, ErrorCode,
/// ErrorMessage)`.
fn failures(body: &Value) -> BTreeMap<String, (i64, Option<String>, Option<String>)> {
    body["FailedResourcesMap"]
        .as_object()
        .unwrap_or_else(|| panic!("a batch body with no FailedResourcesMap: {body}"))
        .iter()
        .map(|(arn, failure)| {
            (
                arn.clone(),
                (
                    failure["StatusCode"].as_i64().unwrap_or_default(),
                    failure
                        .get("ErrorCode")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    failure
                        .get("ErrorMessage")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                ),
            )
        })
        .collect()
}

/// One batch write of this API that must answer HTTP 200, and the body it answered.
async fn batch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    arns: &[String],
    request: Value,
) -> Value {
    let mut request = request;
    request["ResourceARNList"] = json!(arns);
    let (status, body) = tagging(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: a per-resource failure is still HTTP 200 from {operation}, got {status} \
         with body {body}"
    );
    body
}

/// A `TagResources` batch writing `pairs`.
async fn tag_batch(
    router: &MultiServiceRouter,
    case: &str,
    arns: &[String],
    pairs: &[(&str, &str)],
) -> Value {
    let tags: serde_json::Map<String, Value> = pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), json!(value)))
        .collect();
    batch(
        router,
        case,
        "TagResources",
        arns,
        json!({ "Tags": Value::Object(tags) }),
    )
    .await
}

/// An `UntagResources` batch removing `keys`.
async fn untag_batch(
    router: &MultiServiceRouter,
    case: &str,
    arns: &[String],
    keys: &[&str],
) -> Value {
    batch(
        router,
        case,
        "UntagResources",
        arns,
        json!({ "TagKeys": keys }),
    )
    .await
}

/// Assert that `body` names exactly the ARNs of `refused`, each entry carrying that ARN's own
/// status, code and sentence.
fn only_refused(case: &str, body: &Value, refused: &[(String, (i64, &str, String))]) {
    let got = failures(body);
    let named: BTreeSet<&str> = got.keys().map(String::as_str).collect();
    let want: BTreeSet<&str> = refused.iter().map(|(arn, _)| arn.as_str()).collect();
    assert_eq!(
        named, want,
        "case {case:?}: expected exactly {want:?} in FailedResourcesMap, got {named:?}"
    );
    for (arn, (status_code, error_code, message)) in refused {
        let entry = got
            .get(arn)
            .unwrap_or_else(|| panic!("case {case:?}: no FailedResourcesMap entry for {arn}"));
        assert_eq!(
            (entry.0, entry.1.as_deref(), entry.2.as_deref()),
            (*status_code, Some(*error_code), Some(message.as_str())),
            "case {case:?}: expected ({status_code}, {error_code:?}, {message:?}) for {arn}, got \
             {entry:?}"
        );
    }
}

/// The ARNs `GetResources` reports for ONE tag key/value pair.
async fn discovered(router: &MultiServiceRouter, pair: (&str, &str)) -> Vec<String> {
    let (status, body) = tagging(
        router,
        "GetResources",
        json!({ "TagFilters": [{ "Key": pair.0, "Values": [pair.1] }] }),
    )
    .await;
    assert_eq!(
        status, 200,
        "GetResources filtered on {pair:?} must answer 200, got {status} with {body}"
    );
    page_arns(&body)
}

/// A `sagemaker` ARN of the serving Region and account naming `resource`.
fn sagemaker_arn(resource: &str) -> String {
    format!("arn:aws:sagemaker:{REGION}:{}:{resource}", account())
}

/// What a per-resource failure of this owner carries beside its sentence: the status and the
/// wire code its own tag operations refuse an unresolvable `ResourceArn` with.
const REFUSED: (i64, &str) = (400, "ValidationException");

/// One well-formed `sagemaker` ARN per not-found TEMPLATE this service words, each naming a
/// resource that was never created, with the sentence its resource family states.
///
/// The templates are the families' own, each stated by that family's reader (see this
/// service's `state/not_found_wording.rs`): the lineage and experiment-trial kinds quote the
/// ARN (`<Entity> '<arn>' does not exist.`), the model-package family leaves it bare, the
/// code-repository family words `Cannot find <subject>: <arn>`, and a kind the tag path maps to
/// no family at all takes the generic noun. The rows therefore span the spellings rather than
/// only the kind the report was filed about, and the last row is a kind that IS taggable yet
/// has no family sentence, which is the fallback rather than an oversight.
fn absent_arns() -> Vec<(&'static str, String, String)> {
    let row = |case: &'static str, resource: &str, sentence: &dyn Fn(&str) -> String| {
        let arn = sagemaker_arn(resource);
        let message = sentence(&arn);
        (case, arn, message)
    };
    vec![
        row("an experiment that was never created", "experiment/ghost", &|arn| {
            format!("Experiment '{arn}' does not exist.")
        }),
        row(
            "a trial that was never created",
            "experiment-trial/ghost",
            &|arn| format!("Trial '{arn}' does not exist."),
        ),
        row("a context that was never created", "context/ghost", &|arn| {
            format!("Context '{arn}' does not exist.")
        }),
        row(
            "a model package group that was never created",
            "model-package-group/ghost",
            &|arn| format!("ModelPackageGroup {arn} does not exist."),
        ),
        row(
            "a code repository that was never created",
            "code-repository/ghost",
            &|arn| format!("Cannot find CodeRepository: {arn}"),
        ),
        row(
            "a taggable kind the tag path words no family sentence for",
            "training-job/ghost",
            &|arn| format!("Resource '{arn}' does not exist."),
        ),
    ]
}

/// RULE: there is ONE tag set per resource — the hosting service's own — so a tag this API
/// writes onto a SageMaker resource is the tag its `ListTags` reports, the tag a resource was
/// CREATED with is what `GetResources` discovers, and a key removed here is gone from both
/// while the keys the call did not name are untouched.
#[tokio::test]
async fn a_sagemaker_resources_tags_are_one_set_whichever_api_reads_them() {
    let router = emulator();
    let rows = live_resources(&router, "oneset").await;
    let arns: Vec<String> = rows.iter().map(|(_, arn)| arn.clone()).collect();

    // The create's own tag is already discoverable through this API: the projection is that
    // service's records rather than a second copy.
    let found = discovered(&router, BASELINE).await;
    for (case, arn) in &rows {
        let held = sm_tags(&router, arn).await;
        assert_eq!(
            held,
            expected(&[BASELINE]),
            "case {case:?}: expected SageMaker to hold the create-time tag for {arn}, got {held:?}"
        );
        assert!(
            found.contains(arn),
            "case {case:?}: expected GetResources on the create-time tag to list {arn}, got \
             {found:?}"
        );
    }

    // ONE batch over every kind: each resource's own tag set takes both pairs, merged into the
    // tag its create recorded.
    let case = "a write through this API";
    let body = tag_batch(&router, case, &arns, &[WRITTEN, SECOND]).await;
    only_refused(case, &body, &[]);
    let found = discovered(&router, WRITTEN).await;
    for (row, arn) in &rows {
        let held = sm_tags(&router, arn).await;
        assert_eq!(
            held,
            expected(&[BASELINE, WRITTEN, SECOND]),
            "case {case:?} / {row}: expected SageMaker's own reader to report both written pairs \
             for {arn}, got {held:?}"
        );
        assert!(
            found.contains(arn),
            "case {case:?} / {row}: expected GetResources on the written pair to list {arn}, got \
             {found:?}"
        );
    }

    // Removing ONE key drops that key from the owning service's set and leaves the others.
    let case = "a removal through this API";
    let body = untag_batch(&router, case, &arns, &[WRITTEN.0]).await;
    only_refused(case, &body, &[]);
    let gone = discovered(&router, WRITTEN).await;
    let kept = discovered(&router, SECOND).await;
    for (row, arn) in &rows {
        let held = sm_tags(&router, arn).await;
        assert_eq!(
            held,
            expected(&[BASELINE, SECOND]),
            "case {case:?} / {row}: expected only the named key to be gone from SageMaker's own \
             set for {arn}, got {held:?}"
        );
        assert!(
            !gone.contains(arn),
            "case {case:?} / {row}: expected GetResources on the removed pair not to list {arn}, \
             got {gone:?}"
        );
        assert!(
            kept.contains(arn),
            "case {case:?} / {row}: expected GetResources on the kept pair to list {arn}, got \
             {kept:?}"
        );
    }
}

/// RULE: a well-formed `sagemaker` ARN naming a resource that service holds no tag set for is
/// that ARN's OWN `FailedResourcesMap` entry — HTTP 400, the code `ValidationException` and
/// the owning family's not-found sentence, the same one SageMaker's own tag reader answers —
/// while the live ARNs of the same batch are tagged, the call answers 200, and nothing comes
/// into being under the absent name.
#[tokio::test]
async fn an_arn_sagemaker_holds_no_resource_for_fails_for_that_arn_alone() {
    let router = emulator();
    let live = live_resources(&router, "absent").await;
    let rows = absent_arns();

    // Each row's sentence is the one SageMaker's OWN tag reader states for the same ARN, so the
    // tagging path reports the hosting service's wording rather than prose of its own.
    for (case, arn, message) in &rows {
        let refusal = sm_tag_refusal(&router, arn).await;
        assert_eq!(
            (refusal.0, refusal.1.as_str(), refusal.2.as_str()),
            (REFUSED.0 as u16, REFUSED.1, message.as_str()),
            "case {case:?}: expected SageMaker's own ListTags to refuse {arn} with that family's \
             sentence, got {refusal:?}"
        );
    }

    let mut arns: Vec<String> = live.iter().map(|(_, arn)| arn.clone()).collect();
    arns.extend(rows.iter().map(|(_, arn, _)| arn.clone()));
    let case = "every absent kind beside five live resources";
    let body = tag_batch(&router, case, &arns, &[WRITTEN]).await;

    let refused: Vec<(String, (i64, &str, String))> = rows
        .iter()
        .map(|(_, arn, message)| (arn.clone(), (REFUSED.0, REFUSED.1, message.clone())))
        .collect();
    only_refused(case, &body, &refused);

    // The live resources of that same batch were tagged, in SageMaker's own tag sets.
    for (row, arn) in &live {
        let held = sm_tags(&router, arn).await;
        assert_eq!(
            held,
            expected(&[BASELINE, WRITTEN]),
            "case {case:?} / {row}: expected the create-time tag and the written one for {arn}, \
             got {held:?}"
        );
    }

    // A per-resource failure brings nothing into being: no tag set under the absent ARN, and no
    // row of this API's own projection.
    for (row, arn, _) in &rows {
        let page = resources_for(&router, arn).await;
        let reported = page_arns(&page);
        assert!(
            reported.is_empty(),
            "case {row:?}: expected GetResources to report nothing for {arn}, got {reported:?}"
        );
    }

    // CREATING the resource the absent ARN named makes the identical call succeed: the ARN is
    // resolved against that service's state on every call rather than remembered here.
    let raised = created(
        &router,
        "CreateExperiment",
        json!({ "ExperimentName": "ghost" }),
        "ExperimentArn",
    )
    .await;
    assert_eq!(
        raised,
        sagemaker_arn("experiment/ghost"),
        "setup: expected the created experiment to carry the ARN the absent row named, got \
         {raised}"
    );
    let case = "the same batch once the experiment exists";
    let body = tag_batch(&router, case, std::slice::from_ref(&raised), &[WRITTEN]).await;
    only_refused(case, &body, &[]);
    let held = sm_tags(&router, &raised).await;
    assert_eq!(
        held,
        expected(&[WRITTEN]),
        "case {case:?}: expected the written pair on {raised}, got {held:?}"
    );
}

/// RULE: the entry is composed per RESOURCE, so `UntagResources` answers an unresolvable ARN
/// with the same refusal `TagResources` does, and removes the named key from the live
/// resource's own tag set in the same call.
#[tokio::test]
async fn an_untag_batch_reports_the_same_per_resource_refusal() {
    let router = emulator();
    let live = created(
        &router,
        "CreateExperiment",
        json!({
            "ExperimentName": "experiment-untag",
            "Tags": [
                { "Key": BASELINE.0, "Value": BASELINE.1 },
                { "Key": WRITTEN.0, "Value": WRITTEN.1 },
            ],
        }),
        "ExperimentArn",
    )
    .await;
    let (_, ghost, message) = absent_arns()
        .into_iter()
        .next()
        .expect("the absent table names at least one ARN");

    let case = "an untag batch naming an absent experiment";
    let body = untag_batch(
        &router,
        case,
        &[live.clone(), ghost.clone()],
        &[WRITTEN.0],
    )
    .await;
    only_refused(
        case,
        &body,
        &[(ghost.clone(), (REFUSED.0, REFUSED.1, message))],
    );

    let held = sm_tags(&router, &live).await;
    assert_eq!(
        held,
        expected(&[BASELINE]),
        "case {case:?}: expected the named key to be removed from SageMaker's own set for {live}, \
         got {held:?}"
    );
}
