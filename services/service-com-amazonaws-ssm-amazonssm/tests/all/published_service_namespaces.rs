// SPDX-License-Identifier: CC0-1.0

//! The SERVICE half of the `/aws/service/global-infrastructure` catalogue, end to end over
//! the front door.
//!
//! RULE under test: the services level of AWS's published Global Infrastructure catalogue
//! holds ONE `String` parameter per namespace AWS publishes a service under — "to view a
//! list of all AWS services" (AWS Systems Manager User Guide, "Calling AWS Region, service,
//! and endpoint public parameters") — whose `Value` is that namespace itself, whose `ARN` is
//! the account-less parameter ARN of its own name in the Region the read is made in, and
//! whose membership is the PUBLISHED set rather than a subset somebody seeded: a namespace
//! the catalogue publishes resolves, and a hierarchy read of the level enumerates every one
//! of them. A leaf the catalogue publishes nothing under is still the modelled miss.
//!
//! Every case goes through the wire a client uses: `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body (`OPERATIONS.md`, "Wire
//! protocol"). Nothing reaches into a state struct.
//!
//! The rows differ along what the rule generalises over — the FORM of the namespace (a bare
//! endpoint prefix, a hyphenated one, one carrying a digit, one starting with a capital) and
//! WHAT it names (a service with an API of its own, the data-plane half of a service whose
//! two surfaces are published separately, an offering whose API belongs to another service,
//! and an offering AWS has retired but still publishes a Region's offering of) — rather than
//! the handful of names a seed happened to hold.

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::global_infrastructure::PUBLISHED_SERVICES;

use crate::parameter_store::{call, error_code, REGION};
use crate::public_parameter_catalog::{
    emulator, listing, names, read_published, PUBLISHED_DATA_TYPE, PUBLISHED_TYPE,
};

/// The level the catalogue's service half is published at, as a client writes it.
const SERVICES_PATH: &str = "/aws/service/global-infrastructure/services";

/// The modelled class a name nothing publishes is reported as
/// (`smithy_query(query="operation", operation="GetParameter")`).
const NOT_FOUND: &str = "ParameterNotFound";

/// The fewest namespaces the published catalogue holds.
///
/// SOURCE: the service half of the published catalogue, which publishes one entry per
/// namespace AWS offers a service under — several hundred of them. The floor is what
/// separates the published membership from a hand-seeded sample of it: a catalogue carrying
/// only the couple of hundred best-known namespaces answers a walk of this level with a
/// listing that looks complete and is not.
const PUBLISHED_SERVICE_FLOOR: usize = 400;

/// One published namespace a case reads, and why it is in the class.
struct Published {
    case: &'static str,
    namespace: &'static str,
}

/// The namespaces the suites below read.
///
/// SOURCE: the service half of the published catalogue (the guide section above). Each row is
/// a namespace that catalogue publishes a parameter for, chosen for the FORM it has and the
/// kind of offering it names, so the table spans the class the rule covers instead of one
/// shape of name.
const PUBLISHED: &[Published] = &[
    Published {
        case: "a service whose namespace is its endpoint prefix",
        namespace: "ec2",
    },
    Published {
        case: "a hyphenated namespace",
        namespace: "customer-profiles",
    },
    Published {
        case: "a namespace the catalogue publishes with a capital",
        namespace: "AmazonGameLiftStreams",
    },
    Published {
        case: "the control-plane half of a service published under two namespaces",
        namespace: "iot",
    },
    Published {
        case: "the data-plane half of that same service",
        namespace: "iot-data",
    },
    Published {
        case: "a namespace carrying the generation of its API",
        namespace: "apigatewayv2",
    },
    Published {
        case: "an offering whose API belongs to another service",
        namespace: "fargate",
    },
    Published {
        case: "an offering AWS has retired and still publishes",
        namespace: "cloudenduremigration",
    },
    Published {
        case: "a namespace of a workflow service a client discovers here",
        namespace: "stepfunctions",
    },
];

/// The published name of one namespace.
fn published_name(namespace: &str) -> String {
    format!("{SERVICES_PATH}/{namespace}")
}

/// RULE: every published namespace resolves through the single read as the `String`
/// parameter the catalogue publishes — the name asked for, the namespace itself as the value,
/// the default data type its publisher records, and the account-less ARN of a parameter AWS
/// publishes in the Region the read was made in.
#[tokio::test]
async fn every_published_namespace_resolves_to_its_own_token() {
    let router = emulator();

    for row in PUBLISHED {
        let case = row.case;
        let asked = published_name(row.namespace);
        let reported = read_published(&router, &asked).await;
        assert_eq!(
            reported["Name"].as_str(),
            Some(asked.as_str()),
            "case {case:?}: expected the name asked for, got {reported}"
        );
        assert_eq!(
            reported["Type"].as_str(),
            Some(PUBLISHED_TYPE),
            "case {case:?}: expected Type {PUBLISHED_TYPE}, got {reported}"
        );
        assert_eq!(
            reported["DataType"].as_str(),
            Some(PUBLISHED_DATA_TYPE),
            "case {case:?}: expected the data type its publisher records, got {reported}"
        );
        assert_eq!(
            reported["Value"].as_str(),
            Some(row.namespace),
            "case {case:?}: expected the service's own namespace as the value, got {reported}"
        );
        assert_eq!(
            reported["ARN"].as_str(),
            Some(format!("arn:aws:ssm:{REGION}::parameter{asked}").as_str()),
            "case {case:?}: expected the account-less ARN of a published parameter, got \
             {reported}"
        );
    }
}

/// RULE: a hierarchy read of the services level enumerates the published MEMBERSHIP — one
/// parameter per published namespace, each once, in name order — and reading it changes
/// nothing a later caller sees.
#[tokio::test]
async fn the_services_level_enumerates_the_published_membership() {
    let router = emulator();
    let case = "the services level";
    let page = listing(&router, case, SERVICES_PATH, false).await;
    let listed = names(&page);

    assert!(
        listed.len() >= PUBLISHED_SERVICE_FLOOR,
        "case {case:?}: expected the published catalogue of at least \
         {PUBLISHED_SERVICE_FLOOR} namespaces, got {} names",
        listed.len()
    );
    assert_eq!(
        listed.len(),
        PUBLISHED_SERVICES.len(),
        "case {case:?}: expected one parameter per published namespace, got {} names",
        listed.len()
    );

    let mut sorted = listed.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(
        sorted, listed,
        "case {case:?}: expected each published namespace once, in name order, got {} names",
        listed.len()
    );

    for row in PUBLISHED {
        let expected = published_name(row.namespace);
        let found = page
            .iter()
            .find(|parameter| parameter["Name"].as_str() == Some(expected.as_str()))
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: expected {expected} among the {} enumerated namespaces, got none",
                    row.case,
                    listed.len()
                )
            });
        assert_eq!(
            found["Value"].as_str(),
            Some(row.namespace),
            "case {:?}: expected the enumerated row to publish its own namespace, got {found}",
            row.case
        );
    }

    // A read of the catalogue changes nothing: the same page is served again.
    let again = names(&listing(&router, case, SERVICES_PATH, false).await);
    assert_eq!(
        again, listed,
        "case {case:?}: expected a second read to report the same page, got {} names",
        again.len()
    );
}

/// RULE: a leaf of the services level the catalogue publishes nothing under is still the
/// modelled miss — the level is a published LISTING, not a tree that answers for any name a
/// caller invents.
#[tokio::test]
async fn a_namespace_the_catalogue_does_not_publish_is_a_miss() {
    let router = emulator();

    // (case, the leaf read) — each a token that is no namespace the catalogue publishes.
    let missing: &[(&str, &str)] = &[
        ("a token naming no service", "no-such-service"),
        ("a namespace spelled in the wrong case", "EC2"),
        ("the SDK client name rather than the namespace", "amazonec2"),
    ];
    for (case, leaf) in missing {
        let name = published_name(leaf);
        assert!(
            !PUBLISHED_SERVICES.contains(leaf),
            "case {case:?}: {leaf} must be no namespace of the published catalogue"
        );
        let (status, body): (u16, Value) =
            call(&router, "GetParameter", &json!({ "Name": name })).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected {name} to be a miss, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            NOT_FOUND,
            "case {case:?}: expected {NOT_FOUND} for {name}, got {body}"
        );
    }
}
