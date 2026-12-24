// SPDX-License-Identifier: CC0-1.0

//! How a FLOATING-POINT member of this API is WRITTEN, end to end over HTTP.
//!
//! The rule under test: a member whose Smithy shape is `double` or `float` is written as a
//! floating-point number wherever this API states one — never as the bare integer Rust's own
//! rendering produces for a whole value.
//!
//! * In a RESPONSE DOCUMENT it is a decimal carrying a fractional part: a whole value reads
//!   `0.0`, `50.0`, `100.0`, and a value that already has fractional digits keeps the ones it
//!   has.
//! * In a CONSTRAINT CLAUSE — the sentence a value outside a published bound is refused with
//!   — it is written the way this API's own formatter prints a floating-point number: with a
//!   fractional part inside the plain-decimal band, and in scientific notation outside it
//!   (one digit before the point, at least one after it, then `E` and the signed exponent),
//!   rather than expanded into the decimal digits of the same value. The BOUND the clause
//!   reports belongs to the same member, so it is written the same way.
//!
//! The rule is the protocol's, so it holds for every floating-point member of every
//! operation. This model declares two of them
//! (`smithy_query(query="shape",shape="SamplingRate,ContinuousDeploymentSingleWeightConfig")`
//! — a `double` and a `float`), and the rows below drive both, through every operation whose
//! output carries one: the two writes of each resource, both of its reads, and the listing
//! whose summaries carry the whole resource.
//!
//! The rows differ along what the rule generalises over: whether the value is whole or
//! fractional, its sign, its magnitude (inside the plain-decimal band and on both sides of
//! it), how many fractional digits it already has, the TEXT the request wrote it in (an
//! integer, a fraction, trailing zeros, an exponent) and both published bounds of each
//! member. The control is the other side of the rule: an INTEGRAL member beside the
//! floating-point one keeps its bare form, so the rendering is read off the member's type
//! rather than applied to every number a document carries.
//!
//! The wire harness, the configuration writers and the request helpers are the lifecycle
//! suites', reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_TRAFFIC_WEIGHT, MIN_TRAFFIC_WEIGHT,
};
use crate::continuous_deployment_policies::{
    create_policy as create_deployment_policy, get_policy as get_deployment_policy, list_policies,
    staging_domains, Policy as DeploymentPolicy, Traffic,
};
use crate::continuous_deployment_policy_config_read::get_policy_config as get_deployment_config;
use crate::continuous_deployment_policy_update::update_policy as update_deployment_policy;
use crate::distribution_lifecycle::{emulator, Answer, Node, API_VERSION};
use crate::numeric_constraint_refusal_rendering::config_with_rate;
use crate::response_headers_policy_config_read::get_policy_config;
use crate::response_headers_policy_lifecycle::{create_policy, get_policy};
use crate::response_headers_policy_refusal_message::list_policies as list_response_policies;
use crate::response_headers_policy_update::update_policy;

/// The element path a `ResponseHeadersPolicyConfig` carries its `Server-Timing` sampling rate
/// at.
const RATE_IN_CONFIG: &str = "ServerTimingHeadersConfig/SamplingRate";

/// The same path from the root of a document whose payload is the whole policy.
const RATE_IN_POLICY: &str = "ResponseHeadersPolicyConfig/ServerTimingHeadersConfig/SamplingRate";

/// One sampling-rate row: the text the request writes the number in, and the text every
/// answer that reports it back has to carry.
struct Rate {
    case: &'static str,
    submitted: &'static str,
    reported: &'static str,
}

/// The sampling-rate rows. `SamplingRate` is "a number 0–100 (inclusive) ... with up to four
/// decimal places"
/// (`smithy_query(query="shape",shape="ResponseHeadersPolicyServerTimingHeadersConfig",
/// member="SamplingRate")`), so both published bounds are rows, beside whole and fractional
/// values inside the range and the several texts one value can be written in.
fn rates() -> Vec<Rate> {
    vec![
        Rate {
            case: "the published lower bound",
            submitted: "0",
            reported: "0.0",
        },
        Rate {
            case: "the published upper bound",
            submitted: "100",
            reported: "100.0",
        },
        Rate {
            case: "a whole value inside the range",
            submitted: "50",
            reported: "50.0",
        },
        Rate {
            case: "the same value written with a fraction",
            submitted: "50.0",
            reported: "50.0",
        },
        Rate {
            case: "the same value written with trailing zeros",
            submitted: "50.000",
            reported: "50.0",
        },
        Rate {
            case: "a value with one fractional digit",
            submitted: "12.5",
            reported: "12.5",
        },
        Rate {
            case: "a value at the documented precision",
            submitted: "0.0001",
            reported: "0.0001",
        },
        Rate {
            case: "a value one step under the upper bound",
            submitted: "99.9999",
            reported: "99.9999",
        },
        Rate {
            case: "a value written with an exponent",
            submitted: "2.5e1",
            reported: "25.0",
        },
    ]
}

/// The text `document` carries at `path`, or a panic naming the case and the document.
fn reported(root: &Node, path: &str, case: &str, context: &str, raw: &str) -> String {
    root.text_at(path)
        .unwrap_or_else(|| panic!("case {case} ({context}): no {path} in {raw}"))
        .to_string()
}

/// The `ResponseHeadersPolicyConfig` of the listed policy whose `Id` is `id`.
fn listed_policy_config<'a>(answer: &'a Answer, id: &str, case: &str) -> &'a Node {
    answer
        .root()
        .at("Items")
        .map(|items| items.children_named("ResponseHeadersPolicySummary"))
        .unwrap_or_default()
        .into_iter()
        .find_map(|summary| {
            let policy = summary.at("ResponseHeadersPolicy")?;
            (policy.text_at("Id") == Some(id)).then_some(policy)
        })
        .and_then(|policy| policy.at("ResponseHeadersPolicyConfig"))
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the listing carried no summary for {id}: {}",
                answer.raw
            )
        })
}

/// Every operation whose output carries a `ResponseHeadersPolicyConfig` reports its
/// `SamplingRate` as a decimal carrying a fractional part — the create's echo, both reads and
/// the listing's summary — whatever text the request wrote the number in.
#[tokio::test]
async fn a_sampling_rate_is_reported_as_a_decimal_by_every_reader() {
    let router = emulator();

    for row in rates() {
        let case = row.case;
        let name = format!("rate-{}", row.submitted.replace(['.', '-', '+'], "_"));
        let created = create_policy(&router, &config_with_rate(&name, row.submitted)).await;
        assert_eq!(
            created.status, 201,
            "case {case} ({:?}): expected HTTP 201, got {} with {}",
            row.submitted, created.status, created.raw
        );
        let id = reported(created.root(), "Id", case, "the create", &created.raw);

        let answers = [
            (
                "CreateResponseHeadersPolicy",
                RATE_IN_POLICY,
                created.raw.clone(),
                reported(created.root(), RATE_IN_POLICY, case, "the create", &created.raw),
            ),
            {
                let read = get_policy(&router, &id).await;
                (
                    "GetResponseHeadersPolicy",
                    RATE_IN_POLICY,
                    read.raw.clone(),
                    reported(read.root(), RATE_IN_POLICY, case, "the read", &read.raw),
                )
            },
            {
                let read = get_policy_config(&router, &id).await;
                (
                    "GetResponseHeadersPolicyConfig",
                    RATE_IN_CONFIG,
                    read.raw.clone(),
                    reported(read.root(), RATE_IN_CONFIG, case, "the config read", &read.raw),
                )
            },
            {
                let listed = list_response_policies(&router, "").await;
                let config = listed_policy_config(&listed, &id, case);
                (
                    "ListResponseHeadersPolicies",
                    RATE_IN_CONFIG,
                    listed.raw.clone(),
                    reported(config, RATE_IN_CONFIG, case, "the listing", &listed.raw),
                )
            },
        ];

        for (operation, path, raw, actual) in answers {
            assert_eq!(
                actual, row.reported,
                "case {case} ({operation}, submitted {:?}): expected {path} {:?}, got \
                 {actual:?} in {raw}",
                row.submitted, row.reported
            );
        }
    }
}

/// The update that submits the same document reports the rate the same way: the rendering is
/// a property of the MEMBER, so it does not depend on which operation carried it. The control
/// sits beside it — `AccessControlMaxAgeSec`, an integral member of the same payload, keeps
/// its bare form.
#[tokio::test]
async fn an_updated_sampling_rate_is_reported_as_a_decimal() {
    let router = emulator();
    let created = create_policy(&router, &config_with_rate("rate-update", "1")).await;
    assert_eq!(
        created.status, 201,
        "creating the policy under test: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let mut etag = created.header("etag").to_string();

    for row in rates() {
        let case = row.case;
        let answer = update_policy(
            &router,
            &id,
            &config_with_rate("rate-update", row.submitted),
            Some(&etag),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case} ({:?}): expected HTTP 200 from the update, got {} with {}",
            row.submitted, answer.status, answer.raw
        );
        let actual = reported(answer.root(), RATE_IN_POLICY, case, "the update", &answer.raw);
        assert_eq!(
            actual, row.reported,
            "case {case} (UpdateResponseHeadersPolicy, submitted {:?}): expected {:?}, got \
             {actual:?} in {}",
            row.submitted, row.reported, answer.raw
        );
        etag = answer.header("etag").to_string();
    }
}

/// The control: an INTEGRAL member of the same payload keeps the bare form AWS writes an
/// integer in, so the decimal rendering is read off the member's own type and is not applied
/// to every number a document carries. `AccessControlMaxAgeSec` is an `integer`
/// (`smithy_query(query="shape",shape="ResponseHeadersPolicyCorsConfig")`).
#[tokio::test]
async fn an_integral_member_of_the_same_payload_keeps_its_bare_form() {
    let router = emulator();
    let body = format!(
        "<ResponseHeadersPolicyConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\"><Name>integral-control</Name>\
         <CorsConfig><AccessControlAllowOrigins><Quantity>1</Quantity><Items><Origin>*</Origin>\
         </Items></AccessControlAllowOrigins><AccessControlAllowHeaders><Quantity>1</Quantity>\
         <Items><Header>*</Header></Items></AccessControlAllowHeaders>\
         <AccessControlAllowMethods><Quantity>1</Quantity><Items><Method>GET</Method></Items>\
         </AccessControlAllowMethods><AccessControlAllowCredentials>false\
         </AccessControlAllowCredentials><AccessControlMaxAgeSec>600</AccessControlMaxAgeSec>\
         <OriginOverride>true</OriginOverride></CorsConfig>\
         <ServerTimingHeadersConfig><Enabled>true</Enabled><SamplingRate>5</SamplingRate>\
         </ServerTimingHeadersConfig></ResponseHeadersPolicyConfig>"
    );
    let created = create_policy(&router, &body).await;
    assert_eq!(
        created.status, 201,
        "case the integral control: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let seconds = created
        .root()
        .find_text("AccessControlMaxAgeSec")
        .unwrap_or_default();
    assert_eq!(
        seconds, "600",
        "case the integral control: expected the integral member to keep its bare form, got \
         {seconds:?} in {}",
        created.raw
    );
    let rate = created
        .root()
        .find_text("SamplingRate")
        .unwrap_or_default();
    assert_eq!(
        rate, "5.0",
        "case the integral control: expected the floating-point member beside it to carry a \
         fractional part, got {rate:?} in {}",
        created.raw
    );
}

/// One weight row: the `float` a continuous deployment policy's single-weight configuration
/// carries, and the text every answer that reports it back has to carry.
struct Weight {
    case: &'static str,
    weight: f32,
    reported: &'static str,
}

/// The weight rows. `ContinuousDeploymentSingleWeightConfig$Weight` is "expressed as a decimal
/// number between 0 and 0.15"
/// (`smithy_query(query="shape",shape="ContinuousDeploymentSingleWeightConfig")`), so both
/// published bounds are rows ([`MIN_TRAFFIC_WEIGHT`], [`MAX_TRAFFIC_WEIGHT`]) beside values
/// between them.
fn weights() -> Vec<Weight> {
    vec![
        Weight {
            case: "the published lower bound",
            weight: MIN_TRAFFIC_WEIGHT,
            reported: "0.0",
        },
        Weight {
            case: "the published upper bound",
            weight: MAX_TRAFFIC_WEIGHT,
            reported: "0.15",
        },
        Weight {
            case: "one tenth of the traffic",
            weight: 0.1,
            reported: "0.1",
        },
        Weight {
            case: "a weight with three fractional digits",
            weight: 0.075,
            reported: "0.075",
        },
    ]
}

/// The two element paths one continuous deployment policy configuration carries its weight at:
/// the spelling this service serializes and the one the published snapshot declares.
const WEIGHT_PATHS: [&str; 2] = [
    "SingleWeightPolicyConfig/Weight",
    "TrafficConfig/SingleWeightConfig/Weight",
];

/// A `float` member obeys the same rule as the `double` one: every operation whose output
/// carries a `ContinuousDeploymentPolicyConfig` reports its `Weight` as a decimal carrying a
/// fractional part, in both spellings the configuration states it in.
#[tokio::test]
async fn a_traffic_weight_is_reported_as_a_decimal_by_every_reader() {
    let router = emulator();

    for row in weights() {
        let case = row.case;
        let policy = DeploymentPolicy {
            case,
            dns_names: staging_domains(&router, &format!("weight-{}", row.reported), 1).await,
            enabled: true,
            traffic: Traffic::SingleWeight {
                weight: row.weight,
                stickiness: None,
            },
        };
        let created = create_deployment_policy(&router, &policy.xml()).await;
        assert_eq!(
            created.status, 201,
            "case {case} ({}): expected HTTP 201, got {} with {}",
            row.weight, created.status, created.raw
        );
        let id = reported(created.root(), "Id", case, "the create", &created.raw);
        let etag = created.header("etag").to_string();

        let read = get_deployment_policy(&router, &id).await;
        let config_read = get_deployment_config(&router, &id).await;
        let listed = list_policies(&router, "").await;
        let listed_config = listed
            .root()
            .at("Items")
            .map(|items| items.children_named("ContinuousDeploymentPolicySummary"))
            .unwrap_or_default()
            .into_iter()
            .find_map(|summary| {
                let policy = summary.at("ContinuousDeploymentPolicy")?;
                (policy.text_at("Id") == Some(id.as_str()))
                    .then(|| policy.at("ContinuousDeploymentPolicyConfig"))?
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case}: the listing carried no summary for {id}: {}",
                    listed.raw
                )
            });
        // The update echoes the configuration it stored, so it is a reader of the same
        // member: it replays the same weight under the version the create handed back.
        let updated = update_deployment_policy(&router, &id, &policy.xml(), Some(&etag)).await;
        assert_eq!(
            updated.status, 200,
            "case {case} ({}): expected HTTP 200 from the update, got {} with {}",
            row.weight, updated.status, updated.raw
        );

        for path in WEIGHT_PATHS {
            let whole = format!("ContinuousDeploymentPolicyConfig/{path}");
            let answers = [
                (
                    "CreateContinuousDeploymentPolicy",
                    reported(created.root(), &whole, case, "the create", &created.raw),
                    created.raw.clone(),
                ),
                (
                    "GetContinuousDeploymentPolicy",
                    reported(read.root(), &whole, case, "the read", &read.raw),
                    read.raw.clone(),
                ),
                (
                    "GetContinuousDeploymentPolicyConfig",
                    reported(
                        config_read.root(),
                        path,
                        case,
                        "the config read",
                        &config_read.raw,
                    ),
                    config_read.raw.clone(),
                ),
                (
                    "ListContinuousDeploymentPolicies",
                    reported(listed_config, path, case, "the listing", &listed.raw),
                    listed.raw.clone(),
                ),
                (
                    "UpdateContinuousDeploymentPolicy",
                    reported(updated.root(), &whole, case, "the update", &updated.raw),
                    updated.raw.clone(),
                ),
            ];
            for (operation, actual, raw) in answers {
                assert_eq!(
                    actual, row.reported,
                    "case {case} ({operation}, {path}): expected {:?}, got {actual:?} in {raw}",
                    row.reported
                );
            }
        }
    }
}

/// One refusal row: the text a request writes an out-of-range rate in, and the value and bound
/// the clause that refuses it quotes.
struct Refused {
    case: &'static str,
    submitted: &'static str,
    quoted: &'static str,
    requirement: &'static str,
    bound: &'static str,
}

/// The sentence a value outside the modelled range is refused with: the frame the request
/// boundary states a constraint in, around the member, the value and the bound.
fn out_of_range_message(row: &Refused) -> String {
    format!(
        "1 validation error detected: Value '{}' at \
         'responseHeadersPolicyConfig.serverTimingHeadersConfig.samplingRate' failed to satisfy \
         constraint: Member must have value {} than or equal to {}",
        row.quoted, row.requirement, row.bound
    )
}

/// The refusal rows: magnitudes on both sides of the plain-decimal band, so the clause is
/// driven where it states a plain decimal and where it states scientific notation.
fn refusals() -> Vec<Refused> {
    vec![
        Refused {
            case: "a magnitude just under the plain-decimal band",
            submitted: "-0.0001",
            quoted: "-1.0E-4",
            requirement: "greater",
            bound: "0.0",
        },
        Refused {
            case: "a magnitude far under the band, with two significant digits",
            submitted: "-0.000075",
            quoted: "-7.5E-5",
            requirement: "greater",
            bound: "0.0",
        },
        Refused {
            case: "a magnitude far under the band, written with an exponent",
            submitted: "-1E-10",
            quoted: "-1.0E-10",
            requirement: "greater",
            bound: "0.0",
        },
        Refused {
            case: "a fraction inside the band, below the minimum",
            submitted: "-0.5",
            quoted: "-0.5",
            requirement: "greater",
            bound: "0.0",
        },
        Refused {
            case: "a whole value inside the band, above the maximum",
            submitted: "150",
            quoted: "150.0",
            requirement: "less",
            bound: "100.0",
        },
        Refused {
            case: "a magnitude at the top of the band, above the maximum",
            submitted: "12345678",
            quoted: "1.2345678E7",
            requirement: "less",
            bound: "100.0",
        },
        Refused {
            case: "a magnitude far over the band, written with an exponent",
            submitted: "1e8",
            quoted: "1.0E8",
            requirement: "less",
            bound: "100.0",
        },
    ]
}

/// A `SamplingRate` outside the published range is refused with the value quoted the way this
/// API's formatter writes a floating-point number — a fractional part inside the
/// plain-decimal band, scientific notation outside it — and the bound, which belongs to the
/// same member, written the same way. The rows run over both writes that submit the document,
/// because the rendering is a property of the member rather than of the operation.
#[tokio::test]
async fn an_out_of_range_rate_is_quoted_the_way_this_api_writes_a_double() {
    let router = emulator();
    let created = create_policy(&router, &config_with_rate("rate-refusal", "25.5")).await;
    assert_eq!(
        created.status, 201,
        "creating the policy under test: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();

    for row in refusals() {
        let case = row.case;
        let expected = out_of_range_message(&row);
        let name = format!("refused-{}", row.submitted.replace(['.', '-', '+'], "_"));
        let answers = [
            (
                "CreateResponseHeadersPolicy",
                create_policy(&router, &config_with_rate(&name, row.submitted)).await,
            ),
            (
                "UpdateResponseHeadersPolicy",
                update_policy(
                    &router,
                    &id,
                    &config_with_rate("rate-refusal", row.submitted),
                    Some(&etag),
                )
                .await,
            ),
        ];
        for (operation, answer) in answers {
            assert_eq!(
                answer.status, 400,
                "case {case} ({operation}, {:?}): expected HTTP 400, got {} with {}",
                row.submitted, answer.status, answer.raw
            );
            let message = answer.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case} ({operation}, submitted {:?}): expected the sentence {expected:?}, \
                 got {message:?}",
                row.submitted
            );
        }
    }

    // Every refusal above left the record as the create stored it, reported in the one form
    // this API writes a floating-point member in.
    let fetched = get_policy(&router, &id).await;
    let stored = fetched.root().find_text("SamplingRate").unwrap_or_default();
    assert_eq!(
        stored, "25.5",
        "case the refused writes: expected the stored rate to be unchanged, got {stored:?} in {}",
        fetched.raw
    );
}
