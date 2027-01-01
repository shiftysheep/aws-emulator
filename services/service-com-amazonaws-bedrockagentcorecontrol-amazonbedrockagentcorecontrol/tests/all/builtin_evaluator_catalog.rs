// SPDX-License-Identifier: CC0-1.0

//! The builtin evaluator catalog `ListEvaluators` publishes — end to end over HTTP.
//!
//! Each test drives the service the way the router does: an `http::Request` through
//! [`MultiServiceRouter::dispatch`], so the wire protocol (`restJson1`), the boundary
//! constraint validation and the handlers all run against the one shared engine.
//!
//! The rule under test: `ListEvaluators` "lists all available evaluators, including both
//! builtin evaluators provided by the service and custom evaluators created by the user"
//! (`smithy_query(query="operation",operation="ListEvaluators")`), and its `evaluators` member
//! is `@required` — so an account that has created nothing is still served the catalog the
//! SERVICE owns: each entry `evaluatorType` `Builtin`, `provider` `AWS`, `status` `ACTIVE`,
//! locked for modification, with the account-less, region-less ARN
//! `EvaluatorArn`'s pattern admits for exactly that family
//! (`^arn:aws[a-zA-Z-]*:bedrock-agentcore:::evaluator/(Builtin|ThirdParty)\.[a-zA-Z0-9._-]+$`,
//! `smithy_query(query="shape",shape="EvaluatorArn")`), an `evaluatorId` and `evaluatorName`
//! that are the `Builtin.<Name>` token itself, a level `EvaluatorLevel` declares and a
//! description. The catalog is not created by any call, so nothing an account does adds to it
//! or takes from it, its instants are the same on every read — the one instant the catalog was
//! published at on `createdAt` and the one it was last revised at on `updatedAt`, because the
//! catalog was published as a whole and revised as a whole — and its
//! entries are reported at the positions the SERVICE declares them at rather than at the
//! positions their ids would sort into.
//!
//! The rows differ along the entry: every published one is held to the shape above, including
//! entries no report cites, and along what the account itself did — nothing at all, or created
//! an evaluator of its own, which the listing reports BESIDE the catalog — and, for the order,
//! along the page size the walk asks for.

use std::collections::BTreeSet;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::EmulatedService;

/// The region the rows sign for. No ARN of the catalog carries it — that is the point of the
/// builtin ARN form — so the listing reports the same catalog whichever region signs.
const REGION: &str = "us-east-1";

/// The `evaluatorId` prefix of every entry of the catalog, from `EvaluatorId`'s builtin branch
/// (`^(Builtin\.[a-zA-Z0-9._-]+|…)$`).
const BUILTIN_PREFIX: &str = "Builtin.";

/// `EvaluatorLevel`'s whole value set (`smithy_query(query="shape",shape="EvaluatorLevel")`),
/// one of which every entry publishes.
const EVALUATOR_LEVELS: [&str; 3] = ["TOOL_CALL", "TRACE", "SESSION"];

/// `EvaluatorDescription`'s published maximum, `length 1..200`
/// (`smithy_query(query="shape",shape="EvaluatorSummary")`).
const MAX_DESCRIPTION_LEN: usize = 200;

/// `maxResults`'s modelled ceiling (range 1..100).
const MAX_PAGE_SIZE: usize = 100;

fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::default();
    router.register_service(EmulatedService::new(engine));
    router
}

/// A SigV4 `Authorization` header for this service, which is what the router routes on.
fn authorization() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
         aws4_request, SignedHeaders=host, Signature=abc"
    )
}

async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.us-east-1.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let request = request.body(payload).expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One page of the listing: `ListEvaluators` is `POST /evaluators`, with `maxResults` and
/// `nextToken` carried as query parameters.
async fn list(router: &MultiServiceRouter, query: &str) -> (u16, Value) {
    send(router, "POST", &format!("/evaluators{query}"), None).await
}

fn text(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Every entry one page reported.
fn entries(body: &Value) -> Vec<Value> {
    body["evaluators"].as_array().cloned().unwrap_or_default()
}

/// One timestamp member of an entry, as the epoch seconds `restJson1` renders a `Timestamp`
/// member as.
fn instant(entry: &Value, member: &str) -> f64 {
    entry
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("the entry reports {member} as a number, got {entry}"))
}

/// The `evaluatorId` of every PUBLISHED entry among `entries`, in the order they were
/// reported — the account's own evaluators left out.
fn published_ids(entries: &[Value]) -> Vec<String> {
    published_ids_of(
        &entries
            .iter()
            .map(|entry| text(entry, "evaluatorId"))
            .collect::<Vec<String>>(),
    )
}

/// The published ids among `ids`, in the order given.
fn published_ids_of(ids: &[String]) -> Vec<String> {
    ids.iter()
        .filter(|id| id.starts_with(BUILTIN_PREFIX))
        .cloned()
        .collect()
}

/// Walk every page of the listing with `page_size` entries each, and hand back every entry in
/// the order the pages reported them.
async fn whole_catalog(router: &MultiServiceRouter, case: &str, page_size: usize) -> Vec<Value> {
    let mut walked: Vec<Value> = Vec::new();
    let mut query = format!("?maxResults={page_size}");
    loop {
        let (status, body) = list(router, &query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListEvaluators, got {status} ({body})"
        );
        walked.extend(entries(&body));
        let Some(token) = body.get("nextToken").and_then(Value::as_str) else {
            return walked;
        };
        query = format!("?maxResults={page_size}&nextToken={token}");
    }
}

/// A fresh account is served the whole catalog, every entry in the published form.
#[tokio::test]
async fn a_fresh_account_is_served_the_builtin_catalog() {
    let router = router();
    let case = "an account that has created no evaluator";

    let (status, body) = list(&router, "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ListEvaluators, got {status} ({body})"
    );
    let published = entries(&body);
    assert!(
        !published.is_empty(),
        "case {case:?}: the service publishes its builtin evaluators with no customer action, \
         got {body}"
    );

    for entry in &published {
        let evaluator_id = text(entry, "evaluatorId");
        let entry_case = format!("{case}: the entry {evaluator_id:?}");
        assert!(
            evaluator_id.starts_with(BUILTIN_PREFIX),
            "case {entry_case}: every entry of a fresh account is a builtin, got {entry}"
        );
        assert_eq!(
            (
                text(entry, "evaluatorName"),
                text(entry, "evaluatorArn"),
                text(entry, "evaluatorType"),
                text(entry, "provider"),
                text(entry, "status"),
                entry.get("lockedForModification").cloned(),
            ),
            (
                evaluator_id.clone(),
                format!("arn:aws:bedrock-agentcore:::evaluator/{evaluator_id}"),
                "Builtin".to_string(),
                "AWS".to_string(),
                "ACTIVE".to_string(),
                Some(json!(true)),
            ),
            "case {entry_case}: expected the published builtin form, got {entry}"
        );
        assert!(
            EVALUATOR_LEVELS.contains(&text(entry, "level").as_str()),
            "case {entry_case}: expected a level EvaluatorLevel declares, got {entry}"
        );
        let description = text(entry, "description");
        assert!(
            !description.is_empty() && description.len() <= MAX_DESCRIPTION_LEN,
            "case {entry_case}: expected a description inside EvaluatorDescription's \
             length 1..{MAX_DESCRIPTION_LEN}, got {description:?}"
        );
        assert!(
            !entry["createdAt"].is_null() && !entry["updatedAt"].is_null(),
            "case {entry_case}: expected both instants of the publication, got {entry}"
        );
        // The catalog is the service's: it carries no customer managed key, and no
        // configuration is reported by a listing at all.
        assert!(
            entry.get("kmsKeyArn").is_none() && entry.get("evaluatorConfig").is_none(),
            "case {entry_case}: expected neither a kmsKeyArn nor an evaluatorConfig, got {entry}"
        );
    }
}

/// One published row of the catalog: the position the service declares it at, the token after
/// `Builtin.`, and the description sentence published for it.
struct PublishedRow {
    position: usize,
    name: &'static str,
    description: &'static str,
}

/// The published rows of the catalog, read off the service's own answers rather than written
/// by this emulator: each is served at that position, with that token as its `evaluatorId`,
/// its `evaluatorName` and the resource of its ARN, and with that sentence as its
/// `description` (`EvaluatorDescription`, `@length(1, 200)`,
/// `smithy_query(query="shape",shape="EvaluatorSummary")` \u2014 the model fixes the shape of an
/// entry and states no membership, no order and no text for the catalog).
///
/// The rows differ along the position they hold and along the entry itself, and they cover
/// published entries beyond the ones the latest report of a divergence cited.
const PUBLISHED_ROWS: [PublishedRow; 7] = [
    PublishedRow {
        position: 0,
        name: "Correctness",
        description: "Response Quality Metric. Evaluates whether the information in the agent's \
                      response is factually accurate",
    },
    PublishedRow {
        position: 1,
        name: "Faithfulness",
        description: "Response Quality Metric. Evaluates whether information in the response is \
                      supported by provided context/sources",
    },
    PublishedRow {
        position: 2,
        name: "Helpfulness",
        description: "Response Quality Metric. Evaluates from user's perspective how useful and \
                      valuable the agent's response is",
    },
    PublishedRow {
        position: 3,
        name: "ResponseRelevance",
        description: "Response Quality Metric. Evaluates whether the response appropriately \
                      addresses the user's query",
    },
    PublishedRow {
        position: 4,
        name: "Conciseness",
        description: "Response Quality Metric. Evaluates whether the response is appropriately \
                      brief without missing key information",
    },
    PublishedRow {
        position: 5,
        name: "Coherence",
        description: "Response Quality Metric. Evaluates whether the response is logically \
                      structured and coherent",
    },
    PublishedRow {
        position: 6,
        name: "InstructionFollowing",
        description: "Response Quality Metric. Measures how well the agent follows the provided \
                      system instructions",
    },
];

/// Every published row is served at its published position, carrying the id, name, ARN and
/// description the service publishes for THAT evaluator — none of them text this emulator
/// worded for it — and no two entries of the catalog name the same evaluator.
#[tokio::test]
async fn every_published_row_is_served_as_published() {
    let router = router();
    let case = "the published rows of the catalog";
    let published: Vec<Value> = whole_catalog(&router, case, MAX_PAGE_SIZE)
        .await
        .into_iter()
        .filter(|entry| text(entry, "evaluatorId").starts_with(BUILTIN_PREFIX))
        .collect();

    for row in &PUBLISHED_ROWS {
        let evaluator_id = format!("{BUILTIN_PREFIX}{}", row.name);
        let row_case = format!("{case}: {evaluator_id} at position {}", row.position);
        let entry = published.get(row.position).unwrap_or_else(|| {
            panic!(
                "case {row_case:?}: expected the catalog to hold a {}. entry, got {} entries",
                row.position + 1,
                published.len()
            )
        });
        assert_eq!(
            (
                text(entry, "evaluatorId"),
                text(entry, "evaluatorName"),
                text(entry, "evaluatorArn"),
                text(entry, "description"),
            ),
            (
                evaluator_id.clone(),
                evaluator_id.clone(),
                format!("arn:aws:bedrock-agentcore:::evaluator/{evaluator_id}"),
                row.description.to_string(),
            ),
            "case {row_case:?}: expected the published entry, got {entry}"
        );
    }

    let ids: Vec<String> = published
        .iter()
        .map(|entry| text(entry, "evaluatorId"))
        .collect();
    let distinct: BTreeSet<&String> = ids.iter().collect();
    assert_eq!(
        distinct.len(),
        ids.len(),
        "case {case:?}: expected each published evaluator once, got {ids:?}"
    );
}

/// The catalog holds the builtin evaluators AWS publishes, including entries no report cites.
#[tokio::test]
async fn the_catalog_holds_the_published_builtin_evaluators() {
    let router = router();
    let case = "the published catalog";
    let listed: BTreeSet<String> = whole_catalog(&router, case, MAX_PAGE_SIZE)
        .await
        .iter()
        .map(|entry| text(entry, "evaluatorId"))
        .collect();

    // The response-quality metrics the AgentCore models name as the service's own, and —
    // beyond the ones any report cites — the tool-use and goal evaluators the same family
    // publishes, including the ones a batch evaluation of the AgentCore data plane runs by id.
    for expected in [
        "Builtin.Correctness",
        "Builtin.Faithfulness",
        "Builtin.Helpfulness",
        "Builtin.ResponseRelevance",
        "Builtin.Conciseness",
        "Builtin.Coherence",
        "Builtin.InstructionFollowing",
        "Builtin.ToolUse",
        "Builtin.Goal.Accuracy",
        "Builtin.GoalSuccessRate",
        "Builtin.TrajectoryExactOrderMatch",
    ] {
        assert!(
            listed.contains(expected),
            "case {case:?}: expected the catalog to publish {expected}, got {listed:?}"
        );
    }
}

/// The catalog is published, not created: two reads report the same entries and the same
/// instants, and an evaluator the account creates is reported BESIDE it rather than instead
/// of it.
#[tokio::test]
async fn the_catalog_is_published_and_unchanged_by_what_the_account_does() {
    let router = router();
    let case = "the catalog across two reads and one create";

    let first = whole_catalog(&router, case, MAX_PAGE_SIZE).await;
    let again = whole_catalog(&router, case, MAX_PAGE_SIZE).await;
    assert_eq!(
        first, again,
        "case {case:?}: the catalog is not created by any call, so two reads report it \
         identically, instants included"
    );

    let created = send(
        &router,
        "POST",
        "/evaluators/create",
        Some(&json!({
            "evaluatorName": "accountOwnedJudge",
            "evaluatorConfig": {"codeBased": {"lambdaConfig": {
                "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:evaluatorJudge",
                "lambdaTimeoutInSeconds": 30
            }}},
            "level": "TOOL_CALL"
        })),
    )
    .await;
    assert_eq!(
        created.0, 202,
        "setup: expected HTTP 202 from CreateEvaluator, got {} ({})",
        created.0, created.1
    );
    let own = text(&created.1, "evaluatorId");

    let merged = whole_catalog(&router, case, MAX_PAGE_SIZE).await;
    let merged_ids: Vec<String> = merged
        .iter()
        .map(|entry| text(entry, "evaluatorId"))
        .collect();
    assert!(
        merged_ids.contains(&own),
        "case {case:?}: expected the account's own evaluator among the entries, got {merged_ids:?}"
    );
    for entry in &first {
        assert!(
            merged.contains(entry),
            "case {case:?}: expected the published entry {} to be reported unchanged beside the \
             account's own, got {merged_ids:?}",
            text(entry, "evaluatorId")
        );
    }
}

/// The catalog is a published SEQUENCE: the listing reports its entries at the positions the
/// service declares them at, and does not re-derive an order from the ids.
///
/// The rows differ along the page size the walk asks for — the smallest, one that splits the
/// catalog, and one larger than the catalog itself — and along what the account itself did:
/// nothing at all, or created an evaluator of its own, which is reported AFTER the published
/// section rather than interleaved into it.
#[tokio::test]
async fn the_catalog_is_served_in_the_order_the_service_declares() {
    let router = router();
    let case = "the published catalog's order";

    let published = published_ids(&whole_catalog(&router, case, MAX_PAGE_SIZE).await);
    assert!(
        published.len() > 1,
        "case {case:?}: the catalog must hold more than one entry for its order to be \
         observable, got {published:?}"
    );

    // The catalog is the service's own sequence, so it is not the ids put in order: a listing
    // that sorted it would report exactly the sorted sequence.
    let mut sorted = published.clone();
    sorted.sort();
    assert_ne!(
        published, sorted,
        "case {case:?}: expected the service's declared catalog order, got the entries sorted \
         by evaluatorId"
    );

    // The leading entries of the published catalog, as the service publishes them.
    let leading = ["Builtin.Correctness", "Builtin.Faithfulness"];
    assert_eq!(
        published
            .iter()
            .take(leading.len())
            .map(String::as_str)
            .collect::<Vec<&str>>(),
        leading.to_vec(),
        "case {case:?}: expected the catalog to begin with the entries the service publishes \
         first, got {published:?}"
    );

    // An account-owned evaluator joins the listing after the whole published section, so no
    // published entry changes position because of what the account did.
    let created = send(
        &router,
        "POST",
        "/evaluators/create",
        Some(&json!({
            // `CustomEvaluatorName` is `^[a-zA-Z][a-zA-Z0-9_]{0,47}$`, and this name sorts
            // before every `Builtin.…` id, so an id-ordered listing would report it first.
            "evaluatorName": "Aardvark",
            "evaluatorConfig": {"codeBased": {"lambdaConfig": {
                "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:evaluatorJudge",
                "lambdaTimeoutInSeconds": 30
            }}},
            "level": "TOOL_CALL"
        })),
    )
    .await;
    assert_eq!(
        created.0, 202,
        "setup: expected HTTP 202 from CreateEvaluator, got {} ({})",
        created.0, created.1
    );
    let own = text(&created.1, "evaluatorId");

    for page_size in [1, published.len().div_ceil(2), MAX_PAGE_SIZE] {
        let row = format!("{case}, walked {page_size} entries at a time");
        let walked: Vec<String> = whole_catalog(&router, &row, page_size)
            .await
            .iter()
            .map(|entry| text(entry, "evaluatorId"))
            .collect();
        assert_eq!(
            published_ids_of(&walked),
            published,
            "case {row:?}: expected the published entries at the positions the service \
             declares them at, whatever the page size and whatever the account created, got \
             {walked:?}"
        );
        assert_eq!(
            walked.last().map(String::as_str),
            Some(own.as_str()),
            "case {row:?}: expected the account's own evaluator after the whole published \
             section, got {walked:?}"
        );
    }
}

/// Every published entry carries the catalog's OWN two instants: the one the catalog was
/// published at on `createdAt` and the one it was last revised at on `updatedAt`. The catalog
/// is service-owned reference data that no call of this account created, so neither instant is
/// a clock read, every entry carries the same pair, and a client that asks whether the catalog
/// has been revised since it was published reads `createdAt` before `updatedAt`.
#[tokio::test]
async fn every_published_entry_carries_the_catalogs_own_instants() {
    let router = router();
    let case = "the instants of the catalog";

    let entries = whole_catalog(&router, case, MAX_PAGE_SIZE).await;
    let published: Vec<&Value> = entries
        .iter()
        .filter(|entry| text(entry, "evaluatorId").starts_with(BUILTIN_PREFIX))
        .collect();
    assert!(
        !published.is_empty(),
        "case {case:?}: expected the service to publish its catalog, got {entries:?}"
    );

    let created_at = instant(published[0], "createdAt");
    let updated_at = instant(published[0], "updatedAt");
    assert!(
        created_at < updated_at,
        "case {case:?}: expected the catalog's publication instant to precede the revision it\
         reports, got {created_at} against {updated_at}"
    );
    for entry in &published {
        let entry_case = format!("{case}: the entry {:?}", text(entry, "evaluatorId"));
        assert_eq!(
            (instant(entry, "createdAt"), instant(entry, "updatedAt")),
            (created_at, updated_at),
            "case {entry_case}: expected the catalog's own pair of instants, got {entry}"
        );
    }

    // A second read of the catalog reports the same pair: nothing about them is per-run.
    let read_again = whole_catalog(&router, case, MAX_PAGE_SIZE).await;
    for entry in read_again
        .iter()
        .filter(|entry| text(entry, "evaluatorId").starts_with(BUILTIN_PREFIX))
    {
        assert_eq!(
            (instant(entry, "createdAt"), instant(entry, "updatedAt")),
            (created_at, updated_at),
            "case {case:?}: a second read reports the same instants, got {entry}"
        );
    }

    // A second account — a fresh store — is served that same pair, which is what makes the
    // catalog identical in every account.
    let elsewhere = {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut fresh = MultiServiceRouter::default();
        fresh.register_service(EmulatedService::new(engine));
        fresh
    };
    let elsewhere_entries = whole_catalog(&elsewhere, case, MAX_PAGE_SIZE).await;
    for entry in elsewhere_entries
        .iter()
        .filter(|entry| text(entry, "evaluatorId").starts_with(BUILTIN_PREFIX))
    {
        assert_eq!(
            (instant(entry, "createdAt"), instant(entry, "updatedAt")),
            (created_at, updated_at),
            "case {case:?}: another store reports the same instants, got {entry}"
        );
    }

    // An evaluator this account creates is stamped by the clock, and the catalog was published
    // and revised before this run: neither instant is a clock read this run took.
    let created = send(
        &router,
        "POST",
        "/evaluators/create",
        Some(&json!({
            "evaluatorName": "clockStampedJudge",
            "evaluatorConfig": {"codeBased": {"lambdaConfig": {
                "lambdaArn": "arn:aws:lambda:us-east-1:000000000000:function:evaluatorJudge",
                "lambdaTimeoutInSeconds": 30
            }}},
            "level": "TOOL_CALL"
        })),
    )
    .await;
    assert_eq!(
        created.0, 202,
        "setup: expected HTTP 202 from CreateEvaluator, got {} ({})",
        created.0, created.1
    );
    let own = text(&created.1, "evaluatorId");
    let listed = whole_catalog(&router, case, MAX_PAGE_SIZE).await;
    let own_entry = listed
        .iter()
        .find(|entry| text(entry, "evaluatorId") == own)
        .unwrap_or_else(|| panic!("case {case:?}: the account's own evaluator is listed"));
    assert!(
        updated_at < instant(own_entry, "createdAt"),
        "case {case:?}: expected the catalog's instants to precede an evaluator this run \
         created, got {updated_at} against {}",
        instant(own_entry, "createdAt")
    );
}

/// The catalog pages by `maxResults` like every other listing of this service: each page holds
/// at most what was asked for, a token comes back only while entries are left, and walking the
/// pages reports each entry exactly once.
#[tokio::test]
async fn the_catalog_pages_by_max_results() {
    let router = router();
    let whole: Vec<String> = whole_catalog(&router, "the whole catalog", MAX_PAGE_SIZE)
        .await
        .iter()
        .map(|entry| text(entry, "evaluatorId"))
        .collect();
    assert!(
        whole.len() > 1,
        "the catalog must hold more than one entry for paging to be observable, got {whole:?}"
    );

    // Page sizes inside `maxResults`'s modelled range 1..100: the smallest, one that splits
    // the catalog, and one larger than the catalog itself.
    for page_size in [1, whole.len().div_ceil(2), MAX_PAGE_SIZE] {
        let case = format!("a page size of {page_size}");
        let (status, body) = list(&router, &format!("?maxResults={page_size}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from ListEvaluators, got {status} ({body})"
        );
        assert!(
            entries(&body).len() <= page_size,
            "case {case:?}: expected at most {page_size} entries on a page, got {body}"
        );
        assert_eq!(
            body.get("nextToken").is_some(),
            whole.len() > entries(&body).len(),
            "case {case:?}: expected a nextToken only while entries are left, got {body}"
        );

        let walked: Vec<String> = whole_catalog(&router, &case, page_size)
            .await
            .iter()
            .map(|entry| text(entry, "evaluatorId"))
            .collect();
        assert_eq!(
            walked, whole,
            "case {case:?}: expected the pages to report every entry exactly once, in one order"
        );
    }
}
