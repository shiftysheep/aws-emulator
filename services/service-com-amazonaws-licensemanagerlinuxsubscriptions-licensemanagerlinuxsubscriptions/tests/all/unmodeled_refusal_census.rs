// SPDX-License-Identifier: CC0-1.0

//! The census of the refusals this service states with an error code its own Smithy model
//! does not declare: every one of them is LIVE, and what the wire carries is exactly what
//! the crate's constructor for it states.
//!
//! The rule: a refusal this service answers with a code outside its model is stated in ONE
//! place (`crate::scaffolded::UnmodeledRefusal`), and each of the refusals that place
//! constructs is one a request really reaches — answered with the HTTP status, the wire
//! error code and the message that constructor carries, and with no two of them being the
//! same refusal. So no entry of the enumeration is dormant and none of them is another
//! entry under a second name — which is what makes its count the number of refusals this
//! service states, the question the census doc exists to answer.
//!
//! Every expected value here is READ from the crate's constructor rather than written out,
//! so a refusal whose code, status or sentence drifts from the one it is stated with fails
//! here, and so does a constructor that nothing reaches. What a test cannot see is a
//! constructor nobody named: [`Refusal::CENSUS`] carries one entry per constructor on
//! `UnmodeledRefusal`, and a refusal added to that type is added here too.
//!
//! The rows differ along what the rule generalises over: the class of refusal (a resource
//! that does not exist, an ARN in another account, a selection past the tag maximum, an ARN
//! outside the label's grammar, a write naming no pair), the status and code that class
//! carries (404, 403 and 400, over three distinct codes), the operation and HTTP method it
//! is reached through (`PUT`, `GET`, `DELETE` and the provider read's `POST`), and whether
//! the request addresses a resource that exists, one that does not, or one this account may
//! not reach at all.
//!
//! What the suites beside this one own is what each class of refusal IS — its literal
//! sentence included, which `shared_tag_refusal.rs` pins against written-out text, so the
//! rows here are NOT a statement of the wording: they are a statement that what the wire
//! carries is what the crate says it carries. `tag_api_refusal_code.rs`,
//! `tag_selection_limit.rs`, `tag_plane_authorization.rs` and `error_taxonomy.rs` own the
//! individual classes. What this one adds is that the SET of them is the set the crate
//! states, each reached over the wire and read back off its own constructor.

use std::collections::BTreeMap;

use serde_json::json;

use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::scaffolded::UnmodeledRefusal;
use service_com_amazonaws_licensemanagerlinuxsubscriptions_licensemanagerlinuxsubscriptions::state::MAX_TAGS_PER_RESOURCE;

use crate::harness::{
    caller_principal, generated_tag_keys, generated_tag_map, get_provider, harness, list_tags,
    provider_arn_for, reported_tags_of, seed_provider, tag, untag, Harness, Reply, ACCOUNT,
};

/// The tag set the live resource is seeded with, so every refusal can be shown to have left
/// it alone.
const STORED: &[(&str, &str)] = &[("env", "prod"), ("owner", "platform")];

/// An account id other than the one this emulator serves: twelve decimal digits, the width
/// an ARN's account field holds.
const FOREIGN_ACCOUNT: &str = "123456789012";

/// A value outside the modelled grammar of the `resourceArn` label.
const UNPARSEABLE_ARN: &str = "not-an-arn-at-all";

/// One refusal of the census, named by the constructor that states it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// A `resourceArn` addressing no resource of this account.
    NotFound,
    /// A resource ARN the caller may not reach at all — on the tag plane and on the
    /// operations addressing one registration alike.
    AccessDenied,
    /// A selection past the size a resource's tag set may reach.
    TagLimitExceeded,
    /// A `resourceArn` outside the label's modelled grammar.
    InvalidResourceArn,
    /// A tag write whose map names no pair.
    NonEmptyTags,
}

impl Refusal {
    /// Every refusal the crate's unmodeled channel states, in the order its own census
    /// names them.
    ///
    /// One entry per constructor on `UnmodeledRefusal`: a constructor added to that type is
    /// a refusal the service states, so it belongs here (and in the census doc the type
    /// carries) with a request that reaches it.
    const CENSUS: [Self; 5] = [
        Self::NotFound,
        Self::AccessDenied,
        Self::TagLimitExceeded,
        Self::InvalidResourceArn,
        Self::NonEmptyTags,
    ];

    /// What this refusal IS, read from the crate rather than restated here: its wire code,
    /// its HTTP status and its message.
    fn stated(self) -> UnmodeledRefusal {
        match self {
            Self::NotFound => UnmodeledRefusal::not_found(),
            Self::AccessDenied => UnmodeledRefusal::access_denied(&caller_principal()),
            Self::TagLimitExceeded => UnmodeledRefusal::tag_limit_exceeded(),
            Self::InvalidResourceArn => UnmodeledRefusal::invalid_resource_arn(),
            Self::NonEmptyTags => UnmodeledRefusal::non_empty_tags(),
        }
    }

    /// Requests that reach this refusal, each with the case it is reported under.
    ///
    /// `live` addresses a registered resource of this account; the other ARNs are derived
    /// from it, so every row addresses the same resource kind and only the reason for the
    /// refusal differs.
    async fn requests(self, h: &Harness, live: &str) -> Vec<(String, Reply)> {
        let absent = provider_arn_for("00000000-0000-4000-8000-0000000000ff");
        let foreign = live.replace(ACCOUNT, FOREIGN_ACCOUNT);
        let one_pair = generated_tag_map(1);
        let one_key = ["env"];
        let over_limit_keys = generated_tag_keys(MAX_TAGS_PER_RESOURCE + 1);
        let over_limit: Vec<&str> = over_limit_keys.iter().map(String::as_str).collect();
        let empty = json!({});
        match self {
            // Settled by resolving the ARN, so every operation of the tag plane answers it.
            Self::NotFound => vec![
                ("TagResource on a resource that does not exist", tag(h, &absent, &one_pair).await),
                ("ListTagsForResource on a resource that does not exist", list_tags(h, &absent).await),
                ("UntagResource on a resource that does not exist", untag(h, &absent, &one_key).await),
            ],
            // Settled by the ARN's account field, ahead of everything else — on the tag
            // plane and on an operation addressing one registration.
            Self::AccessDenied => vec![
                ("TagResource on an ARN in another account", tag(h, &foreign, &one_pair).await),
                ("ListTagsForResource on an ARN in another account", list_tags(h, &foreign).await),
                ("GetRegisteredSubscriptionProvider on an ARN in another account", get_provider(h, &foreign).await),
            ],
            // The one size rule, reached through the write's map and the removal's key list.
            Self::TagLimitExceeded => vec![
                ("TagResource with one pair past the maximum", tag(h, live, &generated_tag_map(MAX_TAGS_PER_RESOURCE + 1)).await),
                ("UntagResource naming one key past the maximum", untag(h, live, &over_limit).await),
            ],
            // The FORMAT stage, ahead of the existence stage, on every operation addressed
            // with the label.
            Self::InvalidResourceArn => vec![
                ("TagResource with a resourceArn outside the grammar", tag(h, UNPARSEABLE_ARN, &one_pair).await),
                ("ListTagsForResource with a resourceArn outside the grammar", list_tags(h, UNPARSEABLE_ARN).await),
                ("UntagResource with a resourceArn outside the grammar", untag(h, UNPARSEABLE_ARN, &one_key).await),
            ],
            // Stated from the write's own handler before the ARN is resolved, so it is the
            // answer whether or not the resource the request addressed exists.
            Self::NonEmptyTags => vec![
                ("TagResource naming no pair on a resource that exists", tag(h, live, &empty).await),
                ("TagResource naming no pair on a resource that does not exist", tag(h, &absent, &empty).await),
            ],
        }
        .into_iter()
        .map(|(case, reply)| (case.to_string(), reply))
        .collect()
    }
}

/// A refusal as the three parts a reply is read against.
fn parts(refusal: &UnmodeledRefusal) -> (u16, &str, &str) {
    (refusal.status, refusal.code, refusal.message.as_ref())
}

/// The rule: every refusal of the census is reached by a request, answered with exactly
/// what its own constructor states, and none of them is the same refusal as another.
#[tokio::test]
async fn every_refusal_of_the_census_is_live_and_answered_as_it_is_stated() {
    let h = harness();
    let live = seed_provider(
        &h,
        "00000000-0000-4000-8000-00000000e001",
        &format!("arn:aws:secretsmanager:us-west-2:{ACCOUNT}:secret:rhel-token-census"),
        STORED,
    );

    // The census names distinct refusals: no entry of it is another entry under a second
    // name, which is what makes its count the number of refusals this service states.
    for (index, left) in Refusal::CENSUS.iter().enumerate() {
        for right in Refusal::CENSUS.iter().skip(index + 1) {
            let case = format!("{left:?} against {right:?}");
            assert_ne!(
                left.stated(),
                right.stated(),
                "case {case:?}: expected two distinct refusals, got the one \
                 {:?} twice",
                left.stated()
            );
        }
    }

    for refusal in Refusal::CENSUS {
        let stated = refusal.stated();
        let rows = refusal.requests(&h, &live).await;
        assert!(
            !rows.is_empty(),
            "case {refusal:?}: expected at least one request reaching this refusal, got none"
        );
        for (case, reply) in rows {
            reply.refused(&case, parts(&stated));
        }
    }

    // Every request above was refused, so the resource they addressed still carries exactly
    // the set it was seeded with.
    let case = "the live resource after every refusal of the census";
    let left = reported_tags_of(&h, &live, case).await;
    let want: BTreeMap<String, String> = STORED
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    assert_eq!(
        left, want,
        "case {case:?}: expected the seeded set {want:?}, got {left:?}"
    );
}

/// The other side of the census: a request that is NOT one of those refusals is served, so
/// each row above is refused for the reason it names rather than by the operation.
#[tokio::test]
async fn a_tag_write_naming_pairs_on_a_live_resource_is_served() {
    let h = harness();
    let live = seed_provider(
        &h,
        "00000000-0000-4000-8000-00000000e002",
        &format!("arn:aws:secretsmanager:us-west-2:{ACCOUNT}:secret:rhel-token-served"),
        STORED,
    );
    let case = "TagResource naming one pair on a live resource";
    tag(&h, &live, &json!({ "team": "licensing" })).await.ok(case);
    let reported = reported_tags_of(&h, &live, case).await;
    let mut want: BTreeMap<String, String> = STORED
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect();
    want.insert("team".to_string(), "licensing".to_string());
    assert_eq!(
        reported, want,
        "case {case:?}: expected the merged set {want:?}, got {reported:?}"
    );
}
