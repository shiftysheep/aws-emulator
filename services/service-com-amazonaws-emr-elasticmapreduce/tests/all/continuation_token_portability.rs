// SPDX-License-Identifier: CC0-1.0

//! What a client may carry a continuation token through, end to end over the wire.
//!
//! THE RULE: an opaque continuation token this service hands a caller back — the release
//! catalog's `NextToken` and a listing's `Marker` that is not a resource id — is rendered in
//! base64's URL-SAFE alphabet with its padding: its characters are `[A-Za-z0-9_-]` followed by
//! up to two `=`, so its length is a whole number of base64 quanta and nothing in it has to be
//! escaped in a URL path or query position, and it opens under a URL-safe decoder. A token
//! rendered in the standard alphabet carries `+` and `/`, which a percent-decoding hop turns
//! into a space and a path separator, so a client forwarding it corrupts it and a client
//! decoding it with a URL-safe decoder raises instead of paging. The other half of the rule is
//! that the token is a RESUME POINT: the listing that minted it carries on from there.
//!
//! The rows span what the rule generalises over: WHICH listing minted the token (the sealed
//! release-catalog `NextToken` and the bootstrap-action `Marker`, the two tokens of this
//! service that are opaque blobs rather than resource ids), the page size and filters the walk
//! was made under, how far into a listing the token resumes, and — for the walked listings —
//! every token the walk hands back rather than only the first.
//!
//! The alphabet is asserted of the bytes a CLIENT receives, so it pins the rendering the
//! operations really serve; the codec's own reading of those bytes is the concern of the unit
//! tests beside it (`state::release_label_tokens`).
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/job_flow_lifecycle.rs` owns, so these are the same
//! bytes an SDK client sends.

use serde_json::{json, Value};
use service_com_amazonaws_emr_elasticmapreduce::state::LIST_BOOTSTRAP_ACTIONS_PAGE_SIZE;

use crate::job_flow_lifecycle::{at, kept_alive_request, Emr};

/// How many base64 characters encode one quantum, which a PADDED token is a whole number of.
const BASE64_QUANTUM: usize = 4;

/// The characters base64's URL-safe alphabet draws a token from, in the order they may appear:
/// the alphabet itself, then the padding.
fn is_url_safe_alphabet(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '-' || character == '_'
}

/// Both halves of the rendering, and that the token opens under a URL-safe decoder: asserted
/// of one token as a client receives it.
fn assert_portable_token(case: &str, token: &str) {
    assert!(
        !token.is_empty(),
        "case {case:?}: a listing that pages must hand back a token"
    );
    let body = token.trim_end_matches('=');
    let padding = token.len() - body.len();
    assert!(
        body.chars().all(is_url_safe_alphabet),
        "case {case:?}: expected the URL-safe alphabet, got {token:?}"
    );
    assert!(
        padding <= 2,
        "case {case:?}: expected at most two padding characters, got {padding} in {token:?}"
    );
    assert!(
        token.len().is_multiple_of(BASE64_QUANTUM),
        "case {case:?}: expected a padded token, got {token:?} of {} characters",
        token.len()
    );
    let opened = ::base64::Engine::decode(&::base64::engine::general_purpose::URL_SAFE, token);
    let opened = opened.unwrap_or_else(|error| {
        panic!("case {case:?}: a URL-safe decoder must open {token:?}, got {error}")
    });
    assert!(
        !opened.is_empty(),
        "case {case:?}: the token {token:?} must carry the position it resumes at"
    );
}

/// The labels one `ListReleaseLabels` call reports, and the token it answered with.
async fn release_page(emr: &Emr, case: &str, request: Value) -> (Vec<String>, Option<String>) {
    let out = emr.ok("ListReleaseLabels", request).await;
    let labels = at(&out, &["ReleaseLabels"])
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ReleaseLabels list, got {out}"))
        .iter()
        .map(|label| {
            label
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: every label is a string, got {out}"))
                .to_string()
        })
        .collect();
    let token = at(&out, &["NextToken"]).as_str().map(str::to_string);
    (labels, token)
}

/// THE RULE on the release catalog's `NextToken`: every token a walk of the catalog hands back
/// is padded URL-safe base64, and each one resumes the walk after the page that minted it.
///
/// The rows span the page sizes a caller may ask for — the published minimum of
/// `MaxResultsNumber` (1) and sizes that do and do not divide the catalog evenly — and the
/// filter pairs a walk is made under, since the token is sealed over the filters as well as the
/// position. Each row is WALKED to the end, so the rule is asserted of every token the listing
/// mints under it and not only of the first.
#[tokio::test]
async fn every_release_catalog_token_is_padded_url_safe_base64_and_resumes_the_walk() {
    let emr = Emr::new();

    // (what the walk is, the request it is made with)
    let rows: Vec<(String, Value)> = vec![
        ("the whole catalog a label at a time".to_string(), json!({ "MaxResults": 1 })),
        ("the whole catalog two at a time".to_string(), json!({ "MaxResults": 2 })),
        ("the whole catalog three at a time".to_string(), json!({ "MaxResults": 3 })),
        ("the whole catalog seven at a time".to_string(), json!({ "MaxResults": 7 })),
        (
            "a prefix-filtered walk a label at a time".to_string(),
            json!({ "Filters": { "Prefix": "emr-6" }, "MaxResults": 1 }),
        ),
        (
            "a prefix-filtered walk two at a time".to_string(),
            json!({ "Filters": { "Prefix": "emr-5" }, "MaxResults": 2 }),
        ),
        (
            "an application-filtered walk a label at a time".to_string(),
            json!({ "Filters": { "Application": "spark" }, "MaxResults": 1 }),
        ),
    ];

    for (case, request) in &rows {
        let mut seen: Vec<String> = Vec::new();
        let mut tokens = 0_usize;
        let mut token: Option<String> = None;
        loop {
            let mut page = request.clone();
            if let Some(token) = token.as_deref() {
                page["NextToken"] = json!(token);
            }
            let resumed_after = seen.last().cloned();
            let (labels, next) = release_page(&emr, case, page).await;
            // A page a token resumed reports labels NO earlier page reported: the token is a
            // position in the listing, which is what makes it worth carrying.
            for label in &labels {
                assert!(
                    !seen.contains(label),
                    "case {case:?}: the page after {resumed_after:?} must carry on from there, \
                     got {label:?} again"
                );
            }
            seen.extend(labels.iter().cloned());
            match next {
                Some(next) => {
                    tokens += 1;
                    assert_portable_token(case, &next);
                    token = Some(next);
                }
                None => break,
            }
            assert!(
                tokens <= 1_000,
                "case {case:?}: the walk must terminate, got {tokens} tokens"
            );
        }
        assert!(
            tokens > 0,
            "case {case:?}: the walk must have paged at least once, got {} labels in one page",
            seen.len()
        );
    }
}

/// One `BootstrapActionConfig` as `RunJobFlow` takes it, named and pathed by its position in
/// the launch's list.
fn bootstrap_action(index: usize) -> Value {
    json!({
        "Name": format!("action-{index}"),
        "ScriptBootstrapAction": { "Path": format!("s3://scripts/{index}.sh") },
    })
}

/// THE RULE on a listing whose `Marker` is an opaque blob rather than a resource id: the
/// bootstrap-action listing's marker is padded URL-safe base64 too, and it resumes that
/// cluster's listing where the page stopped.
///
/// The rows span how far the token resumes into the listing — a launch one action past a page,
/// one a few past it, and one past TWO pages, so a walk hands back more than one token — and
/// every marker of each walk is asserted, not only the first.
#[tokio::test]
async fn every_bootstrap_action_marker_is_padded_url_safe_base64_and_resumes_the_listing() {
    let emr = Emr::new();

    for past_a_page in [1_usize, 3, LIST_BOOTSTRAP_ACTIONS_PAGE_SIZE + 1] {
        let count = LIST_BOOTSTRAP_ACTIONS_PAGE_SIZE + past_a_page;
        let case = format!("a cluster launched with {count} bootstrap actions");
        let actions: Vec<Value> = (0..count).map(bootstrap_action).collect();
        let mut launch = kept_alive_request(&format!("marker-{count}"));
        launch["BootstrapActions"] = json!(actions);
        let cluster_id = emr.run_job_flow(launch).await;

        let mut reported: Vec<String> = Vec::new();
        let mut markers = 0_usize;
        let mut marker: Option<String> = None;
        loop {
            let mut request = json!({ "ClusterId": &cluster_id });
            if let Some(marker) = marker.as_deref() {
                request["Marker"] = json!(marker);
            }
            let page = emr.ok("ListBootstrapActions", request).await;
            let names: Vec<String> = at(&page, &["BootstrapActions"])
                .as_array()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a BootstrapActions list, got {page}")
                })
                .iter()
                .map(|action| at(action, &["Name"]).as_str().unwrap_or_default().to_string())
                .collect();
            reported.extend(names);
            match at(&page, &["Marker"]).as_str() {
                Some(next) => {
                    markers += 1;
                    assert_portable_token(&case, next);
                    marker = Some(next.to_string());
                }
                None => break,
            }
            assert!(
                markers <= 1_000,
                "case {case:?}: the walk must terminate, got {markers} markers"
            );
        }

        // The markers really resumed the listing: the walk reports every action the launch
        // submitted, once each, in launch order.
        let submitted: Vec<String> = (0..count).map(|index| format!("action-{index}")).collect();
        assert_eq!(
            reported, submitted,
            "case {case:?}: the walk must report the launch's actions in order, got {reported:?}"
        );
        assert!(
            markers > 0,
            "case {case:?}: a listing past one page must hand back a marker"
        );
    }
}
