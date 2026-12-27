// SPDX-License-Identifier: CC0-1.0

//! The SPELLING and the VALUE a launch template's market options carry, end to end over the
//! ec2Query wire.
//!
//! RULE: a launch template holds launch PARAMETERS rather than a launch, so the value a
//! request gives one of them is STORED AND REPORTED AS SENT — its spelling included, and a
//! value outside the member's own value set too: "the error codes and error messages that are
//! returned for the parameters or parameter combinations that are not valid when a new launch
//! template or new version of a launch template is created" (`ValidationWarning`) is the
//! channel such a parameter is answered on, and the LAUNCH that tries to use it is what refuses
//! it. Every reader therefore reports the value the request sent: the write's own answer and
//! `DescribeLaunchTemplateVersions` alike.
//!
//! Judging those values at the boundary instead refuses the whole launch path: no version is
//! created, and the read of that version has nothing to report.
//!
//! The rows span what the rule generalises over: WHICH value is named (a declared member of the
//! catalog, a hyphenated one, the longest one, a word the catalog does not hold at all), the
//! CASE it is spelled in (as declared, capitalised, upper, mixed) and the WRITER that stored it
//! (`CreateLaunchTemplate`'s first version and `CreateLaunchTemplateVersion`'s later one). The
//! same rule at another depth of the same parameters — the placement's tenancy — is the last
//! test here, and the boundary's own half of it is pinned against the generated schemas in
//! `crate::service::launch_template_instance_types`.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element};
use super::wire::{child, document, param, Param};

/// The Region every call here is signed for: a launch template carries no Region member, so
/// the Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// The version number a create stores, read off the crate's own definition of it.
const FIRST_VERSION: i64 = service_com_amazonaws_ec2_amazonec2::state::FIRST_LAUNCH_TEMPLATE_VERSION;

/// One call through the shared harness.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `LaunchTemplateData.InstanceMarketOptions.MarketType` field.
fn market_type(value: &str) -> Param {
    param(
        "LaunchTemplateData.InstanceMarketOptions.MarketType",
        value,
    )
}

/// The `marketType` the version numbered `number` reports in `body`, read off the TREE so the
/// member is taken from the version asked about.
fn reported_market_type(case: &str, body: &str, number: i64) -> Option<String> {
    let parsed = document(case, body);
    let version = parsed
        .descendants()
        .filter(|node| node.is_element())
        .find(|node| {
            child(*node, "versionNumber")
                .and_then(|inner| inner.text())
                .is_some_and(|text| text == number.to_string())
        })
        .unwrap_or_else(|| panic!("case {case:?}: no version {number} in {body}"));
    let data = child(version, "launchTemplateData")
        .unwrap_or_else(|| panic!("case {case:?}: version {number} reports no data: {body}"));
    child(data, "instanceMarketOptions").and_then(|options| {
        child(options, "marketType").map(|member| member.text().unwrap_or_default().to_string())
    })
}

/// One row: the value a request sends for the market type, which every reader must report
/// back.
struct Row {
    case: &'static str,
    sent: &'static str,
}

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the declared spelling",
            sent: "spot",
        },
        Row {
            // The recorded client's spelling.
            case: "the declared value capitalised",
            sent: "Spot",
        },
        Row {
            case: "the declared value in upper case",
            sent: "SPOT",
        },
        Row {
            case: "the declared value in mixed case",
            sent: "sPoT",
        },
        Row {
            // Another member of the same catalog, which the recorded case did not name:
            // `smithy_query(query="shape",shape="MarketType")` declares `[spot,
            // capacity-block, interruptible-capacity-reservation, on-demand]`.
            case: "a hyphenated member of the catalog, as declared",
            sent: "capacity-block",
        },
        Row {
            case: "that hyphenated member capitalised on both words",
            sent: "Capacity-Block",
        },
        Row {
            case: "the on-demand market in upper case",
            sent: "ON-DEMAND",
        },
        Row {
            case: "the longest member of the catalog, as declared",
            sent: "interruptible-capacity-reservation",
        },
        Row {
            case: "a word the catalog does not hold",
            sent: "sim2real",
        },
        Row {
            case: "a word the catalog does not hold, spelled like one that it does",
            sent: "spotty",
        },
    ]
}

/// The id of a template whose first version carries `data`, or a panic naming the case.
async fn create_template(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    data: &[Param],
) -> String {
    let mut params = vec![param("LaunchTemplateName", name)];
    params.extend(data.iter().cloned());
    let (status, body) = api(router, "CreateLaunchTemplate", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate must be served, got {status} with {body}"
    );
    element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the id it minted: {body}"))
}

/// The body `DescribeLaunchTemplateVersions` answers for one template.
async fn described(case: &str, router: &MultiServiceRouter, launch_template_id: &str) -> String {
    let (status, body) = api(
        router,
        "DescribeLaunchTemplateVersions",
        &[param("LaunchTemplateId", launch_template_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeLaunchTemplateVersions must be served, got {status} with {body}"
    );
    body
}

/// Every writer stores the value its request gave, and every reader reports it back.
#[tokio::test]
async fn a_launch_templates_market_type_is_stored_and_reported_as_the_request_sent_it() {
    let (router, _engine) = super::ec2_query::emulator();

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let sent = market_type(row.sent);
        let expected = row.sent;

        // Writer 1: the create of a template, whose first version carries the market options.
        let name = format!("market.as-sent.{index}");
        let params = vec![param("LaunchTemplateName", &name), sent.clone()];
        let (status, body) = api(&router, "CreateLaunchTemplate", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateLaunchTemplate must be served, got {status} with {body}"
        );
        let launch_template_id = element(&body, "launchTemplateId").unwrap_or_else(|| {
            panic!("case {case:?}: the create must report the id it minted: {body}")
        });
        let first = described(case, &router, &launch_template_id).await;
        let reported = reported_market_type(case, &first, FIRST_VERSION);
        assert_eq!(
            reported.as_deref(),
            Some(expected),
            "case {case:?}: the first version must report the spelling the create sent, got \
             {reported:?} in {first}"
        );

        // Writer 2: a new version of a template whose first version named another parameter,
        // read off the write's own answer and off the projection a client reads.
        let base = create_template(
            case,
            &router,
            &format!("market.as-sent.base.{index}"),
            &[param("LaunchTemplateData.KernelId", "aki-00000000000000001")],
        )
        .await;
        let (status, body) = api(
            &router,
            "CreateLaunchTemplateVersion",
            &[param("LaunchTemplateId", &base), sent.clone()],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateLaunchTemplateVersion must be served, got {status} with {body}"
        );
        let next = FIRST_VERSION + 1;
        let answered = reported_market_type(case, &body, next);
        assert_eq!(
            answered.as_deref(),
            Some(expected),
            "case {case:?}: the version's own answer must report the spelling it was sent, got \
             {answered:?} in {body}"
        );
        let read_back = described(case, &router, &base).await;
        let reported = reported_market_type(case, &read_back, next);
        assert_eq!(
            reported.as_deref(),
            Some(expected),
            "case {case:?}: the read of the stored version must report that same spelling, got \
             {reported:?} in {read_back}"
        );
    }
}

/// The same rule at another launch parameter: a placement TENANCY outside its own catalog is
/// stored as given and reported back, which is what the recorded traffic has EC2 doing with
/// one — so the rule is about the launch parameters a template holds rather than about one
/// member.
#[tokio::test]
async fn a_placement_tenancy_outside_its_catalog_is_stored_as_given() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the tenancy the request sends)
    let rows: [(&str, &str); 4] = [
        ("a declared tenancy", "dedicated"),
        ("a declared tenancy in another case", "Dedicated"),
        ("a word the catalog does not hold", "sim2real"),
        ("a word that reads like a declared one", "defaulted"),
    ];

    for (index, (case, tenancy)) in rows.iter().enumerate() {
        let name = format!("tenancy.as-sent.{index}");
        let (status, body) = api(
            &router,
            "CreateLaunchTemplate",
            &[
                param("LaunchTemplateName", &name),
                param("LaunchTemplateData.Placement.Tenancy", tenancy),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateLaunchTemplate must be served, got {status} with {body}"
        );
        let launch_template_id = element(&body, "launchTemplateId").unwrap_or_else(|| {
            panic!("case {case:?}: the create must report the id it minted: {body}")
        });
        let read_back = described(case, &router, &launch_template_id).await;
        let reported = element(&read_back, "tenancy");
        assert_eq!(
            reported.as_deref(),
            Some(*tenancy),
            "case {case:?}: the stored version must report the tenancy as sent, got \
             {reported:?} in {read_back}"
        );
    }
}

/// A version that INHERITS its market options from a source version reports the spelling that
/// source was written with, and a version that overwrites them reports its own: the stored
/// value travels with the parameters rather than being re-read.
#[tokio::test]
async fn an_inherited_market_type_keeps_the_spelling_its_source_was_written_with() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "inherited market options";
    let launch_template_id = create_template(
        case,
        &router,
        "market.as-sent.inherited",
        &[market_type("Spot")],
    )
    .await;

    // A version naming the source and no market options at all: "if you specify additional
    // launch parameters for the new version, they overwrite any corresponding launch
    // parameters inherited from the source version" — this one specifies none.
    let (status, body) = api(
        &router,
        "CreateLaunchTemplateVersion",
        &[
            param("LaunchTemplateId", &launch_template_id),
            param("SourceVersion", &FIRST_VERSION.to_string()),
            param("LaunchTemplateData.KernelId", "aki-00000000000000002"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the inheriting version must be served, got {status} with {body}"
    );
    let inherited = reported_market_type(case, &body, FIRST_VERSION + 1);
    assert_eq!(
        inherited.as_deref(),
        Some("Spot"),
        "case {case:?}: the inherited market type keeps its source's spelling, got \
         {inherited:?} in {body}"
    );

    // And a version that DOES name its own market options reports its own spelling.
    let (status, body) = api(
        &router,
        "CreateLaunchTemplateVersion",
        &[
            param("LaunchTemplateId", &launch_template_id),
            param("SourceVersion", &FIRST_VERSION.to_string()),
            market_type("CAPACITY-BLOCK"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the overwriting version must be served, got {status} with {body}"
    );
    let overwritten = reported_market_type(case, &body, FIRST_VERSION + 2);
    assert_eq!(
        overwritten.as_deref(),
        Some("CAPACITY-BLOCK"),
        "case {case:?}: a version that names its own market type reports it, got \
         {overwritten:?} in {body}"
    );
}
