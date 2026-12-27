// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the identity a Lambda control-plane call ADDRESSES — the function
//! itself, or one qualifier of it — and for the constraints a write that spans two versions
//! is held to.
//!
//! Four rules, each one level above the recorded case that filed it:
//!
//! 1. **Tags belong to the FUNCTION.** `TagResource` takes the unqualified function ARN and
//!    nothing else, so only a read addressed to that identity reports `Tags`: a read
//!    addressed to a published version, to an alias, or to the unpublished version named
//!    explicitly carries no `Tags` member at all, while the tags themselves stay where they
//!    were put.
//! 2. **A listing entry is named by the identity it reports.** An entry that reports a
//!    VERSION carries that version's qualified ARN — the unpublished version's `:$LATEST`
//!    included — and an entry that reports the FUNCTION carries its unqualified ARN. So
//!    `ListFunctions(FunctionVersion=ALL)`, whose every entry is a version, qualifies every
//!    one of them, and the default listing, whose entries are functions, qualifies none.
//! 3. **A qualifier travels in either half of the `FunctionName`/`Qualifier` pair.** Every
//!    documented `FunctionName` form may carry the qualifier itself, so `DeleteFunction`
//!    removes the version a full or partial ARN names exactly as it removes the one the
//!    `Qualifier` parameter names. A qualifier the function does not have is refused with
//!    this service's version-not-found sentence, naming the function ARN at exactly the
//!    qualifier asked for — `$LATEST.PUBLISHED`, which no alias can invoke, included.
//! 4. **The two versions a weighted alias spans agree on how an invocation is carried out.**
//!    The alias is one identity to its callers, so the versions its routing configuration
//!    spans carry the same execution role and the same dead-letter configuration — a target
//!    on one side and none on the other being a difference like any other.
//!
//! Every row drives real HTTP requests through the router and reads the outcome back through
//! a reader, so an answer that reported a change it did not persist fails here.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The router picks a service by the SigV4 credential scope's service field, so every request
/// carries one naming `lambda` in [`REGION`]. Nothing in it is verified: the harness turns
/// request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The Region the scope above names, which every minted ARN carries.
const REGION: &str = "us-east-1";

/// The account id every emulator ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = "000000000000";

/// A well-formed execution role ARN, satisfying the model's `RoleArn` pattern.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// A second one, naming another role.
const OTHER_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec-other";

/// Where `CreateFunction` and `ListFunctions` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The unpublished version's label, as the model's `Version` pattern (`^(\$LATEST|[0-9]+)$`)
/// spells it.
const LATEST: &str = "$LATEST";

/// The other value the `VersionWithLatestPublished` pattern admits
/// (`^(\$LATEST(\.PUBLISHED)?|[0-9]+)$`), which an alias's own `FunctionVersion`
/// (`^(\$LATEST|[0-9]+)$`) cannot express.
const LATEST_PUBLISHED: &str = "$LATEST.PUBLISHED";

/// The modelled 404 an alias write naming a version the function has not got answers, and its
/// status (`smithy_query(query="operation", operation="UpdateAlias")`).
const NOT_FOUND: &str = "ResourceNotFoundException";
/// See [`NOT_FOUND`].
const NOT_FOUND_STATUS: u16 = 404;

/// The modelled 400 a refused alias write answers.
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// What a dispatched request answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
}

impl Answer {
    /// The body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The body as text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The wire error code (`__type`) of an error answer, as the shape name alone.
    fn error_code(&self) -> String {
        let raw = self
            .json()
            .get("__type")
            .and_then(Value::as_str)
            .map_or_else(|| self.text(), str::to_string);
        raw.rsplit('#').next().unwrap_or(&raw).to_string()
    }

    /// The `message` of an error answer, however the protocol spells the member.
    fn message(&self) -> String {
        let body = self.json();
        body.get("Message")
            .or_else(|| body.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one JSON request.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: &Value) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        body,
    }
}

/// Deployment package bytes of a given length; only the length and the digest are reported,
/// and they differ per length so no two packages share a digest.
fn package_bytes(length: usize) -> Vec<u8> {
    (0..length)
        .map(|index| u8::try_from(index % 251).unwrap_or(0))
        .collect()
}

/// A `ZipFile` member: restJson1 carries a blob base64-encoded in a JSON body.
fn zip_file(bytes: &[u8]) -> Value {
    Value::String(base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// The unqualified ARN of the function `name`.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// Move every stored function's activation and update instants into the past, so the next
/// call sees the transitions the clock already owes. This is what waiting would do, without
/// waiting.
fn settle_pending_transitions(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        function.active_due = past;
        if function.last_update_due.is_some() {
            function.last_update_due = Some(past);
        }
    }
}

/// Create a .zip function of `name`, optionally with a dead-letter target and a role of its
/// own, asserting it was stored.
async fn create_function(
    router: &MultiServiceRouter,
    name: &str,
    role: &str,
    dead_letter: Option<&str>,
) {
    let mut body = json!({
        "FunctionName": name,
        "Role": role,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(target) = dead_letter {
        body["DeadLetterConfig"] = json!({ "TargetArn": target });
    }
    let answer = call(router, "POST", FUNCTIONS_URI, &body).await;
    assert_eq!(
        answer.status,
        201,
        "CreateFunction {name:?} must be served, got {} {}",
        answer.status,
        answer.text()
    );
}

/// `PublishVersion` on `function`, answering the version label it minted.
async fn publish_version(router: &MultiServiceRouter, function: &str, description: &str) -> String {
    let answer = call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/versions"),
        &json!({ "Description": description }),
    )
    .await;
    assert_eq!(
        answer.status,
        201,
        "PublishVersion on {function:?} must be served, got {} {}",
        answer.status,
        answer.text()
    );
    answer
        .json()
        .get("Version")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("PublishVersion answered no Version: {}", answer.text()))
        .to_string()
}

/// `GetFunction` on `reference`, qualified by `qualifier` when one is given.
async fn get_function(
    router: &MultiServiceRouter,
    reference: &str,
    qualifier: Option<&str>,
) -> Answer {
    let uri = match qualifier {
        Some(qualifier) => format!("{FUNCTIONS_URI}/{reference}?Qualifier={qualifier}"),
        None => format!("{FUNCTIONS_URI}/{reference}"),
    };
    call(router, "GET", &uri, &Value::Null).await
}

/// RULE 1: `Tags` are reported for the FUNCTION and for no qualifier of it.
///
/// The rows differ along how the read addresses the function: unqualified (the one identity
/// tags belong to), a published version through the `Qualifier` parameter, the same version
/// written into `FunctionName`, an alias, and the unpublished version named explicitly —
/// which is the one qualifier that resolves to what an unqualified read resolves to, so it
/// is what tells "addressed by a qualifier" apart from "addressed the function".
#[tokio::test]
async fn tags_are_reported_for_the_function_and_for_no_qualifier_of_it() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "tag-scope";
    create_function(&router, name, ROLE, None).await;
    let version = publish_version(&router, name, "first").await;
    let created = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/aliases"),
        &json!({ "Name": "live", "FunctionVersion": version }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateAlias must be served, got {} {}",
        created.status,
        created.text()
    );

    let tags = json!({ "owner": "payments", "stage": "green" });
    let tagged = call(
        &router,
        "POST",
        &format!("/2017-03-31/tags/{}", function_arn(name)),
        &json!({ "Tags": tags }),
    )
    .await;
    assert_eq!(
        tagged.status,
        204,
        "TagResource must be served, got {} {}",
        tagged.status,
        tagged.text()
    );

    // (case, the reference read, the Qualifier parameter, whether Tags must be reported)
    let rows: Vec<(&str, String, Option<&str>, bool)> = vec![
        ("the function itself", name.to_string(), None, true),
        (
            "a published version through the Qualifier parameter",
            name.to_string(),
            Some(version.as_str()),
            false,
        ),
        (
            "the same version written into FunctionName",
            format!("{name}:{version}"),
            None,
            false,
        ),
        ("an alias", name.to_string(), Some("live"), false),
        (
            "the unpublished version named explicitly",
            name.to_string(),
            Some(LATEST),
            false,
        ),
        (
            "the function by its full ARN",
            function_arn(name),
            None,
            true,
        ),
    ];

    for (case, reference, qualifier, reports_tags) in rows {
        let answer = get_function(&router, &reference, qualifier).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected 200 from GetFunction, got {} {}",
            answer.status,
            answer.text()
        );
        let body = answer.json();
        let reported = body.get("Tags");
        if reports_tags {
            assert_eq!(
                reported,
                Some(&tags),
                "case {case:?}: expected the function's tags, got {reported:?}"
            );
        } else {
            assert!(
                reported.is_none(),
                "case {case:?}: a qualified read must carry no Tags, got {reported:?}"
            );
        }
    }

    // The tags themselves are untouched by any of those reads.
    let listed = call(
        &router,
        "GET",
        &format!("/2017-03-31/tags/{}", function_arn(name)),
        &Value::Null,
    )
    .await;
    assert_eq!(
        listed.json().get("Tags"),
        Some(&tags),
        "ListTags must still report the tags, got {}",
        listed.text()
    );
}

/// RULE 2: every entry of a listing of VERSIONS is named by the version it reports, and every
/// entry of a listing of FUNCTIONS by the function.
///
/// The rows differ along how many versions the function has published, so the entry for the
/// unpublished version is checked beside none, one and several published ones.
#[tokio::test]
async fn listing_all_versions_names_each_entry_by_the_version_it_reports() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // (the function, how many versions it publishes)
    let rows: &[(&str, usize)] = &[("lv-none", 0), ("lv-one", 1), ("lv-many", 3)];
    for (name, versions) in rows {
        create_function(&router, name, ROLE, None).await;
        for index in 1..=*versions {
            settle_pending_transitions(&engine);
            let update = call(
                &router,
                "PUT",
                &format!("{FUNCTIONS_URI}/{name}/code"),
                &json!({ "ZipFile": zip_file(&package_bytes(64 + index * 8)) }),
            )
            .await;
            assert_eq!(
                update.status,
                200,
                "case {name:?}: UpdateFunctionCode must be served, got {} {}",
                update.status,
                update.text()
            );
            settle_pending_transitions(&engine);
            publish_version(&router, name, &format!("v{index}")).await;
        }
    }
    settle_pending_transitions(&engine);

    let listed = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}?FunctionVersion=ALL"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        listed.status,
        200,
        "expected 200 from ListFunctions, got {} {}",
        listed.status,
        listed.text()
    );
    let entries = listed.json();
    let entries = entries
        .get("Functions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListFunctions answered no Functions: {}", listed.text()))
        .clone();

    for (name, versions) in rows {
        let mut expected: Vec<String> = vec![format!("{}:{LATEST}", function_arn(name))];
        for index in 1..=*versions {
            expected.push(format!("{}:{index}", function_arn(name)));
        }
        let mut reported: Vec<String> = entries
            .iter()
            .filter(|entry| entry.get("FunctionName").and_then(Value::as_str) == Some(*name))
            .filter_map(|entry| entry.get("FunctionArn").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        reported.sort();
        expected.sort();
        assert_eq!(
            reported, expected,
            "case {name:?}: FunctionVersion=ALL must name every entry by its own version, got \
             {reported:?}"
        );
    }

    // The DEFAULT listing reports one entry per FUNCTION, so it carries the unqualified ARN.
    let functions = call(&router, "GET", FUNCTIONS_URI, &Value::Null).await;
    let body = functions.json();
    let reported: Vec<&str> = body
        .get("Functions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("ListFunctions answered no Functions: {}", functions.text()))
        .iter()
        .filter_map(|entry| entry.get("FunctionArn").and_then(Value::as_str))
        .collect();
    let mut expected: Vec<String> = rows.iter().map(|(name, _)| function_arn(name)).collect();
    expected.sort();
    let mut reported: Vec<String> = reported.into_iter().map(str::to_string).collect();
    reported.sort();
    assert_eq!(
        reported, expected,
        "the default listing must name each entry by its function, got {reported:?}"
    );
}

/// RULE 3: `DeleteFunction` removes the version the pair NAMES, whichever half of it carries
/// the qualifier and whichever documented `FunctionName` form addresses the function.
///
/// The rows differ along the addressing: a full ARN carrying the qualifier, a partial ARN
/// carrying it, a bare name carrying it, and the `Qualifier` parameter beside a full ARN.
#[tokio::test]
async fn delete_function_removes_the_version_a_qualified_reference_names() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "del-by-qualifier";
    create_function(&router, name, ROLE, None).await;
    for index in 1..=4usize {
        settle_pending_transitions(&engine);
        let update = call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/code"),
            &json!({ "ZipFile": zip_file(&package_bytes(64 + index * 8)) }),
        )
        .await;
        assert_eq!(
            update.status,
            200,
            "UpdateFunctionCode must be served, got {} {}",
            update.status,
            update.text()
        );
        settle_pending_transitions(&engine);
        publish_version(&router, name, &format!("v{index}")).await;
    }

    // (case, the reference the delete addresses, the Qualifier parameter, the version removed)
    let rows: Vec<(&str, String, Option<&str>, &str)> = vec![
        (
            "a full ARN carrying the qualifier",
            format!("{}:1", function_arn(name)),
            None,
            "1",
        ),
        (
            "a partial ARN carrying the qualifier",
            format!("{ACCOUNT}:function:{name}:2"),
            None,
            "2",
        ),
        (
            "a bare name carrying the qualifier",
            format!("{name}:3"),
            None,
            "3",
        ),
        (
            "a full ARN beside the Qualifier parameter",
            function_arn(name),
            Some("4"),
            "4",
        ),
    ];

    for (case, reference, qualifier, removed) in rows {
        let uri = match qualifier {
            Some(qualifier) => format!("{FUNCTIONS_URI}/{reference}?Qualifier={qualifier}"),
            None => format!("{FUNCTIONS_URI}/{reference}"),
        };
        let answer = call(&router, "DELETE", &uri, &Value::Null).await;
        assert_eq!(
            answer.status,
            204,
            "case {case:?}: expected 204 from DeleteFunction, got {} {}",
            answer.status,
            answer.text()
        );
        let read = get_function(&router, name, Some(removed)).await;
        assert_eq!(
            read.status,
            404,
            "case {case:?}: version {removed} must be gone, GetFunction answered {} {}",
            read.status,
            read.text()
        );
        // The FUNCTION itself outlives the delete of one of its versions.
        let function = get_function(&router, name, None).await;
        assert_eq!(
            function.status,
            200,
            "case {case:?}: the function must outlive the version, got {} {}",
            function.status,
            function.text()
        );
    }
}

/// RULE 3, the refusal half: an alias write naming a qualifier the function has not got is
/// refused with the version-not-found sentence, naming the function ARN at exactly the
/// qualifier the request asked for.
///
/// The rows differ along the qualifier: `$LATEST.PUBLISHED`, which the request shape admits
/// and an alias's own `FunctionVersion` cannot express, and a published version number the
/// function never minted.
#[tokio::test]
async fn an_alias_write_naming_a_version_the_function_has_not_got_is_refused() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "alias-version-scope";
    create_function(&router, name, ROLE, None).await;
    let version = publish_version(&router, name, "first").await;
    let created = call(
        &router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/aliases"),
        &json!({ "Name": "live", "FunctionVersion": version }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "CreateAlias must be served, got {} {}",
        created.status,
        created.text()
    );

    for qualifier in [LATEST_PUBLISHED, "97"] {
        let expected = format!("Function not found: {}:{qualifier}", function_arn(name));
        let repointed = call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/aliases/live"),
            &json!({ "FunctionVersion": qualifier }),
        )
        .await;
        assert_eq!(
            (repointed.status, repointed.error_code(), repointed.message()),
            (NOT_FOUND_STATUS, NOT_FOUND.to_string(), expected.clone()),
            "case {qualifier:?}: UpdateAlias answered {}",
            repointed.text()
        );
        let fresh = call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/aliases"),
            &json!({ "Name": "fresh", "FunctionVersion": qualifier }),
        )
        .await;
        assert_eq!(
            (fresh.status, fresh.error_code(), fresh.message()),
            (NOT_FOUND_STATUS, NOT_FOUND.to_string(), expected),
            "case {qualifier:?}: CreateAlias answered {}",
            fresh.text()
        );
    }

    // The alias still invokes the version it was created on, and no second alias was made.
    let read = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/aliases/live"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.json().get("FunctionVersion").and_then(Value::as_str),
        Some(version.as_str()),
        "the refused repoint must leave the alias where it was, got {}",
        read.text()
    );
    let absent = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/aliases/fresh"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        absent.status,
        404,
        "the refused create must have made no alias, got {} {}",
        absent.status,
        absent.text()
    );
}

/// The dead-letter target one version of the fixture below carries.
const QUEUE_A: &str = "arn:aws:sqs:us-east-1:000000000000:dlq-a";/// See [`QUEUE_A`].
const QUEUE_B: &str = "arn:aws:sqs:us-east-1:000000000000:dlq-b";

/// The sentences a weighted alias whose two versions disagree is refused with, written out
/// here rather than imported from the emulator so a wrong value there fails a row.
const DEAD_LETTER_MISMATCH: &str =
    "Specified versions must be associated with the same dead letter queue configuration";
/// See [`DEAD_LETTER_MISMATCH`].
const ROLE_MISMATCH: &str = "Specified versions must be associated with the same execution role";

/// RULE 4: the two versions a weighted alias spans agree on their execution role and on their
/// dead-letter configuration.
///
/// The fixture publishes four versions of one function: version 1 with [`QUEUE_A`], version 2
/// with [`QUEUE_B`], version 3 with no dead-letter target at all and version 4 with
/// [`QUEUE_A`] again, so the rows span every form of the difference — two different targets,
/// a target against none, none against a target — and the agreeing pair that must still be
/// served. A fifth version carries another execution role, which is the sibling criterion.
#[tokio::test]
async fn a_weighted_alias_spans_versions_that_agree_on_how_they_run() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let name = "weighted-agreement";
    create_function(&router, name, ROLE, Some(QUEUE_A)).await;
    let first = publish_version(&router, name, "with queue a").await;

    // (the dead-letter target the next version carries, the role it runs as)
    let later: &[(&str, &str)] = &[
        (QUEUE_B, ROLE),
        ("", ROLE),
        (QUEUE_A, ROLE),
        (QUEUE_A, OTHER_ROLE),
    ];
    let mut versions = vec![first];
    for (target, role) in later {
        settle_pending_transitions(&engine);
        let updated = call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/configuration"),
            &json!({ "DeadLetterConfig": { "TargetArn": target }, "Role": role }),
        )
        .await;
        assert_eq!(
            updated.status,
            200,
            "UpdateFunctionConfiguration must be served, got {} {}",
            updated.status,
            updated.text()
        );
        settle_pending_transitions(&engine);
        versions.push(publish_version(&router, name, &format!("target {target:?}")).await);
    }
    assert_eq!(
        versions,
        vec!["1", "2", "3", "4", "5"],
        "the fixture must publish five versions, got {versions:?}"
    );

    // (case, the version the alias invokes, the version it shifts traffic to, the refusal)
    let rows: &[(&str, &str, &str, Option<&str>)] = &[
        (
            "two different dead-letter targets",
            "1",
            "2",
            Some(DEAD_LETTER_MISMATCH),
        ),
        (
            "a target on the primary and none on the second",
            "1",
            "3",
            Some(DEAD_LETTER_MISMATCH),
        ),
        (
            "none on the primary and a target on the second",
            "3",
            "4",
            Some(DEAD_LETTER_MISMATCH),
        ),
        (
            "two different execution roles",
            "1",
            "5",
            Some(ROLE_MISMATCH),
        ),
        ("the same target on both", "1", "4", None),
    ];

    for (index, (case, primary, additional, refusal)) in rows.iter().enumerate() {
        let alias = format!("shift{index}");
        let mut weights = serde_json::Map::new();
        weights.insert((*additional).to_string(), json!(0.5));
        let answer = call(
            &router,
            "POST",
            &format!("{FUNCTIONS_URI}/{name}/aliases"),
            &json!({
                "Name": alias,
                "FunctionVersion": primary,
                "RoutingConfig": { "AdditionalVersionWeights": Value::Object(weights) },
            }),
        )
        .await;
        match refusal {
            Some(message) => {
                assert_eq!(
                    (answer.status, answer.error_code(), answer.message()),
                    (400, INVALID_PARAMETER.to_string(), (*message).to_string()),
                    "case {case:?}: CreateAlias answered {}",
                    answer.text()
                );
                let read = call(
                    &router,
                    "GET",
                    &format!("{FUNCTIONS_URI}/{name}/aliases/{alias}"),
                    &Value::Null,
                )
                .await;
                assert_eq!(
                    read.status,
                    404,
                    "case {case:?}: the refused create must have made no alias, got {} {}",
                    read.status,
                    read.text()
                );
            }
            None => assert_eq!(
                answer.status,
                201,
                "case {case:?}: CreateAlias must be served, got {} {}",
                answer.status,
                answer.text()
            ),
        }
    }

    // The same criteria hold for a REPOINT, and they are judged on the configuration the alias
    // ENDS UP with: a call that moves the PRIMARY and restates no routing configuration at all
    // moves the pair the alias spans exactly as one that restates the weights does, so both
    // are refused and the alias keeps the pair it holds.
    //
    // (case, the body the update carries)
    let repoints: Vec<(&str, Value)> = vec![
        (
            "a second version carrying another target, restated",
            json!({
                "FunctionVersion": "1",
                "RoutingConfig": { "AdditionalVersionWeights": { "2": 0.5 } },
            }),
        ),
        (
            "the primary alone, onto a version carrying no target",
            json!({ "FunctionVersion": "3" }),
        ),
    ];
    for (case, body) in repoints {
        let repointed = call(
            &router,
            "PUT",
            &format!("{FUNCTIONS_URI}/{name}/aliases/shift4"),
            &body,
        )
        .await;
        assert_eq!(
            (repointed.status, repointed.error_code(), repointed.message()),
            (
                400,
                INVALID_PARAMETER.to_string(),
                DEAD_LETTER_MISMATCH.to_string()
            ),
            "case {case:?}: UpdateAlias answered {}",
            repointed.text()
        );
    }

    let held = call(
        &router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/aliases/shift4"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        held.json()
            .get("RoutingConfig")
            .and_then(|routing| routing.get("AdditionalVersionWeights"))
            .and_then(|weights| weights.get("4"))
            .and_then(Value::as_f64),
        Some(0.5),
        "the refused repoint must leave the routing configuration where it was, got {}",
        held.text()
    );
}
