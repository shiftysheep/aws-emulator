// SPDX-License-Identifier: CC0-1.0

//! Which instance types a set of INSTANCE REQUIREMENTS names, end to end over the ec2Query
//! wire.
//!
//! RULE: `GetInstanceTypesFromInstanceRequirements` PREVIEWS the instance types a set of
//! attributes names — "returns a list of instance types with the specified instance
//! attributes. You can use the response to preview the instance types without launching
//! instances" — so every attribute the request carries narrows the published catalog (AND
//! across attributes, OR within one), an attribute the request leaves out takes the default
//! its member publishes, and a requirement set no instance type answers is served with an
//! EMPTY `instanceTypeSet` rather than refused. A requirement a client may state is therefore
//! admitted and MATCHED: the request asked which types match, and "none" is an answer.
//!
//! Refusing such a request instead reports a different decision: a client probing attributes is
//! told its request is invalid where the service answers that nothing matches.
//!
//! The facts each attribute is matched against are the ones `DescribeInstanceTypes` reports for
//! the same type, so this suite reads them back through that operation rather than writing the
//! catalog's figures down.
//!
//! The rows span what the rule generalises over: WHICH attribute narrows (architecture,
//! virtualization, a vCPU range, a memory range, the bare metal and burstable words, an
//! allowed pattern, an excluded pattern), the FORM of its value (a word, a range at its own
//! bounds, a wildcard pattern), and requirement sets that match many types, one type and none
//! at all.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code};
use super::wire::{param, Param};

/// The Region every call here is signed for: an instance type is a fact of the catalog, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// One call through the shared harness.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `InstanceRequirements.<member>` field.
fn requirement(member: &str, value: &str) -> Param {
    param(&format!("InstanceRequirements.{member}"), value)
}

/// The fields every row carries beside its own: one architecture, one virtualization type and
/// the two `@required` ranges, each stating no limit — "to specify no minimum limit, specify
/// `0`" (`VCpuCountRangeRequest$Min`) and "to specify no maximum limit, omit this parameter"
/// (`$Max`).
fn unbounded() -> Vec<Param> {
    vec![
        param("ArchitectureType.1", "x86_64"),
        param("VirtualizationType.1", "hvm"),
        requirement("VCpuCount.Min", "0"),
        requirement("MemoryMiB.Min", "0"),
    ]
}

/// [`unbounded`] with `attributes` put on top: a field a row states REPLACES the shared one of
/// the same name rather than being sent beside it, because one parameter list names one value
/// per key.
fn with(attributes: Vec<Param>) -> Vec<Param> {
    let mut params: Vec<Param> = unbounded()
        .into_iter()
        .filter(|(name, _)| !attributes.iter().any(|(stated, _)| stated == name))
        .collect();
    params.extend(attributes);
    params
}

/// The instance types a served preview reports.
async fn previewed(
    case: &str,
    router: &MultiServiceRouter,
    params: &[Param],
) -> BTreeSet<String> {
    let (status, body) = api(router, "GetInstanceTypesFromInstanceRequirements", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the preview must be served, got {status} with {body}"
    );
    elements(&body, "instanceType").into_iter().collect()
}

/// One row: the attributes it adds to [`unbounded`], a type it must report and a type it must
/// not.
struct Row {
    case: &'static str,
    attributes: Vec<Param>,
    /// A type the published catalog answers these attributes with.
    names: &'static str,
    /// A type the catalog does NOT answer them with.
    leaves_out: &'static str,
}

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no attribute but the defaults",
            attributes: Vec::new(),
            names: "m5.large",
            // "Default: `excluded`" (`BurstablePerformance`), so a T instance is left out of a
            // set that says nothing about burstable performance.
            leaves_out: "t3.micro",
        },
        Row {
            case: "the burstable word that admits only T instances",
            attributes: vec![requirement("BurstablePerformance", "required")],
            names: "t3.micro",
            leaves_out: "m5.large",
        },
        Row {
            case: "the bare metal word that admits only bare metal types",
            attributes: vec![requirement("BareMetal", "required")],
            names: "m5.metal",
            leaves_out: "m5.large",
        },
        Row {
            case: "an allowed pattern naming one family",
            attributes: vec![requirement("AllowedInstanceType.1", "m5.*")],
            names: "m5.large",
            leaves_out: "c5.large",
        },
        Row {
            case: "an excluded pattern naming one family",
            attributes: vec![requirement("ExcludedInstanceType.1", "m5.*")],
            names: "c5.large",
            leaves_out: "m5.large",
        },
        Row {
            case: "a vCPU range that admits the smaller size alone",
            attributes: vec![
                requirement("VCpuCount.Min", "2"),
                requirement("VCpuCount.Max", "2"),
            ],
            names: "m5.large",
            leaves_out: "m5.xlarge",
        },
        Row {
            case: "a memory range that admits the larger size alone",
            attributes: vec![
                requirement("MemoryMiB.Min", "16384"),
                requirement("MemoryMiB.Max", "16384"),
            ],
            names: "m5.xlarge",
            leaves_out: "m5.large",
        },
        Row {
            case: "an architecture only another family answers",
            attributes: vec![param("ArchitectureType.1", "arm64")],
            names: "m6g.large",
            leaves_out: "m5.large",
        },
        Row {
            // The catalog publishes a processor's manufacturer as AWS PRINTS it (`Intel`,
            // `AMD`), while the member declares the API word (`intel`, `amd`).
            case: "the AMD processors alone",
            attributes: vec![requirement("CpuManufacturer.1", "amd")],
            names: "m5a.large",
            leaves_out: "m5.large",
        },
        Row {
            case: "the Intel processors alone",
            attributes: vec![requirement("CpuManufacturer.1", "intel")],
            names: "m5.large",
            leaves_out: "m5a.large",
        },
        Row {
            // The same two spellings for an accelerator's manufacturer (`NVIDIA`/`nvidia`).
            case: "an accelerator manufacturer and at least one device",
            attributes: vec![
                requirement("AcceleratorManufacturer.1", "nvidia"),
                requirement("AcceleratorCount.Min", "1"),
            ],
            names: "g5.xlarge",
            leaves_out: "m5.large",
        },
        Row {
            // And for a device NAME (`Inferentia`/`inferentia`).
            case: "an accelerator named by the request",
            attributes: vec![
                requirement("AcceleratorName.1", "inferentia"),
                requirement("AcceleratorCount.Min", "1"),
            ],
            names: "inf1.xlarge",
            leaves_out: "g5.xlarge",
        },
    ]
}

/// Every attribute narrows the catalog by the figures `DescribeInstanceTypes` publishes.
#[tokio::test]
async fn each_attribute_narrows_the_published_catalog() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in rows() {
        let case = row.case;
        let params = with(row.attributes.clone());
        let reported = previewed(case, &router, &params).await;
        assert!(
            reported.contains(row.names),
            "case {case:?}: expected {:?} among the reported types, got {reported:?}",
            row.names
        );
        assert!(
            !reported.contains(row.leaves_out),
            "case {case:?}: expected {:?} to be left out, got {reported:?}",
            row.leaves_out
        );
    }
}

/// The types a preview reports are the ones `DescribeInstanceTypes` reports the same
/// attributes for: the two reads of one catalog cannot disagree.
#[tokio::test]
async fn a_previewed_type_describes_as_one_that_satisfies_the_attributes() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "two vCPUs and eight gibibytes";
    let params = with(vec![
        requirement("VCpuCount.Min", "2"),
        requirement("VCpuCount.Max", "2"),
        requirement("MemoryMiB.Min", "8192"),
        requirement("MemoryMiB.Max", "8192"),
        requirement("AllowedInstanceType.1", "m5*.*"),
    ]);
    let reported = previewed(case, &router, &params).await;
    assert!(
        !reported.is_empty(),
        "case {case:?}: the catalog must answer these attributes with at least one type"
    );

    for instance_type in &reported {
        let (status, body) = api(
            &router,
            "DescribeInstanceTypes",
            &[param("InstanceType.1", instance_type)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeInstanceTypes for {instance_type} must be served, got \
             {status} with {body}"
        );
        assert_eq!(
            element(&body, "defaultVCpus").as_deref(),
            Some("2"),
            "case {case:?}: {instance_type} is reported for a two-vCPU requirement, so the \
             catalog must publish two, got {:?}",
            element(&body, "defaultVCpus")
        );
        assert_eq!(
            element(&body, "sizeInMiB").as_deref(),
            Some("8192"),
            "case {case:?}: {instance_type} is reported for an 8192 MiB requirement, got {:?}",
            element(&body, "sizeInMiB")
        );
    }
}

/// A requirement a client may state is MATCHED rather than refused, and a set nothing answers
/// is an empty `instanceTypeSet` — including a requirement list longer than the model's own
/// bound, which the recorded traffic has EC2 serving.
#[tokio::test]
async fn a_requirement_set_nothing_answers_is_served_with_an_empty_set() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the attributes the row adds)
    let rows: Vec<(&str, Vec<Param>)> = vec![
        (
            "an allowed pattern no instance type answers",
            vec![requirement("AllowedInstanceType.1", "sim2real.*")],
        ),
        (
            // At the entry length `AllowedInstanceType` publishes (1..30), which is a value a
            // client may state.
            "an allowed pattern at the published entry length",
            vec![requirement("AllowedInstanceType.1", &"a".repeat(30))],
        ),
        (
            "an excluded pattern at the published entry length",
            vec![
                requirement("ExcludedInstanceType.1", &"b".repeat(30)),
                requirement("AllowedInstanceType.1", "sim2real.*"),
            ],
        ),
        (
            // Past the three `ArchitectureTypes` publishes: the recorded traffic has EC2
            // admitting a fourth and answering with the types the set matches.
            "a fourth architecture type, past the published list bound",
            vec![
                param("ArchitectureType.2", "arm64"),
                param("ArchitectureType.3", "i386"),
                param("ArchitectureType.4", "x86_64_mac"),
                requirement("AllowedInstanceType.1", "sim2real.*"),
            ],
        ),
        (
            "an architecture the catalog publishes for no instance type",
            vec![param("ArchitectureType.1", "sim2real")],
        ),
        (
            "a vCPU floor no instance type reaches",
            vec![requirement("VCpuCount.Min", "1000000")],
        ),
    ];

    for (case, attributes) in rows {
        let params = with(attributes);
        let reported = previewed(case, &router, &params).await;
        assert!(
            reported.is_empty(),
            "case {case:?}: expected no instance type at all, got {reported:?}"
        );
    }
}

/// A requirement PAST what its member publishes is a value no client may state: an entry one
/// character past the published length is refused, which is the other side of the bound the
/// row above states at it.
#[tokio::test]
async fn an_entry_past_the_published_length_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the attribute the row adds)
    let rows: Vec<(&str, Vec<Param>)> = vec![
        (
            "an allowed pattern one character past the published entry length",
            vec![requirement("AllowedInstanceType.1", &"a".repeat(31))],
        ),
        (
            "an excluded pattern one character past the published entry length",
            vec![requirement("ExcludedInstanceType.1", &"b".repeat(31))],
        ),
    ];

    for (case, attributes) in rows {
        let params = with(attributes);
        let (status, body) = api(&router, "GetInstanceTypesFromInstanceRequirements", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the preview to be refused, got {status} with {body}"
        );
    }
}

/// The two `@required` lists have to be there: a preview that narrows by neither is not the
/// request this operation answers.
#[tokio::test]
async fn a_preview_that_names_no_architecture_or_virtualization_is_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the fields the request leaves out, the member the refusal names as the model
    // declares it)
    let rows: [(&str, &str, &str); 2] = [
        (
            "no architecture type",
            "ArchitectureType.1",
            "ArchitectureTypes",
        ),
        (
            "no virtualization type",
            "VirtualizationType.1",
            "VirtualizationTypes",
        ),
    ];

    for (case, left_out, named) in rows {
        let params: Vec<Param> = unbounded()
            .into_iter()
            .filter(|(name, _)| name != left_out)
            .collect();
        let (status, body) = api(&router, "GetInstanceTypesFromInstanceRequirements", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the preview to be refused, got {status} with {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "MissingParameter",
            "case {case:?}: expected MissingParameter, got {code:?} in {body}"
        );
        let message = element(&body, "Message").unwrap_or_default();
        assert!(
            message.contains(named),
            "case {case:?}: the refusal names the parameter the request left out, got \
             {message:?}"
        );
    }
}

/// The preview pages: a page carries at most the types the request asked for, the token names
/// where the next page starts, and the pages together are the whole answer in instance type
/// order.
#[tokio::test]
async fn the_preview_pages_in_instance_type_order() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "one M5 family, paged two at a time";
    let params = with(vec![requirement("AllowedInstanceType.1", "m5.*")]);

    let whole: Vec<String> = {
        let (status, body) = api(&router, "GetInstanceTypesFromInstanceRequirements", &params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the unpaged preview must be served, got {status} with {body}"
        );
        assert_eq!(
            element(&body, "nextToken"),
            None,
            "case {case:?}: a preview that reports every type carries no token: {body}"
        );
        elements(&body, "instanceType")
    };
    assert!(
        whole.len() > 2,
        "case {case:?}: the family must hold more than one page's worth, got {whole:?}"
    );
    let mut sorted = whole.clone();
    sorted.sort();
    assert_eq!(
        whole, sorted,
        "case {case:?}: the preview reports its types in instance type order, got {whole:?}"
    );

    let mut paged: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut page_params = params.clone();
        page_params.push(param("MaxResults", "2"));
        if let Some(token) = token.as_deref() {
            page_params.push(param("NextToken", token));
        }
        let (status, body) = api(
            &router,
            "GetInstanceTypesFromInstanceRequirements",
            &page_params,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: each page must be served, got {status} with {body}"
        );
        let page = elements(&body, "instanceType");
        assert!(
            page.len() <= 2,
            "case {case:?}: a page carries at most the types asked for, got {page:?}"
        );
        paged.extend(page);
        token = element(&body, "nextToken");
        if token.is_none() {
            break;
        }
        assert!(
            paged.len() <= whole.len(),
            "case {case:?}: the pages must not repeat a type, got {paged:?}"
        );
    }
    assert_eq!(
        paged, whole,
        "case {case:?}: the pages together are the whole answer, got {paged:?}"
    );
}
