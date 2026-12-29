// SPDX-License-Identifier: CC0-1.0

//! In WHICH ORDER a listing ADDRESSED BY a resource ARN decides every refusal it can
//! decide, when one request is at fault in several of them at once.
//!
//! The rule, over the class these rows span: each step is decided from what the steps in
//! front of it did not need, so the FIRST fault of the chain answers, whatever the request
//! is also at fault in —
//!
//! 1. the addressing member's ARN GRAMMAR — a value outside it names no resource, so
//!    nothing can be read off it: 400 `ValidationException`, worded as that member's class
//!    words it;
//! 2. the ACCOUNT BOUNDARY — an ARN whose account field is not the caller's: 403
//!    `AccessDeniedException`, read off the ARN before anything stored under it. A member
//!    addressing an AWS-owned global resource (a policy) has no account to read, so this
//!    step does not exist for it;
//! 3. the REQUEST's OWN SHAPE — a `NextToken` in no grammar of this listing's, or (on the
//!    one listing that takes `Filters`) a filter the operation cannot apply: 400
//!    `ValidationException`, decided without reading a single record;
//! 4. EXISTENCE — a resource the store does not hold: 404 `ResourceNotFoundException` with
//!    the one not-found sentence this service states.
//!
//! The rows differ along the scoped LISTING (`ListSessions` over a team's sessions,
//! `ListResourcePolicies` over a resource's attachments, `ListPolicyVersions` over a
//! policy's versions — every listing of this service addressed by a resource ARN), along
//! WHICH step the request's earliest fault is at, along the FORM of the grammar violation
//! (a value that is no ARN at all, an ARN missing its resource field, an ARN of another
//! account carrying a character its member's pattern rejects, a policy reference that
//! already names a version), and along whether the request behind that fault is one the
//! operation can read at all — so each step is shown to answer both with and without the
//! faults of every step behind it.
//!
//! Each listing's own steps are pinned one at a time elsewhere (`session_listing.rs`,
//! `authorization_gate.rs`, `approval_team_arn_refusal_wording.rs`,
//! `pagination_token_provenance.rs`, `resource_scoped_listing_refusal_order.rs`); what is
//! under test here is the ORDER the whole chain decides them in.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the route, the URI bindings, the error envelope
//! and the HTTP status are all exercised.

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::{create_described_team, message};
use crate::approval_team_arn_refusal_wording::expected_report;
use crate::approval_team_lifecycle::{error_code, expected_arn, text, Harness, REGION};
use crate::authorization_gate::expected_denial;
use crate::pagination_token_provenance::{Kind, Listing, WIDEST_PAGE};
use crate::session_listing::list_sessions;

/// An account that is not the caller's, for the ARNs the account-boundary rows carry.
const ANOTHER_ACCOUNT: &str = "999999999999";

/// A `NextToken` in no grammar any listing of this service issues — the class
/// `pagination_token_provenance::never_a_token` spans, one row of which is enough here
/// because what these tables vary is the STEP, not the token's form.
const FOREIGN_TOKEN: &str = "not-a-token";

/// A `FilterField` token the shared enum declares and `ListSessions` does not support:
/// `Filter$FieldName` documents this operation's supported filters as `ActionName`,
/// `SessionStatus` and `InitiationTime`
/// (`smithy_query(query="doc",shape="Filter",member="FieldName")`), so this one belongs to
/// another request.
const UNSUPPORTED_FILTER_FIELD: &str = "ApprovalTeamName";

/// Whether the request behind the addressing ARN is one the operation can read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shape {
    /// Nothing this operation cannot read: the whole answer is the ARN's to decide.
    Readable,
    /// Every shape fault this listing can carry at once — a token in no grammar of its
    /// own, plus a filter it cannot apply where it takes `Filters`.
    Unreadable,
}

/// Which answer a row expects — the whole point of the table.
#[derive(Clone, Debug)]
enum Expect {
    /// Step 1: 400 `ValidationException`, worded as this member's grammar class words it.
    Grammar(String),
    /// Step 2: 403 `AccessDeniedException` naming the attempted action and the ARN.
    Account,
    /// Step 3: 400 `ValidationException` for the request's own shape.
    Shape,
    /// Step 4: 404 `ResourceNotFoundException` with the one not-found sentence.
    Existence,
    /// No fault left: the listing answers a page.
    Page,
}

/// One listing addressed by a resource ARN, with the values the rows drive it over.
struct Scoped {
    kind: Kind,
    /// The operation's name, which an authorization refusal names as `mpa:<action>`.
    action: &'static str,
    /// A resource of this listing's kind that the store HOLDS.
    held: String,
    /// A value inside the addressing member's grammar, in the caller's account, naming no
    /// resource this store holds.
    absent: String,
    /// Values outside the addressing member's grammar, each with the refusal that member's
    /// class words it with.
    malformed: Vec<(&'static str, String, String)>,
    /// A value inside the member's grammar naming another account's resource, or `None`
    /// where the addressed resource is AWS-owned and global, so there is no account field
    /// to read.
    foreign: Option<String>,
}

impl Scoped {
    /// The output member a page's records live in.
    fn member(&self) -> &'static str {
        Listing {
            kind: self.kind,
            scope_arn: String::new(),
        }
        .member()
    }
}

/// The store the table runs against, and the listings over it.
async fn fixtures() -> (Harness, Vec<Scoped>) {
    let harness = Harness::new();

    // Two teams, created but not waited into ACTIVE: no refusal of this chain depends on a
    // team's status. Each carries one attached policy, so the attachment listing over it
    // answers a page.
    let mut teams: Vec<String> = Vec::new();
    for name in ["refusal-chain-sessions", "refusal-chain-attachments"] {
        let (status, created) = create_described_team(&harness, name, 1, 1, "refusal chain").await;
        assert_eq!(
            status, 200,
            "case {name:?}: creating the fixture team returned {status} with {created:?}"
        );
        teams.push(text(&created, "Arn"));
    }

    // The catalog entries `Harness` records (`MPAApprovalTeamPolicy<n>`), and a name it
    // records none under.
    let held_policy = state::policy_arn("IdentityCenter", "MPAApprovalTeamPolicy2");
    let absent_policy = state::policy_arn("IdentityCenter", "NeverSeeded");

    let scoped = vec![
        Scoped {
            kind: Kind::Sessions,
            action: "ListSessions",
            held: teams[0].clone(),
            absent: expected_arn("refusal-chain-no-such-team"),
            // `ListSessions$ApprovalTeamArn` targets `ApprovalTeamArn`, whose own
            // `@pattern` a violation is REPORTED against, naming the member.
            malformed: vec![
                (
                    "a value that is no ARN at all",
                    "not-an-arn-at-all".to_string(),
                    expected_report("approvalTeamArn", "not-an-arn-at-all"),
                ),
                (
                    "an ARN of another account carrying a character the pattern rejects",
                    malformed_foreign_team_arn(),
                    expected_report("approvalTeamArn", &malformed_foreign_team_arn()),
                ),
            ],
            foreign: Some(foreign_team_arn("refusal-chain-elsewhere")),
        },
        Scoped {
            kind: Kind::ResourcePolicies,
            action: "ListResourcePolicies",
            held: teams[1].clone(),
            absent: expected_arn("refusal-chain-no-such-resource"),
            // `ResourceArn` is a bare `String`, so its grammar is that the value is an ARN
            // at all, and a violation is the one fixed sentence this service states.
            malformed: vec![
                (
                    "a value that is no ARN at all",
                    "not-an-arn-at-all".to_string(),
                    state::INVALID_ARN_MESSAGE.to_string(),
                ),
                (
                    "an ARN of another account with no resource field",
                    format!("arn:aws:mpa:{REGION}:{ANOTHER_ACCOUNT}:"),
                    state::INVALID_ARN_MESSAGE.to_string(),
                ),
            ],
            foreign: Some(foreign_team_arn("refusal-chain-elsewhere")),
        },
        Scoped {
            kind: Kind::PolicyVersions,
            action: "ListPolicyVersions",
            held: held_policy.clone(),
            absent: absent_policy,
            malformed: vec![
                (
                    "a value that is no ARN at all",
                    "not-an-arn-at-all".to_string(),
                    state::INVALID_ARN_MESSAGE.to_string(),
                ),
                (
                    // `ListPolicyVersions$PolicyArn` names the policy whose versions are
                    // listed, so a reference that already names one version is outside its
                    // grammar — even when the catalog holds that very policy.
                    "a reference that already names a version of a policy the catalog holds",
                    format!("{held_policy}/$DEFAULT"),
                    state::INVALID_ARN_MESSAGE.to_string(),
                ),
            ],
            // A policy and its versions are AWS-owned and global: the ARN carries no
            // account, so this listing has no account boundary to decide.
            foreign: None,
        },
    ];
    (harness, scoped)
}

/// A well-formed approval-team ARN in an account that is not the caller's.
fn foreign_team_arn(name: &str) -> String {
    format!("arn:aws:mpa:{REGION}:{ANOTHER_ACCOUNT}:approval-team/{name}")
}

/// An approval-team ARN that is BOTH outside the member's `@pattern` (its team name
/// carries a character outside `[a-zA-Z0-9._-]`) and in another account, so the row shows
/// which of the two steps answers.
fn malformed_foreign_team_arn() -> String {
    format!("{}!", foreign_team_arn("refusal-chain-elsewhere"))
}

/// The messages a request the operation cannot READ may be refused with: the one token
/// sentence, and — where the listing takes `Filters` — the report for the filter it was
/// handed. Both are step 3; which of the two answers is this listing's own business.
fn shape_messages(kind: Kind) -> Vec<String> {
    let mut messages = vec![state::FOREIGN_NEXT_TOKEN_MESSAGE.to_string()];
    if kind == Kind::Sessions {
        messages.push(format!(
            "Filters[0].FieldName '{UNSUPPORTED_FILTER_FIELD}' is not a filter ListSessions \
             supports; the supported filters are ActionName, SessionStatus, InitiationTime."
        ));
    }
    messages
}

/// One call of `scoped`'s listing over `arn`, with `MaxResults` and `NextToken` bound the
/// way that operation binds them and the shape faults `shape` asks for.
async fn call(harness: &Harness, scoped: &Scoped, arn: &str, shape: Shape) -> (u16, Value) {
    let token = match shape {
        Shape::Readable => None,
        Shape::Unreadable => Some(FOREIGN_TOKEN),
    };
    match scoped.kind {
        // `ListSessions` binds every member but the ARN to the body, and is the one
        // listing of the three that takes `Filters`.
        Kind::Sessions => {
            let mut body = json!({ "MaxResults": WIDEST_PAGE });
            if let Some(next) = token {
                body["NextToken"] = json!(next);
                body["Filters"] = json!([{
                    "FieldName": UNSUPPORTED_FILTER_FIELD,
                    "Operator": "EQ",
                    "Value": "anything",
                }]);
            }
            list_sessions(harness, arn, body).await
        }
        kind => {
            Listing {
                kind,
                scope_arn: arn.to_string(),
            }
            .page(harness, WIDEST_PAGE, token)
            .await
        }
    }
}

/// Assert that the step `expect` names is the one that answered.
fn assert_answer(
    case: &str,
    scoped: &Scoped,
    arn: &str,
    expect: &Expect,
    status: u16,
    body: &Value,
) {
    match expect {
        Expect::Grammar(report) => {
            assert_eq!(
                (status, error_code(body).as_str(), message(body).as_str()),
                (400, "ValidationException", report.as_str()),
                "case {case:?}: expected the grammar refusal, got {status} with {body:?}"
            );
        }
        Expect::Account => {
            assert_eq!(
                (status, error_code(body).as_str(), message(body).as_str()),
                (
                    403,
                    "AccessDeniedException",
                    expected_denial(scoped.action, arn).as_str()
                ),
                "case {case:?}: expected the account refusal, got {status} with {body:?}"
            );
        }
        Expect::Shape => {
            let admissible = shape_messages(scoped.kind);
            assert_eq!(
                (status, error_code(body).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the request-shape refusal, got {status} with {body:?}"
            );
            assert!(
                admissible.contains(&message(body)),
                "case {case:?}: expected one of {admissible:?}, got {:?}",
                message(body)
            );
        }
        Expect::Existence => {
            assert_eq!(
                (status, error_code(body).as_str(), message(body).as_str()),
                (
                    404,
                    "ResourceNotFoundException",
                    state::RESOURCE_NOT_FOUND_MESSAGE
                ),
                "case {case:?}: expected the existence refusal, got {status} with {body:?}"
            );
        }
        Expect::Page => {
            assert_eq!(
                status, 200,
                "case {case:?}: expected a page, got {status} with {body:?}"
            );
            assert!(
                body.get(scoped.member()).is_some(),
                "case {case:?}: the page reports no {} member: {body:?}",
                scoped.member()
            );
        }
    }
}

/// Every row one listing is driven over: the value its addressing member carries, the
/// shape of the request behind it, and the step the chain must answer with.
fn rows(scoped: &Scoped) -> Vec<(String, String, Shape, Expect)> {
    let mut rows: Vec<(String, String, Shape, Expect)> = Vec::new();

    // Step 1 answers whatever is behind it: with every later fault the request can carry,
    // and with none of them.
    for (row, value, report) in &scoped.malformed {
        for shape in [Shape::Unreadable, Shape::Readable] {
            rows.push((
                format!("{row}, {shape:?} request"),
                value.clone(),
                shape,
                Expect::Grammar(report.clone()),
            ));
        }
    }

    // Step 2, where the member has an account to read: ahead of the request's shape and
    // ahead of what is stored under the ARN.
    if let Some(foreign) = &scoped.foreign {
        for shape in [Shape::Unreadable, Shape::Readable] {
            rows.push((
                format!("another account's resource, {shape:?} request"),
                foreign.clone(),
                shape,
                Expect::Account,
            ));
        }
    }

    // Step 3: ahead of existence, and the same answer whether or not the resource is
    // there.
    rows.push((
        "a resource the store does not hold, Unreadable request".to_string(),
        scoped.absent.clone(),
        Shape::Unreadable,
        Expect::Shape,
    ));
    rows.push((
        "a resource the store holds, Unreadable request".to_string(),
        scoped.held.clone(),
        Shape::Unreadable,
        Expect::Shape,
    ));

    // Step 4, and the control that the chain refuses nothing once no step is at fault.
    rows.push((
        "a resource the store does not hold, Readable request".to_string(),
        scoped.absent.clone(),
        Shape::Readable,
        Expect::Existence,
    ));
    rows.push((
        "a resource the store holds, Readable request".to_string(),
        scoped.held.clone(),
        Shape::Readable,
        Expect::Page,
    ));
    rows
}

/// A request at fault in several steps of the chain is answered by the FIRST of them, and
/// the step that answers is the same for every listing addressed by a resource ARN.
#[tokio::test]
async fn an_addressed_listing_answers_the_first_step_of_its_refusal_chain() {
    let (harness, scoped) = fixtures().await;

    for listing in &scoped {
        for (row, arn, shape, expect) in rows(listing) {
            let case = format!("{} / {row}", listing.action);
            let (status, body) = call(&harness, listing, &arn, shape).await;
            assert_answer(&case, listing, &arn, &expect, status, &body);
        }
    }
}
