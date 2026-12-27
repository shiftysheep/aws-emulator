// SPDX-License-Identifier: CC0-1.0

//! The ORDER an automation execution's `Parameters` members are served in.
//!
//! RULE under test: **"the key-value map of execution parameters, which were supplied when
//! calling StartAutomationExecution" (`AutomationExecution$Parameters`) is serialized with its
//! members in the order they were SUPPLIED — the start's own `Parameters` for an execution that
//! walks the runbook itself, and the `TargetMaps` entry the child was fanned out for
//! (`StartAutomationExecutionRequest$TargetMaps`, "a key-value mapping of document parameters to
//! target resources") for a child of a rate-controlled start — so a client walking the parsed
//! object in document order reads back the order it submitted, every read of one run agrees, and
//! so do the siblings of one parent.** RECORDED BEHAVIOUR: neither map shape carries an ordering
//! trait, so what fixes the order is the service's own answer rather than the model.
//!
//! Why it matters: a client that keys off the serialized form — a stable key for deduplicating
//! or diffing runs, a golden-file comparison of a run's parameters — gets a different answer per
//! child and per run from a service that iterates an unordered map at serialization time, even
//! where the values are identical.
//!
//! Both the request and the response are handled as TEXT here, rather than through
//! `serde_json::json!` and `serde_json::Value`: that crate's object keeps the document's member
//! order only while something in the build enables its additive `preserve_order` feature, so a
//! body built or read through it would prove nothing about order. The request bodies are
//! rendered ([`rendered_map`]) and the answers are read back into `indexmap::IndexMap`, whose
//! iteration follows the document.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body, dispatched by the
//! multi-service router (`OPERATIONS.md`, "Wire protocol") — and every read follows a start.

use bytes::Bytes;
use indexmap::IndexMap;
use serde_json::json;
use serde_json::value::RawValue;
use smithy_server_runtime::MultiServiceRouter;

use crate::parameter_store::{call, router, REGION, TARGET_PREFIX};

/// One parameter of a `TargetMaps` entry or of a start's `Parameters`: the name, and the values
/// bound to it.
type Binding<'a> = (&'a str, &'a [&'a str]);

/// One JSON object read back member by member, each value still the bytes it was read as — so
/// the member ORDER is the document's.
type RawObject<'a> = IndexMap<String, &'a RawValue>;

/// A map written as the JSON text a client sends, in the order `bindings` names.
///
/// The names and values every case below binds are plain words, so nothing here needs escaping;
/// what the rendering is for is the ORDER, which `serde_json::json!` cannot be trusted with.
fn rendered_map(bindings: &[Binding<'_>]) -> String {
    let members: Vec<String> = bindings
        .iter()
        .map(|(name, values)| {
            let rendered: Vec<String> = values.iter().map(|value| format!("\"{value}\"")).collect();
            format!("\"{name}\":[{}]", rendered.join(","))
        })
        .collect();
    format!("{{{}}}", members.join(","))
}

/// Call `operation` with `body` as the exact JSON text written here, answering
/// `(status, body text)` — the answer is NOT parsed, so the order its members arrive in survives.
async fn call_raw(router: &MultiServiceRouter, operation: &str, body: String) -> (u16, String) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20240101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host;x-amz-target, Signature=0000"
            ),
        )
        .body(Bytes::from(body))
        .expect("a valid test request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (
        status,
        String::from_utf8_lossy(&response.into_body()).to_string(),
    )
}

/// Create an Automation runbook of `name` declaring the three parameters the cases bind,
/// asserting it succeeded.
async fn runbook(router: &MultiServiceRouter, name: &str) {
    let content = json!({
        "schemaVersion": "0.3",
        "description": "one step, walked once per target map",
        "parameters": {
            "Hold": {"type": "String", "default": "PT0S"},
            "Label": {"type": "StringList", "default": ["none"]},
            "Tag": {"type": "String", "default": "none"},
        },
        "mainSteps": [
            {"name": "only", "action": "aws:sleep", "inputs": {"Duration": "PT0S"}},
        ],
    });
    let (status, created) = call(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": "Automation",
            "Content": content.to_string(),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the runbook {name} must be created first, got {status} with {created}"
    );
}

/// `GetAutomationExecution` for `execution_id`, answering its `AutomationExecution` as the
/// members the answer carries, in the order it carries them.
async fn execution_members(
    router: &MultiServiceRouter,
    case: &str,
    execution_id: &str,
) -> IndexMap<String, Vec<String>> {
    let (status, answered) = call_raw(
        router,
        "GetAutomationExecution",
        format!("{{\"AutomationExecutionId\":\"{execution_id}\"}}"),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAutomationExecution, got {status} with \
         {answered}"
    );
    let body: RawObject = serde_json::from_str(&answered).unwrap_or_else(|error| {
        panic!("case {case:?}: the answer is no JSON object ({error}): {answered}")
    });
    let execution: RawObject = body
        .get("AutomationExecution")
        .map(|held| {
            serde_json::from_str(held.get()).unwrap_or_else(|error| {
                panic!("case {case:?}: the execution is no JSON object ({error}): {answered}")
            })
        })
        .unwrap_or_else(|| panic!("case {case:?}: the answer reports no execution: {answered}"));
    execution
        .get("Parameters")
        .map(|held| {
            serde_json::from_str(held.get()).unwrap_or_else(|error| {
                panic!("case {case:?}: Parameters is no map of values ({error}): {answered}")
            })
        })
        .unwrap_or_else(|| panic!("case {case:?}: the execution reports no Parameters: {answered}"))
}

/// The execution ids the parent's fan-out steps began, in the order the parent reports them —
/// which is the order the start submitted its `TargetMaps` in.
async fn children_of(router: &MultiServiceRouter, case: &str, parent_id: &str) -> Vec<String> {
    let (status, parent) = call(
        router,
        "GetAutomationExecution",
        &json!({"AutomationExecutionId": parent_id}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 reading the parent, got {status} with {parent}"
    );
    parent["AutomationExecution"]["StepExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| {
            step["StepExecutionId"]
                .as_str()
                .unwrap_or("<unset>")
                .to_string()
        })
        .collect()
}

/// Start an automation with the raw body `body`, asserting it succeeded and answering the id it
/// minted.
async fn started(router: &MultiServiceRouter, case: &str, body: String) -> String {
    let (status, answered) = call_raw(router, "StartAutomationExecution", body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from the start, got {status} with {answered}"
    );
    let started: RawObject = serde_json::from_str(&answered).unwrap_or_else(|error| {
        panic!("case {case:?}: the start's answer is no JSON object ({error}): {answered}")
    });
    started
        .get("AutomationExecutionId")
        .and_then(|held| serde_json::from_str::<String>(held.get()).ok())
        .unwrap_or_else(|| panic!("case {case:?}: the start minted no id: {answered}"))
}

/// What a child is expected to report: the entry's names in the entry's own order, each at the
/// values that entry bound.
fn expected_parameters(entry: &[Binding<'_>]) -> IndexMap<String, Vec<String>> {
    entry
        .iter()
        .map(|(name, values)| {
            (
                (*name).to_string(),
                values.iter().map(|value| (*value).to_string()).collect(),
            )
        })
        .collect()
}

/// RULE: a child of a `TargetMaps` fan-out reports the parameters its entry bound in THAT
/// entry's key order, whatever order the entry arrived in and whatever its siblings did.
///
/// The rows differ along what the rule generalises over: the order the entry's keys arrive in
/// (declaration order, the reverse, and a scramble of three), how many parameters an entry
/// binds, how many values it binds them to, and whether the siblings of one start agree with
/// each other about key order.
#[tokio::test]
async fn a_childs_parameters_follow_its_target_map_entrys_order() {
    let router = router();
    runbook(&router, "PerMapOrder").await;

    // (case, the entries the start names, each in the order it writes its keys)
    let rows: Vec<(&str, Vec<Vec<Binding<'_>>>)> = vec![
        (
            "one entry, keys in the runbook's declaration order",
            vec![vec![("Hold", &["PT1S"][..]), ("Label", &["first"][..])]],
        ),
        (
            "one entry, keys in the other order",
            vec![vec![("Label", &["first"][..]), ("Hold", &["PT1S"][..])]],
        ),
        (
            "two entries, both written Hold then Label",
            vec![
                vec![("Hold", &["PT1S"][..]), ("Label", &["first"][..])],
                vec![("Hold", &["PT2S"][..]), ("Label", &["second"][..])],
            ],
        ),
        (
            "two entries whose siblings disagree about key order",
            vec![
                vec![("Label", &["first"][..]), ("Hold", &["PT1S"][..])],
                vec![("Hold", &["PT2S"][..]), ("Label", &["second"][..])],
            ],
        ),
        (
            "three keys in an order that is neither declaration nor alphabetical",
            vec![vec![
                ("Tag", &["blue"][..]),
                ("Hold", &["PT1S"][..]),
                ("Label", &["first", "second"][..]),
            ]],
        ),
        (
            "entries binding one parameter each",
            vec![
                vec![("Label", &["only"][..])],
                vec![("Hold", &["PT0S"][..])],
            ],
        ),
    ];

    for (case, entries) in rows {
        let rendered: Vec<String> = entries
            .iter()
            .map(|entry| rendered_map(entry))
            .collect();
        let parent_id = started(
            &router,
            case,
            format!(
                "{{\"DocumentName\":\"PerMapOrder\",\"TargetMaps\":[{}]}}",
                rendered.join(",")
            ),
        )
        .await;

        let children = children_of(&router, case, &parent_id).await;
        assert_eq!(
            children.len(),
            entries.len(),
            "case {case:?}: expected one child per entry, got {children:?}"
        );
        for (child_id, entry) in children.iter().zip(entries.iter()) {
            let reported = execution_members(&router, case, child_id).await;
            let expected = expected_parameters(entry);
            assert_eq!(
                reported.keys().collect::<Vec<&String>>(),
                expected.keys().collect::<Vec<&String>>(),
                "case {case:?}: expected the child of {} to report its parameters in that \
                 entry's own key order, got {reported:?}",
                rendered_map(entry)
            );
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the child of {} to report exactly what that entry \
                 bound, got {reported:?}",
                rendered_map(entry)
            );
            // The order is a property of the stored run, not of one rendering of it: a second
            // read answers the same.
            let again = execution_members(&router, case, child_id).await;
            assert_eq!(
                again.keys().collect::<Vec<&String>>(),
                reported.keys().collect::<Vec<&String>>(),
                "case {case:?}: expected two reads of {child_id} to agree about member order, \
                 got {again:?} after {reported:?}"
            );
        }
    }
}

/// RULE, the other way a start supplies parameters: an execution that walks the runbook itself
/// reports its own `Parameters` in the order the start wrote them.
///
/// The rows differ along the order the names arrive in, how many are named, and how many values
/// each is bound to.
#[tokio::test]
async fn an_executions_parameters_follow_the_order_the_start_supplied_them() {
    let router = router();
    runbook(&router, "SuppliedOrder").await;

    // (case, the parameters the start supplies, in the order it writes them)
    let rows: Vec<(&str, Vec<Binding<'_>>)> = vec![
        (
            "the runbook's declaration order",
            vec![("Hold", &["PT1S"][..]), ("Label", &["first"][..])],
        ),
        (
            "the reverse of it",
            vec![("Label", &["first"][..]), ("Hold", &["PT1S"][..])],
        ),
        (
            "three names, last declared first",
            vec![
                ("Tag", &["blue"][..]),
                ("Label", &["first", "second"][..]),
                ("Hold", &["PT1S"][..]),
            ],
        ),
        ("one name alone", vec![("Label", &["only"][..])]),
    ];

    for (case, supplied) in rows {
        let rendered = rendered_map(&supplied);
        let id = started(
            &router,
            case,
            format!("{{\"DocumentName\":\"SuppliedOrder\",\"Parameters\":{rendered}}}"),
        )
        .await;
        let reported = execution_members(&router, case, &id).await;
        let expected = expected_parameters(&supplied);
        assert_eq!(
            reported.keys().collect::<Vec<&String>>(),
            expected.keys().collect::<Vec<&String>>(),
            "case {case:?}: expected {rendered} to be reported in the order it was supplied, \
             got {reported:?}"
        );
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {rendered} to be reported at the values it supplied, got \
             {reported:?}"
        );
    }
}
