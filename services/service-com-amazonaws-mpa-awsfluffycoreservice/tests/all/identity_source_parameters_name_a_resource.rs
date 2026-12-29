// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FIRST refusal `CreateIdentitySource` decides from the
//! request's own content, and for the census its module header states that refusal in.
//!
//! The rule under test: `IdentitySourceParameters` is `@required`, but the single member
//! it declares, `IamIdentityCenter`, is not
//! (`smithy_query(query="shape",shape="IdentitySourceParameters")`), so a parameters
//! object that names no resource to take identities from satisfies every modelled
//! constraint, clears the framework's boundary and reaches the handler, which refuses it
//! with `ValidationException` (400) and stores nothing. An identity source IS the
//! association with that resource, so a request naming none carries no instance to
//! associate with. The second half of the same rule is the module header's: where a
//! handler's header censuses the rules it enforces beyond the modelled constraints, that
//! census lists EVERY one of them, so each bullet names a rule the handler body really
//! decides and each rule the body decides carries a bullet — the census is what a
//! maintainer diffs against the body.
//!
//! The table spans what the behavioural half generalises over: the FORM the absent member
//! takes (a parameters object with no members at all, and one that names it explicitly as
//! null — refused at the framework's own boundary, so the class earns the same status and
//! code either way and stores nothing either way), and what else the request carries beside
//! it (nothing, a `ClientToken`, `Tags` this handler accepts, a tag key it refuses, more
//! tags than a resource may carry) — including rows whose further members are refusable on
//! their own, so the table also pins that the empty parameters are refused FIRST. Each row
//! then sends the same request with the member named, which must be answered by the stored
//! record (or, where its further members break a tag rule, by that rule's own refusal).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the `POST /identity-sources` route, the JSON
//! envelope, the error envelope and the HTTP status are all exercised.
//!
//! `identity_sources.rs` already sends an empty parameters object as one row of its
//! instance-ARN table (400, `ValidationException`, nothing listed). What this suite adds is
//! the ONE sentence the whole class is refused with and the two members it names, the
//! ordering of that refusal against the tag rules, the round trip of the request once the
//! member is named, and the census the header has to state the rule in.

use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{json, Value};
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_sessions::message;
use crate::approval_team_lifecycle::{error_code, text, Harness, REGION};
use crate::rule_census_counts::census;

/// An IAM Identity Center instance ARN inside `IdcInstanceArn`'s modelled pattern
/// `^arn:.+:sso:::instance/(?:sso)?ins-[a-zA-Z0-9-.]{16}$`, so a request carrying it is
/// refused for the member it does NOT name and for nothing else.
const INSTANCE_ARN: &str = "arn:aws:sso:::instance/ssoins-1234567890abcdef";

/// The handler whose census this suite reads, relative to the crate's `src/`.
const CENSUSED_HANDLER: &str = "ops/create_identity_source.rs";

/// One row of the table: the `IdentitySourceParameters` it sends in place of one naming a
/// resource, and the members it carries beside them.
struct Case {
    case: &'static str,
    /// An `IdentitySourceParameters` object that names no `IamIdentityCenter`.
    parameters: Value,
    /// The further members the request carries.
    extra: Value,
    /// Whether those further members are accepted on their own: a row whose extras break a
    /// tag rule of this handler is still refused once the parameters DO name the resource,
    /// which is how the table pins the order the two are decided in.
    extra_is_accepted: bool,
    /// Whether the row reaches the HANDLER, and so earns its one sentence. A parameters
    /// object that names the member as an explicit null is refused by the framework's
    /// deserialize-and-validate boundary instead, which is the same status and the same
    /// code and a sentence of the boundary's own — the class is refused either way, and
    /// nothing is stored either way.
    reaches_the_handler: bool,
}

/// The rows. `Tags` carries no modelled length bound and `TagKey` no modelled pattern, so
/// every tag set below reaches the handler too.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a parameters object with no members at all",
            parameters: json!({}),
            extra: json!({}),
            extra_is_accepted: true,
            reaches_the_handler: true,
        },
        Case {
            case: "IamIdentityCenter named explicitly as null",
            parameters: json!({ "IamIdentityCenter": null }),
            extra: json!({}),
            extra_is_accepted: true,
            reaches_the_handler: false,
        },
        Case {
            case: "empty parameters beside a ClientToken",
            parameters: json!({}),
            extra: json!({ "ClientToken": "names-no-resource-0001" }),
            extra_is_accepted: true,
            reaches_the_handler: true,
        },
        Case {
            case: "empty parameters beside tags this handler accepts",
            parameters: json!({}),
            extra: json!({ "Tags": { "env": "test" } }),
            extra_is_accepted: true,
            reaches_the_handler: true,
        },
        Case {
            case: "empty parameters beside a key in the reserved tag namespace",
            parameters: json!({}),
            extra: json!({
                "Tags": tags([format!("{}owner", state::RESERVED_TAG_KEY_PREFIX)])
            }),
            extra_is_accepted: false,
            reaches_the_handler: true,
        },
        Case {
            case: "empty parameters beside more tags than a resource carries",
            parameters: json!({}),
            // One past `state::MAX_TAGS_PER_RESOURCE`, the per-resource ceiling this
            // service enforces.
            extra: json!({
                "Tags": tags(
                    (1..=state::MAX_TAGS_PER_RESOURCE + 1).map(|n| format!("key{n:03}"))
                )
            }),
            extra_is_accepted: false,
            reaches_the_handler: true,
        },
    ]
}

/// A `Tags` map carrying `keys`, each with a value of its own.
fn tags<I: IntoIterator<Item = String>>(keys: I) -> Value {
    Value::Object(
        keys.into_iter()
            .enumerate()
            .map(|(index, key)| (key, json!(format!("value{index:03}"))))
            .collect(),
    )
}

/// The `IdentitySourceParameters` that DO name the resource identities come from.
fn naming_the_resource() -> Value {
    json!({
        "IamIdentityCenter": { "InstanceArn": INSTANCE_ARN, "Region": REGION }
    })
}

/// A row's request body, with `parameters` as its `IdentitySourceParameters`.
fn request(row: &Case, parameters: Value) -> Value {
    let mut body = json!({ "IdentitySourceParameters": parameters });
    for (member, value) in row.extra.as_object().expect("an object of further members") {
        body[member.as_str()] = value.clone();
    }
    body
}

/// `POST /identity-sources` — `CreateIdentitySource`.
async fn create(harness: &Harness, body: &Value) -> (u16, Value) {
    harness
        .call("POST", "/identity-sources", Some(body.clone()))
        .await
}

/// The identity sources `ListIdentitySources` reports, as
/// `(IdentitySourceArn, the instance ARN the entry carries)`.
async fn listed(harness: &Harness, case: &str) -> Vec<(String, String)> {
    let (status, body) = harness.call("POST", "/identity-sources/?List", None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListIdentitySources returned {status} with {body:?}"
    );
    body.get("IdentitySources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|source| {
            (
                text(source, "IdentitySourceArn"),
                text(
                    &source["IdentitySourceParameters"]["IamIdentityCenter"],
                    "InstanceArn",
                ),
            )
        })
        .collect()
}

/// The clause the refusal states the rule with: the member has to NAME the resource
/// identities come from. Asserted beside the member names, so a sentence that merely
/// mentions both members without stating the rule does not pass for it.
const REFUSAL_CLAUSE: &str = "must name the resource that provides";

/// The one sentence this handler refuses a parameters object naming no resource with,
/// read off a baseline request rather than off whichever row ran first, so every row's
/// comparison holds however the table is ordered or filtered.
async fn handler_sentence() -> String {
    let harness = Harness::new();
    let (status, refused) = create(&harness, &json!({ "IdentitySourceParameters": {} })).await;
    assert_eq!(
        status, 400,
        "the baseline request must be refused, got {status} with {refused:?}"
    );
    let sentence = message(&refused);
    assert!(
        sentence.contains("IdentitySourceParameters")
            && sentence.contains("IamIdentityCenter")
            && sentence.contains(REFUSAL_CLAUSE),
        "the refusal must state the rule and name both the member that names no resource \
         and the one it has to name, got {sentence:?}"
    );
    sentence
}

/// An `IdentitySourceParameters` naming no `IamIdentityCenter` is refused with one and the
/// same `ValidationException` (400) whatever else the request carries, and stores nothing;
/// the same request naming the resource is answered out of the stored record, unless its
/// further members break a rule of their own.
#[tokio::test]
async fn parameters_that_name_no_resource_are_refused_and_store_nothing() {
    let sentence = handler_sentence().await;

    for row in cases() {
        let harness = Harness::new();
        let case = row.case;

        let (status, refused) = create(&harness, &request(&row, row.parameters.clone())).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected error code ValidationException, got {refused:?}"
        );
        let refusal = message(&refused);
        assert!(
            !refusal.is_empty(),
            "case {case:?}: the refusal carries no message: {refused:?}"
        );
        if row.reaches_the_handler {
            assert_eq!(
                refusal, sentence,
                "case {case:?}: the class is refused with one sentence, got {refusal:?}"
            );
        } else {
            // The row names a form the framework's own boundary refuses, so it must not be
            // answered by the handler's sentence: were this form ever read as an ABSENT
            // member, the row would be a handler row and is to be moved.
            assert_ne!(
                refusal, sentence,
                "case {case:?}: this form reaches the handler now and belongs with the rows \
                 that do"
            );
        }
        let stored = listed(&harness, case).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused create stored {stored:?}"
        );

        // The same request, with the parameters naming the resource.
        let (status, answered) = create(&harness, &request(&row, naming_the_resource())).await;
        if !row.extra_is_accepted {
            assert_eq!(
                status, 400,
                "case {case:?}: the further members are refusable on their own, got {status} \
                 with {answered:?}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: expected error code ValidationException, got {answered:?}"
            );
            assert_ne!(
                message(&answered),
                refusal,
                "case {case:?}: the further members earn a refusal of their OWN, so the empty \
                 parameters were the first rule decided: {answered:?}"
            );
            let stored = listed(&harness, case).await;
            assert!(
                stored.is_empty(),
                "case {case:?}: a refused create stored {stored:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: parameters naming the resource were refused: {status} with \
             {answered:?}"
        );
        let arn = text(&answered, "IdentitySourceArn");
        assert!(
            !arn.is_empty(),
            "case {case:?}: the create answered no IdentitySourceArn: {answered:?}"
        );
        assert_eq!(
            text(&answered, "IdentitySourceType"),
            state::IdentitySourceType::IamIdentityCenter.as_wire(),
            "case {case:?}: the create answered the wrong type: {answered:?}"
        );
        // Read the record back: the source the create minted is the one the listing
        // reports, carrying the instance the request named.
        let stored = listed(&harness, case).await;
        assert_eq!(
            stored,
            vec![(arn.clone(), INSTANCE_ARN.to_string())],
            "case {case:?}: the listing reports {stored:?} after a create of {arn:?}"
        );
    }
}

/// One rule of the census: the phrase its bullet states it with, and the code in the
/// handler body that decides it.
struct Rule {
    /// A phrase exactly one bullet of the census carries.
    bullet: &'static str,
    /// A fragment of the handler body that decides it, so a bullet can only be read as a
    /// rule this handler really enforces.
    body: &'static str,
    /// Whether the rule has a refusal SITE of its own in the body. The per-resource tag
    /// ceiling shares the reserved namespace's site (both come out of one gate), and the
    /// idempotency replay refuses nothing at all, so those two carry no site — and the
    /// count of the rest is held against the body's own refusal sites, which is what makes
    /// a refusal added to the body with no bullet a failure of this suite.
    own_site: bool,
}

/// Every rule `CreateIdentitySource` enforces beyond the modelled constraints, as the
/// handler body decides them: the management-account gate, the parameters that name no
/// resource, the instance ARN's grammar, the instance's Region, the two tag rules, the
/// idempotency-token replay and the store's own ceiling.
const CENSUSED_RULES: [Rule; 8] = [
    Rule {
        bullet: "restricted to its MANAGEMENT",
        body: "caller_is_management_account",
        own_site: true,
    },
    Rule {
        bullet: "is `@required`, but the single member",
        body: "iam_identity_center",
        own_site: true,
    },
    Rule {
        bullet: "InstanceArn` carries the ARN",
        body: "malformed_idc_instance_arn",
        own_site: true,
    },
    Rule {
        bullet: "names the Region the IAM Identity",
        body: "is_aws_region",
        own_site: true,
    },
    Rule {
        bullet: "namespace AWS reserves for its own tags",
        body: "create_tags_refusal",
        own_site: true,
    },
    Rule {
        bullet: "more than [`crate::state::MAX_TAGS_PER_RESOURCE`] tags",
        body: "create_tags_refusal",
        own_site: false,
    },
    Rule {
        bullet: "`ClientToken` is `@idempotencyToken`",
        body: "idempotent_create",
        own_site: false,
    },
    Rule {
        bullet: "holds at most [`crate::state::MAX_IDENTITY_SOURCES`]",
        body: "MAX_IDENTITY_SOURCES",
        own_site: true,
    },
];

/// How many sites of the handler body raise a modelled REFUSAL: every variant of this
/// operation's error enum but the server error, which guards an impossible state rather
/// than enforcing a rule on the request. The variant PATH is what is counted, so a refusal
/// whose `return Err(` sits on its own line is counted too.
fn refusal_sites(body: &str) -> usize {
    body.lines()
        .filter(|line| line.contains("CreateIdentitySourceErrorModeled::"))
        .filter(|line| !line.contains("InternalServerException"))
        .count()
}

/// The handler module's source, and the part of it that is NOT the module header — the
/// body a reader diffs the census against.
fn handler_source() -> (String, String) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(CENSUSED_HANDLER);
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let body = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//!"))
        .collect::<Vec<_>>()
        .join("\n");
    (source, body)
}

/// The census this handler's header opens is the SAME list as the rules its body decides:
/// every rule has exactly one bullet, every bullet belongs to exactly one rule, and every
/// rule is decided in the body — so a refusal the handler decides cannot be missing from
/// the header, and a bullet cannot name a rule that belongs to somebody else.
#[test]
fn the_census_lists_every_rule_the_handler_decides() {
    let (source, body) = handler_source();
    // The stated COUNT against the list is `rule_census_counts.rs`' rule, for every module
    // that carries a census; this suite asserts the list against the handler body.
    let (_, bullets) = census(&source).unwrap_or_else(|| {
        panic!("case {CENSUSED_HANDLER:?}: the header carries no rule census")
    });
    assert_eq!(
        bullets.len(),
        CENSUSED_RULES.len(),
        "case {CENSUSED_HANDLER:?}: the header lists {} rules and the handler decides {}: \
         {bullets:?}",
        bullets.len(),
        CENSUSED_RULES.len()
    );

    let mut claimed: BTreeSet<usize> = BTreeSet::new();
    for rule in &CENSUSED_RULES {
        let matched: Vec<usize> = bullets
            .iter()
            .enumerate()
            .filter(|(_, bullet)| bullet.contains(rule.bullet))
            .map(|(index, _)| index)
            .collect();
        assert_eq!(
            matched.len(),
            1,
            "case {:?}: exactly one bullet states this rule, {} do: {bullets:?}",
            rule.bullet,
            matched.len()
        );
        claimed.insert(matched[0]);
        assert!(
            body.contains(rule.body),
            "case {:?}: the censused rule must be decided in the handler body, which names no \
             {:?}",
            rule.bullet,
            rule.body
        );
    }
    assert_eq!(
        claimed.len(),
        bullets.len(),
        "case {CENSUSED_HANDLER:?}: {} of {} bullets belong to a rule this suite knows: \
         {bullets:?}",
        claimed.len(),
        bullets.len()
    );

    // The other direction: a refusal the body decides that no bullet states would leave the
    // census short, so the sites are counted off the body and held against the rules that
    // own one.
    let sites = refusal_sites(&body);
    let owned = CENSUSED_RULES.iter().filter(|rule| rule.own_site).count();
    assert_eq!(
        sites, owned,
        "case {CENSUSED_HANDLER:?}: the body refuses at {sites} site(s) and the census states \
         {owned} rule(s) that own one — a refusal the header does not state, or a bullet for \
         one the body no longer decides"
    );
}
