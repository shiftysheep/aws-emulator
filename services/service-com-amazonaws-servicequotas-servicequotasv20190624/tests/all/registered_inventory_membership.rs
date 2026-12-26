// SPDX-License-Identifier: CC0-1.0

//! WHAT THE INTEGRATED-SERVICE INVENTORY ENUMERATES, and what it does not.
//!
//! THE RULE, stated over the inventory rather than over one entry: `ListServices`
//! enumerates exactly the `(ServiceCode, ServiceName)` pairs Service Quotas has
//! REGISTERED as integrated — one `ServiceInfo` per registered code, ordered by
//! `ServiceCode` — and nothing else. What makes a code a member is AWS's registration
//! of it, not that this emulator can say something about the service: a code whose
//! published default quotas the catalog carries is served by the quota listings
//! without being enumerated, because a quota row is a statement about a quota and
//! never a registration.
//!
//! The model states none of this membership (`smithy_query(query="operation",
//! operation="ListServices")`: output `{NextToken, Services:
//! ServiceInfoListDefinition}`, `@paginated(items=Services, pageSize=MaxResults)`;
//! `smithy_query(query="shape", shape="ServiceInfo")`: `{ServiceCode @length 1..63
//! @pattern ^[a-zA-Z][a-zA-Z0-9-]{1,63}$, ServiceName}`), so the inventory AWS
//! publishes is the only authority for it.
//!
//! What this suite owns, and what it does NOT: `inventory_registered_display_names.rs`
//! owns that a registered code is discoverable at every page size, and
//! `integrated_service_display_names.rs` the FORM of a display name. This suite owns
//! MEMBERSHIP in both directions — a registered code is enumerated under its registered
//! name, and a code AWS does not register is enumerated at no page size and at no
//! endpoint, while the quota plane of such a code is left exactly as it was.
//!
//! The harness (`client`, `emulator`, `service_inventory`, `walk_pages`) is the one
//! `quota_workflow.rs` owns.

use serde_json::json;

use service_com_amazonaws_servicequotas_servicequotasv20190624::state::MAX_PAGE_SIZE;

use crate::quota_workflow::{client, emulator, service_inventory, walk_pages, Client};

/// One row of AWS's integrated-service inventory.
struct Registered {
    code: &'static str,
    name: &'static str,
    /// What makes this row a different case of the rule from the others.
    form: &'static str,
}

/// Codes the inventory REGISTERS, with the display name it registers for each.
///
/// SOURCE: AWS's own integrated-service inventory — the `ServiceInfo{ServiceCode,
/// ServiceName}` pairs `aws service-quotas list-services` reports (the model
/// enumerates no catalog).
///
/// The rows span what the membership rule generalises over: a plane registered beside
/// the product it belongs to, a single-word code, a hyphenated code, a code sorting
/// next to a registered sibling, a three-letter code, and codes the catalog carries no
/// quota rows for at all — plus `lightsail` and `elemental-inference`, which no report
/// behind this suite names.
const REGISTERED: &[Registered] = &[
    Registered {
        code: "amplifygen3",
        name: "AWS Amplify Gen3",
        form: "a plane registered beside the product it belongs to",
    },
    Registered {
        code: "assurance",
        name: "AWS Assurance",
        form: "a single-word code under the AWS prefix",
    },
    Registered {
        code: "cloudwatchprofiles",
        name: "Amazon CloudWatch Profiles",
        form: "one of several planes of one product family",
    },
    Registered {
        code: "end-user-messaging",
        name: "AWS End User Messaging",
        form: "a code carrying two hyphens",
    },
    Registered {
        code: "network-security-manager",
        name: "AWS Network Security Manager",
        form: "a long hyphenated code",
    },
    Registered {
        code: "osm",
        name: "Amazon OpenSearch Memory",
        form: "a three-letter code of a product registered under another code too",
    },
    Registered {
        code: "lightsail",
        name: "Amazon Lightsail",
        form: "a code whose published quota rows this catalog carries",
    },
    Registered {
        code: "elemental-inference",
        name: "AWS Elemental Inference",
        form: "a hyphenated code sorting next to a registered sibling",
    },
];

/// Codes AWS's inventory does NOT register, and whether this catalog carries published
/// default quotas for the code.
///
/// SOURCE: the same inventory — these codes are absent from the pairs it reports. The
/// rows span both sides of the half of the rule they are here for: codes whose
/// published default quotas this catalog DOES carry (so enumerating them would be the
/// catalog registering a code on AWS's behalf) and codes it carries none for.
const UNREGISTERED: &[(&str, bool, &str)] = &[
    ("cloudfront", true, "a code with published quota rows"),
    ("iam", true, "another, whose rows are counted account-wide"),
    ("route53", true, "another, of a differently shaped family"),
    ("organizations", true, "another, a single-word code"),
    ("elastictranscoder", false, "a code with no quota rows"),
    ("machinelearning", false, "another single-word code with none"),
    ("pipes", false, "a five-letter code with none"),
    ("supportapp", false, "a code sorting beside a registered one"),
];

/// The page sizes a client may walk the inventory with: the smallest, one in between,
/// and the largest the model's `MaxResults` @range 1..100 admits.
const PAGE_SIZES: &[i64] = &[1, 11, MAX_PAGE_SIZE as i64];

/// Every `(ServiceCode, ServiceName)` pair of a `Services` list, in reported order.
fn pairs(services: &[serde_json::Value]) -> Vec<(String, String)> {
    services
        .iter()
        .map(|service| {
            (
                service["ServiceCode"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case ListServices: an entry without a code"))
                    .to_string(),
                service["ServiceName"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case ListServices: an entry without a name"))
                    .to_string(),
            )
        })
        .collect()
}

/// The inventory walked with `MaxResults` pages, as `(ServiceCode, ServiceName)` pairs.
async fn walked(client: &Client, size: i64) -> Vec<(String, String)> {
    pairs(&walk_pages(client, "ListServices", &json!({}), "Services", Some(size)).await)
}

/// A registered code is enumerated exactly once, under the display name AWS registers
/// for it — at every page size and at either endpoint.
#[tokio::test]
async fn a_registered_code_is_enumerated_under_its_registered_name() {
    let engine = emulator();

    for region in ["us-east-1", "ap-southeast-2"] {
        let client = client(&engine, region);
        let unasked = pairs(&service_inventory(&client).await);
        let mut listings = vec![(format!("{region} unasked"), unasked)];
        for size in PAGE_SIZES {
            listings.push((
                format!("{region} MaxResults={size}"),
                walked(&client, *size).await,
            ));
        }

        for (listing, inventory) in &listings {
            for row in REGISTERED {
                let case = format!("{listing} {} ({})", row.code, row.form);
                let found: Vec<&str> = inventory
                    .iter()
                    .filter(|(code, _)| code == row.code)
                    .map(|(_, name)| name.as_str())
                    .collect();
                assert_eq!(
                    found.len(),
                    1,
                    "case {case}: expected the inventory to enumerate this code once, got \
                     {found:?} in {} entries",
                    inventory.len()
                );
                assert_eq!(
                    found[0], row.name,
                    "case {case}: expected the display name AWS registers for this code, got {:?}",
                    found[0]
                );
            }
        }
    }
}

/// A code AWS's inventory does not register is enumerated at NO page size and at no
/// endpoint — however much this catalog knows about the service.
#[tokio::test]
async fn a_code_the_inventory_does_not_register_is_never_enumerated() {
    let engine = emulator();

    for region in ["us-east-1", "eu-west-1"] {
        let client = client(&engine, region);
        let unasked = pairs(&service_inventory(&client).await);
        let mut listings = vec![(format!("{region} unasked"), unasked.clone())];
        for size in PAGE_SIZES {
            listings.push((
                format!("{region} MaxResults={size}"),
                walked(&client, *size).await,
            ));
        }

        for (listing, inventory) in &listings {
            // A paged walk and the unasked page are two independently obtained
            // listings of the one inventory, so neither may hold an entry the other
            // does not.
            assert_eq!(
                *inventory,
                unasked,
                "case {listing}: expected the one inventory, got {} entries of {}",
                inventory.len(),
                unasked.len()
            );
            for (code, _, form) in UNREGISTERED {
                let case = format!("{listing} {code} ({form})");
                let found: Vec<&(String, String)> = inventory
                    .iter()
                    .filter(|(listed, _)| listed == code)
                    .collect();
                assert!(
                    found.is_empty(),
                    "case {case}: an unregistered code must not be enumerated, got {found:?}"
                );
            }
        }
    }
}

/// Dropping a code from the inventory does not drop the quota plane of a code whose
/// published rows this catalog carries: those still resolve both quota listings, while
/// a code the catalog knows nothing about is the missing resource.
#[tokio::test]
async fn the_quota_plane_of_an_unregistered_code_is_unchanged() {
    let engine = emulator();
    let client = client(&engine, "us-west-2");

    for (code, has_rows, form) in UNREGISTERED {
        let case = format!("{code} ({form})");
        if *has_rows {
            for operation in ["ListAWSDefaultServiceQuotas", "ListServiceQuotas"] {
                let (status, body) = client.call(operation, &json!({"ServiceCode": code})).await;
                assert_eq!(
                    status, 200,
                    "case {case}: {operation} must still serve the rows this catalog carries, got \
                     HTTP {status} with {body}"
                );
                let rows = body["Quotas"]
                    .as_array()
                    .unwrap_or_else(|| {
                        panic!("case {case}: {operation} must carry a Quotas list, got {body}")
                    })
                    .len();
                assert!(
                    rows > 0,
                    "case {case}: {operation} must publish this code's quota rows, got {body}"
                );
            }
        } else {
            for operation in ["ListAWSDefaultServiceQuotas", "ListServiceQuotas"] {
                let (status, error) = client
                    .refused(operation, json!({"ServiceCode": code}))
                    .await;
                assert_eq!(
                    (status, error.as_str()),
                    (400, "NoSuchResourceException"),
                    "case {case}: {operation} resolves no code this catalog neither registers nor \
                     publishes quotas for"
                );
            }
        }
    }
}
