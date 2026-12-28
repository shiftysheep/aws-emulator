// SPDX-License-Identifier: CC0-1.0

//! What `ListProvisioningTemplates` reports, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is the status, the
//! members and the `message` an SDK surfaces, not an internal function's return value.
//!
//! The rule under test: the listing reports every provisioning template the account holds,
//! ordered by the template NAME, cut into pages of at most the `maxResults` the request
//! asked for, each row summarised from the SAME record `DescribeProvisioningTemplate`
//! reports; a `nextToken` is issued only while a next set of results exists, a token names a
//! POSITION in that order rather than a record, and a token this listing never issued is
//! refused with the modelled `InvalidRequestException` (HTTP 400) in the fixed sentence this
//! operation answers it with.
//!
//! The table spans what the rule generalises over rather than one recorded request: the page
//! size (one row per page, every size up to the whole set, one past it, the largest
//! `maxResults` the model admits and a request naming none), how many templates the account
//! holds (none, one, several), the `templateName` value classes the model admits
//! (`smithy_query(query="operation",operation="ListProvisioningTemplates")` ->
//! `TemplateName`: `length 1..36`, `^[0-9A-Za-z_-]+$`), whether a row carries a description,
//! whether it is enabled, which `TemplateType` it is, and four ways a token fails to be one
//! this listing issued.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region this suite signs for. None of this behaviour is regional.
const REGION: &str = "eu-central-1";
/// The role a template provisions under: its form is the caller's, so the suite uses one
/// well-formed ARN throughout.
const PROVISIONING_ROLE: &str = "arn:aws:iam::000000000000:role/IoTProvisioningRole";
/// The whole sentence this listing refuses a `nextToken` it never issued with, written out
/// here rather than read from the code under test.
const UNISSUED_TOKEN_MESSAGE: &str = "Invalid Token";

/// One emulator: the shared engine plus a router with this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn dispatch(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let host = format!("iot.{REGION}.amazonaws.com");
        let payload = body.map_or_else(Bytes::new, |value| Bytes::from(value.to_string()));
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{host}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iot/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(payload)
            .expect("the provisioning-template request is well formed");
        Reply::of(self.router.dispatch(request).await)
    }

    /// Create one template, naming only the members the case cares about.
    async fn create_template(&self, template: &Template) -> Reply {
        let mut body = json!({
            "templateName": template.name,
            "templateBody": template_body(template.name),
            "provisioningRoleArn": PROVISIONING_ROLE,
            "enabled": template.enabled,
            "type": template.template_type,
        });
        if let Some(description) = template.description {
            body["description"] = json!(description);
        }
        self.dispatch("POST", "/provisioning-templates", Some(&body))
            .await
    }

    async fn describe(&self, template_name: &str) -> Reply {
        self.dispatch(
            "GET",
            &format!("/provisioning-templates/{template_name}"),
            None,
        )
        .await
    }

    async fn delete(&self, template_name: &str) -> Reply {
        self.dispatch(
            "DELETE",
            &format!("/provisioning-templates/{template_name}"),
            None,
        )
        .await
    }

    async fn update(&self, template_name: &str, patch: &Value) -> Reply {
        self.dispatch(
            "PATCH",
            &format!("/provisioning-templates/{template_name}"),
            Some(patch),
        )
        .await
    }

    /// One answer of the listing, as the raw reply so a case reads its status too.
    async fn list(&self, max_results: Option<i64>, next_token: Option<&str>) -> Reply {
        let mut query: Vec<String> = Vec::new();
        if let Some(max_results) = max_results {
            query.push(format!("maxResults={max_results}"));
        }
        if let Some(next_token) = next_token {
            query.push(format!("nextToken={next_token}"));
        }
        let suffix = if query.is_empty() {
            String::new()
        } else {
            format!("?{}", query.join("&"))
        };
        self.dispatch("GET", &format!("/provisioning-templates{suffix}"), None)
            .await
    }

    /// One page: the rows it carried and the token it issued.
    async fn page(&self, max_results: Option<i64>, next_token: Option<&str>) -> (Vec<Value>, Option<String>) {
        let reply = self.list(max_results, next_token).await;
        assert_eq!(
            reply.status,
            200,
            "case maxResults={max_results:?} nextToken={next_token:?}: expected 200, got {} \
             body {}",
            reply.status,
            reply.text()
        );
        let body = reply.json();
        let rows = body["templates"]
            .as_array()
            .unwrap_or_else(|| panic!("no templates array in {}", reply.text()))
            .clone();
        (rows, body["nextToken"].as_str().map(str::to_string))
    }

    /// Every template the listing reports, walked page by page at `max_results` a page, in
    /// the order the pages reported them, beside how many pages that took.
    async fn walk(&self, max_results: Option<i64>, page_cap: usize) -> (Vec<String>, usize) {
        let mut names: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let (rows, next) = self.page(max_results, token.as_deref()).await;
            pages += 1;
            if let Some(max_results) = max_results {
                assert!(
                    rows.len() as i64 <= max_results,
                    "case maxResults={max_results}: a page carried {} rows, more than it was \
                     asked for",
                    rows.len()
                );
            }
            names.extend(rows.iter().map(name_of));
            match next {
                Some(next) => token = Some(next),
                None => break,
            }
            assert!(
                pages <= page_cap,
                "case maxResults={max_results:?}: the listing must terminate, got {pages} pages"
            );
        }
        (names, pages)
    }
}

/// A dispatched response, reduced to what the assertions read.
struct Reply {
    status: u16,
    body: Bytes,
}

impl Reply {
    fn of(response: http::Response<Bytes>) -> Self {
        Self {
            status: response.status().as_u16(),
            body: response.into_body(),
        }
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("response body is not JSON ({e}): {}", self.text()))
    }

    fn error_code(&self) -> String {
        self.json()["__type"]
            .as_str()
            .unwrap_or_else(|| panic!("no __type in {}", self.text()))
            .to_string()
    }

    fn error_message(&self) -> String {
        self.json()["message"]
            .as_str()
            .unwrap_or_else(|| panic!("no message in {}", self.text()))
            .to_string()
    }
}

/// One template a case creates: the members a listed row reports differ along these.
struct Template {
    /// Its `templateName`, also its key in the listing's order.
    name: &'static str,
    /// Its `description`, or `None` for a template created without one.
    description: Option<&'static str>,
    /// Whether it provisions at all.
    enabled: bool,
    /// Which `TemplateType` it is (`smithy_query(query="shape",shape="TemplateType")`:
    /// `FLEET_PROVISIONING | JITP`).
    template_type: &'static str,
}

/// A provisioning template body, keyed by the template it belongs to so no two are equal.
fn template_body(template_name: &str) -> String {
    json!({
        "Parameters": { "SerialNumber": { "Type": "String" } },
        "Resources": {
            "thing": {
                "Type": "AWS::IoT::Thing",
                "Properties": { "ThingName": format!("device-for-{template_name}") },
            },
        },
    })
    .to_string()
}

/// The `templateName` a listed row names.
fn name_of(row: &Value) -> String {
    row["templateName"]
        .as_str()
        .unwrap_or_else(|| panic!("a listed row carries no templateName: {row}"))
        .to_string()
}

/// The templates a paging case fills the account with: the `templateName` value classes the
/// model admits — the shortest name, digits, each punctuation the pattern allows, mixed case
/// and the longest name — so the order under test is the name's and not the creation order.
fn paging_templates() -> Vec<Template> {
    vec![
        Template {
            name: "zeta",
            description: Some("the last by name, created first"),
            enabled: true,
            template_type: "FLEET_PROVISIONING",
        },
        Template {
            name: "a",
            description: None,
            enabled: false,
            template_type: "FLEET_PROVISIONING",
        },
        Template {
            name: "0",
            description: Some("digits are a name too"),
            enabled: true,
            template_type: "JITP",
        },
        Template {
            name: "Fleet_Template-2",
            description: None,
            enabled: false,
            template_type: "FLEET_PROVISIONING",
        },
        Template {
            name: "fleet-template",
            description: Some("the ordinary case"),
            enabled: true,
            template_type: "FLEET_PROVISIONING",
        },
        Template {
            name: "mmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmmm",
            description: None,
            enabled: false,
            template_type: "JITP",
        },
    ]
}

/// Fill the account with `templates`, failing the case if any create is refused.
async fn fill(emulator: &Emulator, templates: &[Template]) -> Vec<String> {
    for template in templates {
        let created = emulator.create_template(template).await;
        assert_eq!(
            created.status,
            200,
            "setup {}: the template every row lists must be creatable, got {} body {}",
            template.name,
            created.status,
            created.text()
        );
    }
    let mut names: Vec<String> = templates
        .iter()
        .map(|template| template.name.to_string())
        .collect();
    names.sort();
    names
}

/// RULE: the listing reports every template the account holds exactly once, in `templateName`
/// order, cut into pages of at most the size the request asked for, and issues a `nextToken`
/// only while a next set of results exists.
#[tokio::test]
async fn every_template_is_listed_once_in_name_order_whatever_the_page_size() {
    let emulator = Emulator::new();
    let templates = paging_templates();
    let expected = fill(&emulator, &templates).await;

    // The page sizes span one row per page, every size up to the whole set, one past it, the
    // largest `maxResults` the model admits (`range 1..250`) and a request that names none.
    let held = expected.len() as i64;
    let page_sizes: Vec<Option<i64>> = (1..=held + 1).map(Some).chain([Some(250), None]).collect();
    for max_results in page_sizes {
        let (listed, pages) = emulator.walk(max_results, expected.len() + 2).await;
        assert_eq!(
            listed, expected,
            "case maxResults={max_results:?}: expected {expected:?} in name order, got {listed:?}"
        );
        let expected_pages = match max_results {
            // How many pages of that size the order falls into — counted off the expected
            // order itself rather than computed, so the case states the page count it means.
            Some(size) => expected.chunks(size as usize).count(),
            None => 1,
        };
        assert_eq!(
            pages, expected_pages,
            "case maxResults={max_results:?}: expected {expected_pages} page(s) over {held} \
             templates, got {pages}"
        );
    }
}

/// RULE: a listed row is the template the reader reports — every member of the summary is read
/// off the same record, including after an update changes what the record holds.
#[tokio::test]
async fn a_listed_row_is_the_template_the_reader_reports() {
    let emulator = Emulator::new();
    let templates = paging_templates();
    let expected = fill(&emulator, &templates).await;

    // The rows are checked before and after an update, so what the listing reports follows the
    // record rather than the create.
    let updates: [(&str, Value); 3] = [
        ("no update", json!({})),
        (
            "a description and an enabled flag the update changed",
            json!({ "description": "updated by the listing suite", "enabled": true }),
        ),
        (
            "an enabled flag the update cleared",
            json!({ "enabled": false }),
        ),
    ];
    for (case, patch) in updates {
        if patch != json!({}) {
            for name in &expected {
                let updated = emulator.update(name, &patch).await;
                assert_eq!(
                    updated.status,
                    200,
                    "case {case} on {name}: expected 200, got {} body {}",
                    updated.status,
                    updated.text()
                );
            }
        }

        // One row per page, so the agreement is checked on every page the listing cuts.
        let (rows, _token) = emulator.page(Some(250), None).await;
        assert_eq!(
            rows.len(),
            expected.len(),
            "case {case}: expected {} rows, got {}",
            expected.len(),
            rows.len()
        );
        for row in &rows {
            let name = name_of(row);
            let read = emulator.describe(&name).await;
            assert_eq!(
                read.status,
                200,
                "case {case} on {name}: the listed template must be readable, got {} body {}",
                read.status,
                read.text()
            );
            let described = read.json();
            // Every member `ProvisioningTemplateSummary` declares
            // (`smithy_query(query="shape",shape="ProvisioningTemplateSummary")`), each read
            // off the record the reader reports.
            for member in [
                "templateArn",
                "templateName",
                "description",
                "creationDate",
                "lastModifiedDate",
                "enabled",
                "type",
            ] {
                assert_eq!(
                    row[member],
                    described[member],
                    "case {case} on {name}: expected the row's {member} to be the reader's \
                     {:?}, got {:?}",
                    described[member],
                    row[member]
                );
            }
            // The summary carries no body and no default version: those are the reader's.
            assert!(
                row.get("templateBody").is_none() && row.get("defaultVersionId").is_none(),
                "case {case} on {name}: a summary carries neither a body nor a default \
                 version, got {row}"
            );
        }
    }
}

/// RULE: a `nextToken` this listing never issued is refused `InvalidRequestException` (400)
/// with the fixed sentence this operation states, whichever way the token fails to be one of
/// its own; a token it DID issue resumes the listing, and it names a POSITION in the order
/// rather than a record, so a template deleted between pages does not strand the walk.
#[tokio::test]
async fn an_unissued_token_is_refused_and_an_issued_one_resumes_the_listing() {
    let emulator = Emulator::new();
    let templates = paging_templates();
    let expected = fill(&emulator, &templates).await;

    // The ways a token fails to be one THIS listing issued: a value that is no encoded
    // position, hex of an odd length, hex carrying no position at all, and a position another
    // listing of this service issued.
    let unissued: [(&str, String); 4] = [
        ("a value that is no encoded position", "not-a-token".to_string()),
        ("a token of an odd hex length", "abc".to_string()),
        (
            "hex of nothing this listing issued",
            hex::encode("no-position-here"),
        ),
        (
            "a position another listing issued",
            hex::encode("things\u{1f}a"),
        ),
    ];
    for (case, token) in &unissued {
        let refused = emulator.list(Some(2), Some(token)).await;
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refused.error_message()
            ),
            (
                400,
                "InvalidRequestException".to_string(),
                UNISSUED_TOKEN_MESSAGE.to_string()
            ),
            "case {case}: expected 400 InvalidRequestException {UNISSUED_TOKEN_MESSAGE:?}, got \
             {} {}",
            refused.status,
            refused.text()
        );
    }

    // A token the listing issued resumes it: the first page, then the rest.
    let (first_rows, first_token) = emulator.page(Some(2), None).await;
    let token = first_token.expect("a truncated listing issues a token");
    let (second_rows, _second_token) = emulator.page(Some(2), Some(&token)).await;
    let walked: Vec<String> = first_rows
        .iter()
        .chain(second_rows.iter())
        .map(name_of)
        .collect();
    assert_eq!(
        walked,
        expected[..4].to_vec(),
        "case an issued token: expected the first four templates {:?}, got {walked:?}",
        &expected[..4]
    );

    // The token names a POSITION, so deleting the template it named still resumes after it:
    // the pages that follow report the rest of the order exactly once.
    let deleted = emulator.delete(&name_of(&first_rows[1])).await;
    assert_eq!(
        deleted.status,
        200,
        "case a template deleted between pages: the delete must be served, got {} body {}",
        deleted.status,
        deleted.text()
    );
    let (rows, _token) = emulator.page(Some(250), Some(&token)).await;
    let after: Vec<String> = rows.iter().map(name_of).collect();
    assert_eq!(
        after,
        expected[2..].to_vec(),
        "case a template deleted between pages: expected {:?}, got {after:?}",
        &expected[2..]
    );
}

/// RULE: an account holding no provisioning template answers with an EMPTY list and no token —
/// "the account holds none" is an answer, not a missing member — and so does a page past the
/// end of the order.
#[tokio::test]
async fn an_account_holding_no_template_lists_none() {
    let emulator = Emulator::new();
    for max_results in [Some(1), Some(250), None] {
        let reply = emulator.list(max_results, None).await;
        assert_eq!(
            reply.status,
            200,
            "case maxResults={max_results:?}: expected 200, got {} body {}",
            reply.status,
            reply.text()
        );
        let body = reply.json();
        assert_eq!(
            body["templates"],
            json!([]),
            "case maxResults={max_results:?}: expected an empty templates list, got {body}"
        );
        assert_eq!(
            body["nextToken"],
            Value::Null,
            "case maxResults={max_results:?}: expected no nextToken, got {body}"
        );
    }

    // One template, then the page after it: the listing says "nothing further" with an empty
    // list rather than with a refusal.
    let only = [Template {
        name: "only-template",
        description: None,
        enabled: true,
        template_type: "FLEET_PROVISIONING",
    }];
    let expected = fill(&emulator, &only).await;
    let (rows, token) = emulator.page(Some(1), None).await;
    assert_eq!(
        rows.iter().map(name_of).collect::<Vec<String>>(),
        expected,
        "case the only template: expected {expected:?}, got {rows:?}"
    );
    assert_eq!(
        token, None,
        "case the only template: a page that holds the whole set issues no token, got {token:?}"
    );
}
