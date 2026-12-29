// SPDX-License-Identifier: CC0-1.0

//! How `ModifyLoadBalancerAttributes` refuses an `AdditionalAttributes` entry it cannot accept,
//! and what the refusal SAYS.
//!
//! RULE: `LoadBalancerAttributes$AdditionalAttributes` carries
//! `AdditionalAttribute{Key,Value}` entries, and `AdditionalAttribute$Key` documents the one
//! attribute this service publishes — `elb.http.desyncmitigationmode`, whose "possible values are
//! `monitor`, `defensive`, and `strictest`"
//! (`smithy_query(query="doc",shape="AdditionalAttribute",member="Key")`). An entry naming an
//! attribute outside that catalog, and a value outside the set the attribute it names documents,
//! are both ARGUMENTS of the request this service cannot accept rather than resources it could
//! not find or configuration changes it could not apply: each is refused `HTTP 400` under the one
//! code this service answers such a request with, `ValidationError`, with the key or the value
//! taken VERBATIM from the request —
//!
//! * `Invalid AdditionalAttributes passed with key <key>`
//! * `Invalid value '<value>' passed for AdditionalAttribute corresponding to DesyncMitigationMode.`
//!
//! and a value past the member's modelled `@length` maximum of 256 is refused by the protocol's
//! own constraint report, which quotes the submitted value IN FULL at the member path it was sent
//! under and annotates it with nothing:
//!
//! * `1 validation error detected: Value '<value>' at 'loadBalancerAttributes.additionalAttributes.<n>.member.<member>' failed to satisfy constraint: Member must have length less than or equal to 256`
//!
//! That last rule is the SERVICE's and not this member's, so it is asserted here on the other
//! bounded member set this model declares as well — `Tag$Key` / `Tag$Value`, reached through
//! `AddTags` — at that operation's own member path.
//!
//! A refused request writes nothing: the attributes the load balancer holds are the ones it held
//! before it.
//!
//! The rows span what the rule generalises over: the FORM of an unsupported key (a near miss of
//! the supported one, another `elb.`-prefixed name, a bare word, the supported key in another
//! case — a key is matched as the documentation spells it — and a key the request leaves out
//! altogether), the FORM of an unaccepted value (a word outside the set, a documented value in
//! another case, a numeral, and an absent value), which POSITION of the list the entry sits at,
//! and the LENGTH of an over-long value (one past the maximum, and far past it) on both members
//! the length bounds. Each accepted value of the attribute is driven too, so the refusals are
//! shown to be refusals of what the catalog excludes rather than of the member itself.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    call, error_message_bytes, kid, kid_text, members, param, parse, Wire,
};

/// The region every call below is signed for.
const REGION: &str = "us-east-1";

/// The load balancer every row addresses.
const LOAD_BALANCER: &str = "additional-attribute-elb";

/// The one additional attribute this service publishes, from `AdditionalAttribute$Key`.
const MODE_KEY: &str = "elb.http.desyncmitigationmode";

/// Its accepted values, from the same documentation, in the order it lists them.
const MODES: &[&str] = &["monitor", "defensive", "strictest"];

/// The attribute as the refusal of an unaccepted VALUE names it.
const MODE_ATTRIBUTE: &str = "DesyncMitigationMode";

/// The code this service answers a request whose arguments it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// The modelled `@length` maximum of `AdditionalAttribute$Key` and `$Value`
/// (`smithy_query(query="shape",shape="AdditionalAttribute")`: both `length {min: 0, max: 256}`).
const MAX_MEMBER_LENGTH: usize = 256;

/// The modelled `@length` maximum of `Tag$Value`
/// (`smithy_query(query="shape",shape="Tag")`: `length {min: 0, max: 256}`), the other bounded
/// string this model declares.
const MAX_TAG_VALUE_LENGTH: usize = 256;

/// Create the load balancer every row addresses.
async fn create_load_balancer(router: &MultiServiceRouter) {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", LOAD_BALANCER),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", "8080"),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// One `AdditionalAttributes` entry at `position`, carrying whichever of the two members the
/// row states.
fn entry(position: usize, key: Option<&str>, value: Option<&str>) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    if let Some(key) = key {
        fields.push(param(
            &format!("LoadBalancerAttributes.AdditionalAttributes.member.{position}.Key"),
            key,
        ));
    }
    if let Some(value) = value {
        fields.push(param(
            &format!("LoadBalancerAttributes.AdditionalAttributes.member.{position}.Value"),
            value,
        ));
    }
    fields
}

/// Call `ModifyLoadBalancerAttributes` with one entry at `position`.
async fn modify(
    router: &MultiServiceRouter,
    position: usize,
    key: Option<&str>,
    value: Option<&str>,
) -> Wire {
    let mut params = vec![param("LoadBalancerName", LOAD_BALANCER)];
    params.extend(entry(position, key, value));
    call(router, REGION, "ModifyLoadBalancerAttributes", &params).await
}

/// The `elb.http.desyncmitigationmode` value `DescribeLoadBalancerAttributes` reports, which is
/// what a refused request must leave exactly as it found it.
async fn described_mode(router: &MultiServiceRouter) -> Option<String> {
    let described = call(
        router,
        REGION,
        "DescribeLoadBalancerAttributes",
        &[param("LoadBalancerName", LOAD_BALANCER)],
    )
    .await;
    assert_eq!(
        described.status, 200,
        "DescribeLoadBalancerAttributes must answer 200, got {}",
        described.body
    );
    let doc = parse(&described.body);
    let attributes = kid(described.result(&doc), "LoadBalancerAttributes")
        .unwrap_or_else(|| panic!("no LoadBalancerAttributes in {}", described.body));
    members(attributes, "AdditionalAttributes")
        .into_iter()
        .find(|attribute| kid_text(attribute, "Key").as_deref() == Some(MODE_KEY))
        .and_then(|attribute| kid_text(attribute, "Value"))
}

/// Assert one refusal: the status, the code a client branches on, and the sentence it carries.
fn assert_refusal(case: &str, answered: &Wire, expected: &str) {
    assert_eq!(
        answered.status, 400,
        "case {case:?}: expected HTTP 400, got {} with {}",
        answered.status, answered.body
    );
    assert_eq!(
        answered.error_code(),
        VALIDATION_ERROR,
        "case {case:?}: expected the code {VALIDATION_ERROR:?}, got {}",
        answered.body
    );
    let message = error_message_bytes(answered);
    assert_eq!(
        message, expected,
        "case {case:?}: expected the message {expected:?}, got {message:?}"
    );
}

/// RULE: a key outside the documented catalog is refused `400 ValidationError`, naming the key
/// the request carried.
#[tokio::test]
async fn an_unsupported_additional_attribute_key_is_refused() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;
    let held = described_mode(&router).await;

    // (what the row exercises, the key sent, the key the message names)
    let rows: &[(&str, Option<&str>, &str)] = &[
        (
            "a near miss of the supported key",
            Some("elb.http.desyncmitigationmodes"),
            "elb.http.desyncmitigationmodes",
        ),
        (
            "another name under the same prefix",
            Some("elb.http.droppinginvalidheaderfields"),
            "elb.http.droppinginvalidheaderfields",
        ),
        ("a bare word", Some("mitigation"), "mitigation"),
        (
            "the supported key in another case",
            Some("ELB.HTTP.DesyncMitigationMode"),
            "ELB.HTTP.DesyncMitigationMode",
        ),
        ("a key the request leaves out", None, ""),
    ];

    for (case, key, named) in rows {
        // The VALUE is one the supported attribute accepts, so the key alone is what is refused.
        let answered = modify(&router, 1, *key, Some("monitor")).await;
        assert_refusal(
            case,
            &answered,
            &format!("Invalid AdditionalAttributes passed with key {named}"),
        );
        assert_eq!(
            described_mode(&router).await,
            held,
            "case {case:?}: a refused request must leave the stored attributes alone"
        );
    }
}

/// RULE: a value the attribute the entry names does not accept is refused `400 ValidationError`,
/// quoting the value the request carried and naming the attribute it was passed for.
#[tokio::test]
async fn an_unaccepted_additional_attribute_value_is_refused() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;
    let held = described_mode(&router).await;

    // (what the row exercises, the value sent, the value the message quotes)
    let rows: &[(&str, Option<&str>, &str)] = &[
        ("a word outside the documented set", Some("reckless"), "reckless"),
        ("a documented value in another case", Some("Monitor"), "Monitor"),
        ("a numeral", Some("2"), "2"),
        ("a value the request leaves out", None, ""),
    ];

    for (case, value, quoted) in rows {
        let answered = modify(&router, 1, Some(MODE_KEY), *value).await;
        assert_refusal(
            case,
            &answered,
            &format!(
                "Invalid value '{quoted}' passed for AdditionalAttribute corresponding to \
                 {MODE_ATTRIBUTE}."
            ),
        );
        assert_eq!(
            described_mode(&router).await,
            held,
            "case {case:?}: a refused request must leave the stored attributes alone"
        );
    }
}

/// RULE: every value `AdditionalAttribute$Key`'s documentation gives the attribute IS accepted,
/// and the load balancer then holds it — so the refusals above are refusals of what the catalog
/// excludes and not of the member.
#[tokio::test]
async fn every_documented_additional_attribute_value_is_accepted() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;

    for mode in MODES {
        let answered = modify(&router, 1, Some(MODE_KEY), Some(mode)).await;
        assert_eq!(
            answered.status, 200,
            "case {mode:?}: a documented value must be accepted, got {} with {}",
            answered.status, answered.body
        );
        assert_eq!(
            described_mode(&router).await.as_deref(),
            Some(*mode),
            "case {mode:?}: the load balancer must hold the value it accepted"
        );
    }
}

/// RULE: a value past the member's modelled `@length` maximum is refused by the protocol's own
/// constraint report, which quotes the submitted value IN FULL — no prefix, no elision, no
/// byte-count annotation — at the member path the request sent it under.
#[tokio::test]
async fn an_over_long_additional_attribute_is_quoted_in_full() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;
    let held = described_mode(&router).await;

    // (what the row exercises, which member is over-long, how long it is, the list position)
    let rows: &[(&str, &str, usize, usize)] = &[
        ("a value one character past the maximum", "value", 257, 1),
        ("a value far past the maximum", "value", 1_000, 1),
        ("a value past the maximum at another position", "value", 257, 2),
        ("a key one character past the maximum", "key", 257, 1),
        ("a key far past the maximum", "key", 4_096, 3),
    ];

    for (case, member, length, position) in rows {
        let over_long: String = "a".repeat(*length);
        let (key, value) = match *member {
            // The other member stays within its bounds, so exactly one clause is earned.
            "key" => (over_long.as_str(), "monitor"),
            _ => (MODE_KEY, over_long.as_str()),
        };
        let answered = modify(&router, *position, Some(key), Some(value)).await;
        assert_refusal(
            case,
            &answered,
            &format!(
                "1 validation error detected: Value '{over_long}' at \
                 'loadBalancerAttributes.additionalAttributes.{position}.member.{member}' failed \
                 to satisfy constraint: Member must have length less than or equal to \
                 {MAX_MEMBER_LENGTH}"
            ),
        );
        let message = error_message_bytes(&answered);
        assert!(
            message.contains(&over_long) && !message.contains("bytes]"),
            "case {case:?}: the clause quotes the submitted value and annotates it with \
             nothing, got {message:?}"
        );
        assert_eq!(
            described_mode(&router).await,
            held,
            "case {case:?}: a refused request must leave the stored attributes alone"
        );
    }
}

/// RULE, on the other bounded member set this model declares: the same clause quotes a `Tag`
/// value past its own maximum in full, at `AddTags`' own member path — so the rule is this
/// SERVICE's rendering of a constraint report and not one member's.
#[tokio::test]
async fn an_over_long_tag_value_is_quoted_in_full_too() {
    let router = super::wire::emulator();
    create_load_balancer(&router).await;

    // (what the row exercises, how long the value is, the list position)
    let rows: &[(&str, usize, usize)] = &[
        ("one character past the maximum", 257, 1),
        ("far past the maximum", 1_000, 1),
        ("past the maximum at another position", 257, 2),
    ];

    for (case, length, position) in rows {
        let over_long: String = "a".repeat(*length);
        let mut params = vec![param("LoadBalancerNames.member.1", LOAD_BALANCER)];
        // Every position before the over-long one carries a tag within its bounds: `Tag$Key` is
        // required, so a list with a hole is a different refusal (an absent member) and not this
        // rule's subject.
        for earlier in 1..*position {
            params.push(param(&format!("Tags.member.{earlier}.Key"), "team"));
            params.push(param(&format!("Tags.member.{earlier}.Value"), "platform"));
        }
        params.push(param(&format!("Tags.member.{position}.Key"), "environment"));
        params.push(param(&format!("Tags.member.{position}.Value"), &over_long));
        let answered = call(&router, REGION, "AddTags", &params).await;
        assert_refusal(
            case,
            &answered,
            &format!(
                "1 validation error detected: Value '{over_long}' at \
                 'tags.{position}.member.value' failed to satisfy constraint: Member must have \
                 length less than or equal to {MAX_TAG_VALUE_LENGTH}"
            ),
        );
    }
}
