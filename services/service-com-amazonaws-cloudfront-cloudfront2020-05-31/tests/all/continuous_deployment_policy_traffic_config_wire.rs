// SPDX-License-Identifier: CC0-1.0

//! The TRAFFIC CONFIGURATION of a continuous deployment policy on the wire, and the PAIRING
//! the policy's create records on the staging distribution it names.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes. The rules under test:
//!
//! * a continuous deployment policy's configuration CARRIES its traffic configuration — the
//!   configuration type plus that type's own parameters — and CloudFront serializes it
//!   directly on the configuration, as `Type` beside `SingleWeightPolicyConfig` or
//!   `SingleHeaderPolicyConfig`, while the published model snapshot declares the same three
//!   values nested in a `TrafficConfig` block (`smithy_query(query="shape",
//!   shape="ContinuousDeploymentPolicyConfig,TrafficConfig")`, and
//!   `smithy-model/LOCAL-ADDITIONS.md` for the elements the snapshot does not declare). Both
//!   spellings carry ONE configuration: a request that states it in either is understood, and
//!   every answer — the create's echo, both reads of a policy, the config-only read, the
//!   update's echo and a listing's summary — reports it in both, with the REQUEST's own
//!   `Weight`, `IdleTTL`, `MaximumTTL`, `Header` and `Value`, never a constant;
//! * creating a policy PAIRS it with the staging distribution it names: that distribution's
//!   `ContinuousDeploymentPolicyId` names the policy back, readable through `GetDistribution`
//!   and `GetDistributionConfig`. `StagingDistributionDnsNames` is "the CloudFront domain name
//!   of the staging distribution" and `DistributionConfig$Staging` is "a Boolean that
//!   indicates whether this is a staging distribution", so a domain name resolving to a
//!   distribution that is NOT one is paired with nothing;
//! * `ContinuousDeploymentPolicyInUse` is "You cannot delete a continuous deployment policy
//!   that is associated with a primary distribution", so the staging distribution's pairing
//!   does not hold a policy back from being deleted, while a primary distribution naming it
//!   does.
//!
//! The rows differ along what the rules generalise over: which of the two traffic
//! configurations a policy carries (and whether it carries one at all), which spelling the
//! request states it in, the weight at a published bound and between them, session stickiness
//! at both bounds and between them, the header name and value, the direction the update
//! switches the configuration in, and how many staging distributions one policy names.
//!
//! The harness (the router, the request helpers and the element scanner) is the lifecycle
//! suite's, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MAX_SESSION_STICKINESS_TTL, MAX_TRAFFIC_WEIGHT, MIN_SESSION_STICKINESS_TTL, MIN_TRAFFIC_WEIGHT,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_mode_immutable::get_distribution_config;
use crate::continuous_deployment_policies::{create_policy, get_policy, staging_domains, Traffic};
use crate::continuous_deployment_policy_update::update_policy;
use crate::distribution_copy::copy_distribution;
use crate::distribution_lifecycle::{
    call, config as distribution_config, create_distribution, emulator, get_distribution,
    update_distribution, Answer, Node, API_VERSION,
};
use crate::origin_access_control_origin_type_set::{as_read, enum_values, model_shapes};

/// The published model snapshot this crate is generated from, embedded at compile time so the
/// local declaration is checked against the model rather than against a copy of it.
const SNAPSHOT: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json"
));

/// The overlay model the configuration type is generated from, embedded for the same reason:
/// what it restates of the snapshot must still match it.
const OVERLAY: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/smithy-model/local-additions-continuous-deployment-policy-config.json"
));

/// The shape the overlay declares with members of its own, and the members it adds to it —
/// each targeting the shape the snapshot gives the same value inside `TrafficConfig`.
const CONFIG_SHAPE: &str = "com.amazonaws.cloudfront#ContinuousDeploymentPolicyConfig";
const ADDED_MEMBERS: &[(&str, &str)] = &[
    ("Type", "com.amazonaws.cloudfront#ContinuousDeploymentPolicyType"),
    (
        "SingleWeightPolicyConfig",
        "com.amazonaws.cloudfront#ContinuousDeploymentSingleWeightConfig",
    ),
    (
        "SingleHeaderPolicyConfig",
        "com.amazonaws.cloudfront#ContinuousDeploymentSingleHeaderConfig",
    ),
];

/// The overlay restates the snapshot's own declaration of the configuration and adds exactly
/// the three elements CloudFront serializes on it, each targeting the shape the snapshot
/// gives that value inside `TrafficConfig`. A snapshot refreshed with those elements — or
/// with a member, a target or a trait the overlay does not restate — fails here, and the
/// local declaration should then give way to the modelled shape.
#[test]fn the_overlay_restates_the_snapshot_and_adds_only_the_serialized_elements() {
    let snapshot = model_shapes(SNAPSHOT);
    let overlay = model_shapes(OVERLAY);

    for (shape_id, declared) in overlay
        .as_object()
        .expect("the overlay carries a shapes object")
    {
        let case = shape_id.as_str();
        let modelled = &snapshot[case];
        assert!(
            !modelled.is_null(),
            "case {case}: the overlay restates a shape the snapshot does not declare"
        );
        assert_eq!(
            declared["type"], modelled["type"],
            "case {case}: expected the type the snapshot gives it, got {}",
            declared["type"]
        );
        // What an enumerated shape is read for is the SET of values its members carry — a
        // member of the configuration targeting it is admitted and refused against that set
        // — so a restated enum states the snapshot's own values and no others.
        if declared["type"] == serde_json::json!("enum") {
            assert_eq!(
                enum_values(declared),
                enum_values(modelled),
                "case {case}: expected the values the snapshot declares ({:?}), got {:?}",
                enum_values(modelled),
                enum_values(declared)
            );
        }
    }

    // The configuration itself: every member the snapshot declares, restated as codegen reads
    // it, plus the three the service serializes and nothing else.
    let declared = &overlay[CONFIG_SHAPE]["members"];
    let modelled = &snapshot[CONFIG_SHAPE]["members"];
    for (member, declaration) in modelled
        .as_object()
        .expect("the snapshot declares the configuration's members")
    {
        assert_eq!(
            as_read(&declared[member]),
            as_read(declaration),
            "case {CONFIG_SHAPE}${member}: expected the declaration the snapshot states, got {}",
            declared[member]
        );
    }
    for (member, target) in ADDED_MEMBERS {
        assert!(
            modelled[member].is_null(),
            "case {CONFIG_SHAPE}${member}: the snapshot now declares it, so the local \
             declaration should give way to the modelled shape"
        );
        assert_eq!(
            declared[member]["target"].as_str(),
            Some(*target),
            "case {CONFIG_SHAPE}${member}: expected it to target {target}, got {}",
            declared[member]["target"]
        );
        // The target is the shape the snapshot gives the same value inside `TrafficConfig`,
        // so the two spellings carry one configuration rather than two look-alikes.
        let nested = member.replace("PolicyConfig", "Config");
        assert_eq!(
            snapshot["com.amazonaws.cloudfront#TrafficConfig"]["members"][&nested]["target"]
                .as_str(),
            Some(*target),
            "case {CONFIG_SHAPE}${member}: expected TrafficConfig${nested} to target \
             {target}, got {}",
            snapshot["com.amazonaws.cloudfront#TrafficConfig"]["members"][&nested]["target"]
        );
    }
    let stated: Vec<&String> = declared
        .as_object()
        .expect("the overlay declares the configuration's members")
        .keys()
        .collect();
    let expected = modelled
        .as_object()
        .expect("the snapshot declares the configuration's members")
        .len()
        + ADDED_MEMBERS.len();
    assert_eq!(
        stated.len(),
        expected,
        "case {CONFIG_SHAPE}: expected the snapshot's members plus only the three the service \
         serializes, got {stated:?}"
    );
}

// ---------------------------------------------------------------------------
// Calling the surface
// ---------------------------------------------------------------------------

/// `GET /2020-05-31/continuous-deployment-policy/{Id}/config` — the config-only read, whose
/// payload is the `ContinuousDeploymentPolicyConfig` itself.
async fn get_policy_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/continuous-deployment-policy/{id}/config"),
        None,
        None,
    )
    .await
}

/// `GET /2020-05-31/continuous-deployment-policy` — the listing whose summaries wrap the same
/// policy projection every read of one reports.
async fn list_policies(router: &MultiServiceRouter) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/continuous-deployment-policy"),
        None,
        None,
    )
    .await
}

/// `DELETE /2020-05-31/continuous-deployment-policy/{Id}` under the version token `if_match`.
async fn delete_policy(router: &MultiServiceRouter, id: &str, if_match: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/continuous-deployment-policy/{id}"),
        None,
        Some(if_match),
    )
    .await
}

// ---------------------------------------------------------------------------
// The two spellings one traffic configuration is stated in
// ---------------------------------------------------------------------------

/// WHICH spelling a request states the traffic configuration in.
#[derive(Debug, Clone, Copy)]
enum Spelling {
    /// The elements CloudFront's own wire carries on the configuration itself.
    Flattened,
    /// The `TrafficConfig` block the published model snapshot declares.
    Nested,
}

impl Spelling {
    /// The other one, which is what an update of the same policy states its replacement
    /// configuration in: one policy is written through both spellings in every row.
    fn other(self) -> Self {
        match self {
            Self::Flattened => Self::Nested,
            Self::Nested => Self::Flattened,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Flattened => "the flattened spelling",
            Self::Nested => "the TrafficConfig block",
        }
    }
}

/// The `ContinuousDeploymentPolicyConfig` document a client sends for `traffic`, stated in
/// `spelling` over the staging distribution domain names `dns_names`.
fn policy_xml(dns_names: &[String], enabled: bool, traffic: &Traffic, spelling: Spelling) -> String {
    let mut out = format!(
        "<ContinuousDeploymentPolicyConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <StagingDistributionDnsNames><Quantity>{}</Quantity><Items>",
        dns_names.len()
    );
    // `StagingDistributionDnsNameList`'s member is named `DnsName` in XML.
    for name in dns_names {
        out.push_str(&format!("<DnsName>{name}</DnsName>"));
    }
    out.push_str("</Items></StagingDistributionDnsNames>");
    out.push_str(&format!("<Enabled>{enabled}</Enabled>"));
    out.push_str(&traffic_xml(traffic, spelling));
    out.push_str("</ContinuousDeploymentPolicyConfig>");
    out
}

/// The traffic configuration `traffic`, as `spelling` states it: the same three values either
/// way, so the only difference between the two documents is where they sit.
fn traffic_xml(traffic: &Traffic, spelling: Spelling) -> String {
    let (kind, parameters) = match traffic {
        Traffic::None => return String::new(),
        Traffic::SingleWeight { weight, stickiness } => {
            let mut inner = format!("<Weight>{weight}</Weight>");
            if let Some((idle, maximum)) = stickiness {
                inner.push_str(&format!(
                    "<SessionStickinessConfig><IdleTTL>{idle}</IdleTTL>\
                     <MaximumTTL>{maximum}</MaximumTTL></SessionStickinessConfig>"
                ));
            }
            ("SingleWeight", inner)
        }
        Traffic::SingleHeader { header, value } => (
            "SingleHeader",
            format!("<Header>{header}</Header><Value>{value}</Value>"),
        ),
    };
    match spelling {
        Spelling::Flattened => format!(
            "<Type>{kind}</Type><{kind}PolicyConfig>{parameters}</{kind}PolicyConfig>"
        ),
        Spelling::Nested => format!(
            "<TrafficConfig><{kind}Config>{parameters}</{kind}Config>\
             <Type>{kind}</Type></TrafficConfig>"
        ),
    }
}

/// Assert that `config` — a `ContinuousDeploymentPolicyConfig` element the emulator answered
/// with — carries `traffic` in BOTH spellings, with the submitted values.
fn assert_traffic(config: &Node, traffic: &Traffic, case: &str, context: &str) {
    let (kind, parameters): (&str, Vec<(&str, String)>) = match traffic {
        Traffic::None => {
            for element in [
                "Type",
                "SingleWeightPolicyConfig",
                "SingleHeaderPolicyConfig",
                "TrafficConfig",
            ] {
                assert!(
                    config.at(element).is_none(),
                    "case {case} ({context}): a configuration that named no traffic \
                     configuration must report no {element}, got {:?}",
                    config.at(element).map(Node::name)
                );
            }
            return;
        }
        Traffic::SingleWeight { weight, stickiness } => {
            // The answer states the weight the way this API writes a floating-point member:
            // always with a fractional part
            // (`service_common::query_decimal_floats::decimal_float_text`, the one home for
            // that form), so a whole weight reads `0.0` rather than `0`.
            let mut parameters = vec![(
                "Weight",
                service_common::query_decimal_floats::decimal_float_text(*weight),
            )];
            match stickiness {
                Some((idle, maximum)) => {
                    parameters.push((
                        "SessionStickinessConfig/IdleTTL",
                        idle.to_string(),
                    ));
                    parameters.push((
                        "SessionStickinessConfig/MaximumTTL",
                        maximum.to_string(),
                    ));
                }
                None => parameters.push(("SessionStickinessConfig", String::new())),
            }
            ("SingleWeight", parameters)
        }
        Traffic::SingleHeader { header, value } => (
            "SingleHeader",
            vec![
                ("Header", header.clone()),
                ("Value", value.clone()),
            ],
        ),
    };

    // The type, in both spellings.
    for path in [
        "Type".to_string(),
        "TrafficConfig/Type".to_string(),
    ] {
        assert_eq!(
            config.text_at(&path),
            Some(kind),
            "case {case} ({context}): expected {path} {kind}, got {:?}",
            config.text_at(&path)
        );
    }
    // The configuration the type selects, in both spellings — and not the other one, which
    // the request did not state.
    let other = match kind {
        "SingleWeight" => "SingleHeader",
        _ => "SingleWeight",
    };
    for absent in [
        format!("{other}PolicyConfig"),
        format!("TrafficConfig/{other}Config"),
    ] {
        assert!(
            config.at(&absent).is_none(),
            "case {case} ({context}): a {kind} configuration must report no {absent}"
        );
    }
    for (member, expected) in parameters {
        for root in [
            format!("{kind}PolicyConfig"),
            format!("TrafficConfig/{kind}Config"),
        ] {
            let path = format!("{root}/{member}");
            if expected.is_empty() && member == "SessionStickinessConfig" {
                assert!(
                    config.at(&path).is_none(),
                    "case {case} ({context}): a weight configuration that named no session \
                     stickiness must report no {path}"
                );
                continue;
            }
            assert_eq!(
                config.text_at(&path),
                Some(expected.as_str()),
                "case {case} ({context}): expected {path} {expected:?}, got {:?}",
                config.text_at(&path)
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The round trip
// ---------------------------------------------------------------------------

/// One row: the configuration a create states, and the one an update replaces it with.
#[derive(Debug, Clone)]
struct Row {
    case: &'static str,
    /// The spelling the CREATE states its traffic configuration in; the update states its
    /// replacement in the other one ([`Spelling::other`]).
    spelling: Spelling,
    created: Traffic,
    replacement: Traffic,
}

/// The rows every assertion below is made over.
///
/// `MIN_TRAFFIC_WEIGHT`/`MAX_TRAFFIC_WEIGHT` are the published bounds of
/// `ContinuousDeploymentSingleWeightConfig$Weight` ("a decimal number between 0 and 0.15") and
/// `MIN_SESSION_STICKINESS_TTL`/`MAX_SESSION_STICKINESS_TTL` those of
/// `SessionStickinessConfig$IdleTTL`/`$MaximumTTL` ("300–3600 seconds"), read off the state
/// module rather than written here; each header name carries the documented `aws-cf-cd-`
/// prefix.
fn round_trip_table() -> Vec<Row> {
    vec![
        Row {
            case: "a weight at the lower bound becomes a header configuration",
            spelling: Spelling::Flattened,
            created: Traffic::SingleWeight {
                weight: MIN_TRAFFIC_WEIGHT,
                stickiness: None,
            },
            replacement: Traffic::SingleHeader {
                header: "aws-cf-cd-cohort".to_string(),
                value: "blue".to_string(),
            },
        },
        Row {
            case: "a weight at the upper bound, sticky at both TTL bounds, becomes a weight \
                   between them",
            spelling: Spelling::Nested,
            created: Traffic::SingleWeight {
                weight: MAX_TRAFFIC_WEIGHT,
                stickiness: Some((MIN_SESSION_STICKINESS_TTL, MAX_SESSION_STICKINESS_TTL)),
            },
            replacement: Traffic::SingleWeight {
                weight: 0.07,
                stickiness: Some((900, 1_800)),
            },
        },
        Row {
            case: "a header configuration becomes a sticky weight",
            spelling: Spelling::Flattened,
            created: Traffic::SingleHeader {
                header: "aws-cf-cd-release".to_string(),
                value: "candidate-2".to_string(),
            },
            replacement: Traffic::SingleWeight {
                weight: 0.02,
                stickiness: Some((MIN_SESSION_STICKINESS_TTL, 1_200)),
            },
        },
        Row {
            case: "no traffic configuration at all becomes a header one",
            spelling: Spelling::Nested,
            created: Traffic::None,
            replacement: Traffic::SingleHeader {
                header: "aws-cf-cd-variant-name".to_string(),
                value: "staged".to_string(),
            },
        },
        Row {
            case: "a header configuration becomes no traffic configuration at all",
            spelling: Spelling::Nested,
            created: Traffic::SingleHeader {
                header: "aws-cf-cd-x".to_string(),
                value: "1".to_string(),
            },
            replacement: Traffic::None,
        },
    ]
}

/// Whatever traffic configuration a request supplies — in either spelling — is what the
/// create echoes, both reads and the listing report, and an update replaces, in both
/// spellings and with the request's own values.
#[tokio::test]
async fn the_submitted_traffic_configuration_round_trips_in_both_spellings() {
    let router = emulator();

    for (index, row) in round_trip_table().into_iter().enumerate() {
        let case = row.case;
        let dns_names = staging_domains(&router, &format!("traffic-wire-{index}"), 1).await;

        let created = create_policy(
            &router,
            &policy_xml(&dns_names, true, &row.created, row.spelling),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201 from CreateContinuousDeploymentPolicy, got {} \
             with {}",
            created.status, created.raw
        );
        let id = created.root().text_at("Id").unwrap_or_default().to_string();
        let etag = created.header("etag").to_string();
        let context = format!("the create in {}", row.spelling.label());
        assert_traffic(
            created
                .root()
                .at("ContinuousDeploymentPolicyConfig")
                .unwrap_or_else(|| panic!("case {case}: the create carries no config")),
            &row.created,
            case,
            &context,
        );

        let read = get_policy(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected HTTP 200 from GetContinuousDeploymentPolicy, got {} with {}",
            read.status, read.raw
        );
        assert_traffic(
            read.root()
                .at("ContinuousDeploymentPolicyConfig")
                .unwrap_or_else(|| panic!("case {case}: the read carries no config")),
            &row.created,
            case,
            "the read",
        );

        let config_read = get_policy_config(&router, &id).await;
        assert_eq!(
            config_read.status, 200,
            "case {case}: expected HTTP 200 from GetContinuousDeploymentPolicyConfig, got {} \
             with {}",
            config_read.status, config_read.raw
        );
        assert_traffic(config_read.root(), &row.created, case, "the config read");

        let listed = list_policies(&router).await;
        let summarised = listed
            .root()
            .at("Items")
            .map(|items| items.children_named("ContinuousDeploymentPolicySummary"))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|summary| summary.at("ContinuousDeploymentPolicy"))
            .find(|policy| policy.text_at("Id") == Some(id.as_str()))
            .unwrap_or_else(|| panic!("case {case}: the listing carries no summary of {id}"));
        assert_traffic(
            summarised
                .at("ContinuousDeploymentPolicyConfig")
                .unwrap_or_else(|| panic!("case {case}: the summary carries no config")),
            &row.created,
            case,
            "a list summary",
        );

        // The REPLACEMENT, stated in the other spelling: the update replaces the whole
        // configuration, so what it states is what every later read reports.
        let replacement_spelling = row.spelling.other();
        let updated = update_policy(
            &router,
            &id,
            &policy_xml(&dns_names, true, &row.replacement, replacement_spelling),
            Some(&etag),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected HTTP 200 from UpdateContinuousDeploymentPolicy, got {} \
             with {}",
            updated.status, updated.raw
        );
        let context = format!("the update in {}", replacement_spelling.label());
        assert_traffic(
            updated
                .root()
                .at("ContinuousDeploymentPolicyConfig")
                .unwrap_or_else(|| panic!("case {case}: the update carries no config")),
            &row.replacement,
            case,
            &context,
        );
        let after = get_policy_config(&router, &id).await;
        assert_traffic(
            after.root(),
            &row.replacement,
            case,
            "the config read after the update",
        );
    }
}

// ---------------------------------------------------------------------------
// The pairing the create records
// ---------------------------------------------------------------------------

/// Creating a policy names the policy back on each STAGING distribution it names, an update
/// that moves the policy onto another one moves the pairing with it, and a staging
/// distribution's pairing does not hold the policy back from being deleted.
///
/// The rows differ along how many staging distributions one policy names.
#[tokio::test]
async fn creating_a_policy_pairs_it_with_the_staging_distributions_it_names() {
    let router = emulator();

    for (index, count) in [1usize, 2usize].into_iter().enumerate() {
        let case = if count == 1 {
            "one staging distribution"
        } else {
            "two staging distributions"
        };
        // The primary distribution, and the staging COPIES of it a continuous deployment
        // policy splits its production traffic to: `CopyDistribution` with `Staging` true is
        // what creates a distribution whose configuration says it is a staging one.
        let primary = create_distribution(
            &router,
            &distribution_config("pairing", &format!("ref-pairing-primary-{index}")).xml(),
        )
        .await;
        assert_eq!(
            primary.status, 201,
            "case {case}: expected HTTP 201 from CreateDistribution, got {} with {}",
            primary.status, primary.raw
        );
        let primary_id = primary.root().text_at("Id").unwrap_or_default().to_string();

        let mut staging: Vec<(String, String)> = Vec::new();
        for copy in 0..count {
            let copied = copy_distribution(
                &router,
                &primary_id,
                &format!("ref-pairing-staging-{index}-{copy}"),
                None,
                Some("true"),
                None,
            )
            .await;
            assert_eq!(
                copied.status, 201,
                "case {case}: expected HTTP 201 from CopyDistribution, got {} with {}",
                copied.status, copied.raw
            );
            staging.push((
                copied.root().text_at("Id").unwrap_or_default().to_string(),
                copied
                    .root()
                    .text_at("DomainName")
                    .unwrap_or_default()
                    .to_string(),
            ));
        }

        let domains: Vec<String> = staging.iter().map(|(_, domain)| domain.clone()).collect();
        let created = create_policy(
            &router,
            &policy_xml(
                &domains,
                true,
                &Traffic::SingleWeight {
                    weight: 0.05,
                    stickiness: None,
                },
                Spelling::Flattened,
            ),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected HTTP 201 from CreateContinuousDeploymentPolicy, got {} \
             with {}",
            created.status, created.raw
        );
        let policy_id = created.root().text_at("Id").unwrap_or_default().to_string();
        let policy_etag = created.header("etag").to_string();

        // Every staging distribution the policy names now names the policy back, through
        // both reads of its configuration.
        for (staging_id, _) in &staging {
            for (context, answer) in [
                ("GetDistribution", get_distribution(&router, staging_id).await),
                (
                    "GetDistributionConfig",
                    get_distribution_config(&router, staging_id).await,
                ),
            ] {
                let config = answer
                    .root()
                    .descendant("DistributionConfig")
                    .unwrap_or_else(|| {
                        panic!("case {case} ({context}): no DistributionConfig in {}", answer.raw)
                    });
                assert_eq!(
                    config.text_at("ContinuousDeploymentPolicyId"),
                    Some(policy_id.as_str()),
                    "case {case} ({context}): expected the staging distribution to name \
                     policy {policy_id:?}, got {:?}",
                    config.text_at("ContinuousDeploymentPolicyId")
                );
            }
        }

        // The PRIMARY names a policy only where a write of its own configuration says so:
        // `ContinuousDeploymentPolicyId` is a member of the configuration a caller submits.
        let read_primary = get_distribution(&router, &primary_id).await;
        assert_eq!(
            read_primary
                .root()
                .at("DistributionConfig")
                .and_then(|config| config.text_at("ContinuousDeploymentPolicyId")),
            Some(""),
            "case {case}: expected the primary to name no policy, got {:?}",
            read_primary.root().at("DistributionConfig")
                .and_then(|config| config.text_at("ContinuousDeploymentPolicyId"))
        );

        // The pairing FOLLOWS the policy's stored configuration: an update that moves the
        // policy onto another staging distribution moves the pairing with it, and the staging
        // distributions it no longer names name no policy.
        let moved_to = copy_distribution(
            &router,
            &primary_id,
            &format!("ref-pairing-moved-{index}"),
            None,
            Some("true"),
            None,
        )
        .await;
        assert_eq!(
            moved_to.status, 201,
            "case {case}: expected HTTP 201 from CopyDistribution, got {} with {}",
            moved_to.status, moved_to.raw
        );
        let moved_id = moved_to.root().text_at("Id").unwrap_or_default().to_string();
        let moved_domain = moved_to
            .root()
            .text_at("DomainName")
            .unwrap_or_default()
            .to_string();
        let updated = update_policy(
            &router,
            &policy_id,
            &policy_xml(
                &[moved_domain],
                true,
                &Traffic::SingleHeader {
                    header: "aws-cf-cd-moved".to_string(),
                    value: "on".to_string(),
                },
                Spelling::Nested,
            ),
            Some(&policy_etag),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected HTTP 200 moving the policy onto another staging \
             distribution, got {} with {}",
            updated.status, updated.raw
        );
        let policy_etag = updated.header("etag").to_string();
        let moved_read = get_distribution(&router, &moved_id).await;
        assert_eq!(
            moved_read
                .root()
                .at("DistributionConfig")
                .and_then(|config| config.text_at("ContinuousDeploymentPolicyId")),
            Some(policy_id.as_str()),
            "case {case}: expected the staging distribution the policy now names to name \
             policy {policy_id:?}, got {}",
            moved_read.raw
        );
        for (staging_id, _) in &staging {
            let dropped = get_distribution(&router, staging_id).await;
            assert_eq!(
                dropped
                    .root()
                    .at("DistributionConfig")
                    .and_then(|config| config.text_at("ContinuousDeploymentPolicyId")),
                Some(""),
                "case {case}: expected the staging distribution the policy no longer names to \
                 name no policy, got {}",
                dropped.raw
            );
        }

        // "You cannot delete a continuous deployment policy that is associated with a primary
        // distribution": no primary names this one, so the delete is accepted.
        let deleted = delete_policy(&router, &policy_id, &policy_etag).await;
        assert_eq!(
            deleted.status, 204,
            "case {case}: expected HTTP 204 deleting a policy only staging distributions \
             name, got {} with {}",
            deleted.status, deleted.raw
        );
    }
}

/// A domain name that resolves to a distribution serving its own production traffic names no
/// STAGING distribution, so the create pairs nothing with it — and once a PRIMARY
/// distribution names the policy, the policy cannot be deleted.
#[tokio::test]
async fn a_distribution_that_is_not_a_staging_one_is_paired_with_nothing() {
    let router = emulator();

    let row = distribution_config("not-staging", "ref-not-staging-primary");
    let created = create_distribution(&router, &row.xml()).await;
    assert_eq!(
        created.status, 201,
        "case not a staging distribution: expected HTTP 201 from CreateDistribution, got {} \
         with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    let domain = created
        .root()
        .text_at("DomainName")
        .unwrap_or_default()
        .to_string();

    let policy = create_policy(
        &router,
        &policy_xml(
            &[domain],
            true,
            &Traffic::SingleHeader {
                header: "aws-cf-cd-unpaired".to_string(),
                value: "yes".to_string(),
            },
            Spelling::Nested,
        ),
    )
    .await;
    assert_eq!(
        policy.status, 201,
        "case not a staging distribution: expected HTTP 201 from \
         CreateContinuousDeploymentPolicy, got {} with {}",
        policy.status, policy.raw
    );
    let policy_id = policy.root().text_at("Id").unwrap_or_default().to_string();
    let policy_etag = policy.header("etag").to_string();

    let read = get_distribution(&router, &id).await;
    assert_eq!(
        read.root()
            .at("DistributionConfig")
            .and_then(|config| config.text_at("ContinuousDeploymentPolicyId")),
        Some(""),
        "case not a staging distribution: expected the distribution to name no policy, got {}",
        read.raw
    );

    // The distribution's own configuration is what attaches a policy to a primary
    // distribution, and a policy a primary names cannot be released.
    let attached = update_distribution(
        &router,
        &id,
        &row.update_xml().replace(
            "</DistributionConfig>",
            &format!(
                "<ContinuousDeploymentPolicyId>{policy_id}</ContinuousDeploymentPolicyId>\
                 </DistributionConfig>"
            ),
        ),
        Some(&etag),
    )
    .await;
    assert_eq!(
        attached.status, 200,
        "case not a staging distribution: expected HTTP 200 attaching the policy, got {} \
         with {}",
        attached.status, attached.raw
    );
    let refused = delete_policy(&router, &policy_id, &policy_etag).await;
    assert_eq!(
        refused.status, 409,
        "case not a staging distribution: expected HTTP 409 deleting a policy a primary \
         names, got {} with {}",
        refused.status, refused.raw
    );
    assert!(
        refused.raw.contains("ContinuousDeploymentPolicyInUse"),
        "case not a staging distribution: expected ContinuousDeploymentPolicyInUse, got {}",
        refused.raw
    );
}
