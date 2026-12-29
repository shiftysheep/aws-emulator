// SPDX-License-Identifier: CC0-1.0

//! The portal lifecycle end to end over HTTP: `CreatePortal` -> `GetPortal` ->
//! `ListPortals`, driven through the same router the emulator serves with.
//!
//! The rules under test, all stated by this service's own model:
//!
//! 1. `CreatePortal` mints a `portalId` inside `PortalId`'s `@length(10, 30)` and
//!    `^[a-z0-9]+$`, names it with a `portalArn` of this account and Region, settles the
//!    domains the service assigns it, and PERSISTS the portal: a later `GetPortal`
//!    answers the same record member for member, and `ListPortals` reports a
//!    `PortalSummary` for it.
//! 2. A portal is created with publishing OFF, so `publishStatus` is `DISABLED` while
//!    `publishedAt`, `publishDescription` and `statusException` stay absent until a publish
//!    request makes one; `theme.logoUploadedAt` is "when the
//!    portal logo was last uploaded. Absent if the portal has no logo", so it is present
//!    exactly for a create that brought a `logoUri`.
//! 3. `includedProductArns` are REFERENCES to product resources: an entry naming a
//!    product of this account that the account does not hold is refused with the modelled
//!    `BadRequestException` (400) and nothing is stored, while an entry naming another
//!    account's product — a shareable resource — is accepted.
//! 4. `ListPortals` is `@paginated`: it honours `maxResults` (1..100) and round-trips
//!    `nextToken`, so walking the pages reports every created portal exactly once.
//! 5. `DeletePortal` removes the portal: the following `GetPortal` is the modelled
//!    `ResourceNotFoundException` (404), `ListPortals` no longer reports it, and every
//!    other portal is left exactly as it was.
//!
//! Each table spans the class rather than one request: the creates differ in the union
//! alternative each of the two unions carries, in display-name and description length
//! (both published `@length` bounds included), in whether a logo, an app monitor and tags
//! were brought, and in how many products the portal includes (none, one, several);
//! pagination is walked at both published `maxResults` bounds and in between.

use serde_json::{json, Value};

use crate::product_harness::{
    is_well_formed_product_id, no_custom_domain, portal_content, portal_public_authorization,
    string_of_length, Answer, Emulator, ACCOUNT_ID, MAX_RESULTS_MAX, MAX_RESULTS_MIN, REGION,
};

/// `PortalName`'s modelled `@length`, from
/// `smithy_query(query="shape", shape="PortalContent")`.
const DISPLAY_NAME_MIN: usize = 3;
const DISPLAY_NAME_MAX: usize = 255;

/// `PortalDescription`'s modelled `@length`, from
/// `smithy_query(query="shape", shape="PortalDescription")`.
const DESCRIPTION_MAX: usize = 1024;

/// The `ResourceNotFoundException` message every operation that names a portal the
/// service does not hold answers with: the resource's name, then `not found`, as this
/// control plane words every missing resource (`Product not found` and its siblings).
const PORTAL_NOT_FOUND: &str = "Portal not found";

/// The `BadRequestException` message a write naming a product this account does not hold
/// is refused with — the same sentence every other reader of a missing product reports.
const PRODUCT_NOT_FOUND: &str = "Product not found";

/// The publish state a portal that nothing has published reports (`PublishStatus`'
/// `DISABLED`, `smithy_query(query="shape", shape="PublishStatus")`).
const PUBLISH_STATUS_DISABLED: &str = "DISABLED";

/// The smallest `CreatePortal` request the model admits, as the base every row varies,
/// over the portal fixtures every suite of this crate shares
/// ([`crate::product_harness::portal_content`]).
fn minimal_request() -> Value {
    json!({
        "portalContent": portal_content(&string_of_length(DISPLAY_NAME_MIN), None),
        "endpointConfiguration": no_custom_domain(),
        "authorization": portal_public_authorization(),
    })
}

/// The ARN a product of this emulator's account carries, as `ProductArn`'s pattern
/// describes it (`smithy_query(query="shape", shape="IncludedProductArns")`).
fn product_arn(product_id: &str) -> String {
    format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}")
}

/// One create the table drives, with what every later read of that portal must report.
struct CreateCase {
    case: &'static str,
    /// How many products of the account the portal includes; the test creates them and
    /// fills their ARNs into the request in order.
    included_products: usize,
    /// The request, with `includedProductArns` filled in by the test.
    request: Value,
    display_name: String,
    description: Option<String>,
    /// The custom domain and certificate the portal must report, if any.
    custom_domain: Option<(&'static str, &'static str)>,
    /// Whether the create brought a logo, which is what decides `theme.logoUploadedAt`.
    has_logo: bool,
    /// The tag set the portal must report: the entries the create carried, the empty map
    /// for a create that carried none — a read reports the MEMBER in every case
    /// (`crate::state::reported_tags`).
    tags: Value,
}

fn create_cases() -> Vec<CreateCase> {
    let longest_name = string_of_length(DISPLAY_NAME_MAX);
    let longest_description = string_of_length(DESCRIPTION_MAX);
    let certificate_arn =
        "arn:aws:acm:us-east-1:000000000000:certificate/12345678-1234-1234-1234-123456789012";
    vec![
        CreateCase {
            case: "the shortest displayName the bound admits, on the default domain",
            included_products: 0,
            request: minimal_request(),
            display_name: string_of_length(DISPLAY_NAME_MIN),
            description: None,
            custom_domain: None,
            has_logo: false,
            tags: json!({}),
        },
        CreateCase {
            case: "the longest displayName and description the bounds admit",
            included_products: 0,
            request: json!({
                "portalContent": portal_content(&longest_name, Some(&longest_description)),
                "endpointConfiguration": {"none": {}},
                "authorization": portal_public_authorization(),
            }),
            display_name: longest_name.clone(),
            description: Some(longest_description.clone()),
            custom_domain: None,
            has_logo: false,
            tags: json!({}),
        },
        CreateCase {
            case: "the shortest description the bound admits, the empty string",
            included_products: 0,
            request: json!({
                "portalContent": portal_content("Empty copy", Some("")),
                "endpointConfiguration": {"none": {}},
                "authorization": portal_public_authorization(),
            }),
            display_name: "Empty copy".to_string(),
            description: Some(String::new()),
            custom_domain: None,
            has_logo: false,
            tags: json!({}),
        },
        CreateCase {
            case: "a portal on a brought domain, behind Cognito, with a logo, an app \
                   monitor and tags",
            included_products: 0,
            request: json!({
                "portalContent": portal_content("Developer Portal", Some("public docs")),
                "endpointConfiguration": {
                    "acmManaged": {
                        "domainName": "developer.example.com",
                        "certificateArn": certificate_arn,
                    },
                },
                "authorization": {
                    "authorizationConfig": {
                        "cognitoConfig": {
                            "userPoolArn":
                                "arn:aws:cognito-idp:us-west-2:000000000000:userpool/us-west-2_AbCdEf123",
                            "appClientId": "1h57kf5cpparlgpbs3j67aculst",
                            "userPoolDomain": "signin.developer.example.com",
                            "identityPoolId": "us-west-2:11111111-2222-3333-4444-555555555555",
                        },
                    },
                    "fineGrainedAccessControl": "ENABLED",
                },
                "logoUri": "s3://example-portal-assets/logo.png",
                "rumAppMonitorName": "developer-portal-monitor",
                "tags": {"team": "payments", "tier": "gold"},
            }),
            display_name: "Developer Portal".to_string(),
            description: Some("public docs".to_string()),
            custom_domain: Some(("developer.example.com", certificate_arn)),
            has_logo: true,
            tags: json!({"team": "payments", "tier": "gold"}),
        },
        CreateCase {
            case: "a portal including no product at all, the empty list the bound admits",
            included_products: 0,
            request: {
                let mut request = minimal_request();
                request["includedProductArns"] = json!([]);
                request
            },
            display_name: string_of_length(DISPLAY_NAME_MIN),
            description: None,
            custom_domain: None,
            has_logo: false,
            tags: json!({}),
        },
        CreateCase {
            case: "a portal including one product of the account",
            included_products: 1,
            request: minimal_request(),
            display_name: string_of_length(DISPLAY_NAME_MIN),
            description: None,
            custom_domain: None,
            has_logo: false,
            tags: json!({}),
        },
        CreateCase {
            case: "a portal including several products of the account",
            included_products: 3,
            request: minimal_request(),
            display_name: string_of_length(DISPLAY_NAME_MIN),
            description: None,
            custom_domain: None,
            has_logo: false,
            tags: json!({}),
        },
    ]
}

/// Assert a create succeeded, and hand back the `portalId` it minted.
fn minted_portal_id(case: &str, created: &Answer) -> String {
    assert_eq!(
        created.status, 201,
        "case {case:?}: CreatePortal must answer 201, got {} with {:?}",
        created.status, created.body
    );
    let portal_id = created.string("portalId").to_string();
    assert!(
        // `PortalId` and `ProductId` declare the same form, so one reading serves both.
        is_well_formed_product_id(&portal_id),
        "case {case:?}: the minted portalId must satisfy PortalId's pattern and length, \
         got {portal_id:?}"
    );
    assert_eq!(
        created.string("portalArn"),
        format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:portals/{portal_id}"),
        "case {case:?}: the portalArn must name this portal in the Region the request was \
         signed for, got {:?}",
        created.string("portalArn")
    );
    portal_id
}

/// Every member a created portal reports is computed from the record the create stored:
/// the read and the listing answer the same values, the service-assigned domains name the
/// portal, and the members a portal has only once it has been published or previewed are
/// absent.
#[tokio::test]
async fn a_created_portal_is_reported_by_every_reader() {
    for case in create_cases() {
        let emulator = Emulator::new();

        // The products the portal includes have to exist before it can include them.
        let mut included: Vec<String> = Vec::new();
        for index in 0..case.included_products {
            let product_id = emulator
                .product_with_name(&format!("included product {index}"))
                .await;
            included.push(product_arn(&product_id));
        }
        let mut request = case.request.clone();
        if !included.is_empty() {
            request["includedProductArns"] = json!(included);
        }

        let created = emulator.create_portal(&request).await;
        let portal_id = minted_portal_id(case.case, &created);
        let read = emulator.get_portal(&portal_id).await;
        assert_eq!(
            read.status, 200,
            "case {:?}: GetPortal must answer 200 for a portal that was just created, got \
             {} with {:?}",
            case.case, read.status, read.body
        );

        let listed = emulator.list_portals("").await;
        assert_eq!(
            listed.item_strings("portalId"),
            vec![portal_id.clone()],
            "case {:?}: ListPortals must report exactly the created portal, got {:?}",
            case.case,
            listed.body
        );
        let summary = listed.items()[0].clone();

        // What the create reported, what the read reports and what the listing reports
        // are one record: every member the three shapes share must agree.
        for member in [
            "portalId",
            "portalArn",
            "portalContent",
            "authorization",
            "endpointConfiguration",
            "includedProductArns",
            "updatedAt",
            "publishStatus",
            "publishedAt",
            "publishDescription",
            "statusException",
            "rumAppMonitorName",
        ] {
            assert_eq!(
                created.body[member], read.body[member],
                "case {:?}: GetPortal must report the created {member}, got {:?} after the \
                 create answered {:?}",
                case.case, read.body[member], created.body[member]
            );
            assert_eq!(
                created.body[member], summary[member],
                "case {:?}: the ListPortals summary must report the created {member}, got \
                 {:?} after the create answered {:?}",
                case.case, summary[member], created.body[member]
            );
        }

        // Every member the three shapes share must agree, the preview included: a read and
        // a listing of one portal report one record.
        assert_eq!(
            read.body["preview"], summary["preview"],
            "case {:?}: the ListPortals summary must report the preview GetPortal reports, \
             got {:?} against {:?}",
            case.case, summary["preview"], read.body["preview"]
        );

        // The display settings are the request's, and so is the order of the products.
        assert_eq!(
            read.body["portalContent"]["displayName"],
            json!(case.display_name),
            "case {:?}: the portal must report the displayName the request carried, got {:?}",
            case.case,
            read.body["portalContent"]["displayName"]
        );
        assert_eq!(
            read.body["portalContent"]["description"],
            case.description
                .as_ref()
                .map_or(Value::Null, |description| json!(description)),
            "case {:?}: the portal must report the description the request carried, got {:?}",
            case.case,
            read.body["portalContent"]["description"]
        );
        assert_eq!(
            read.body["includedProductArns"],
            json!(included),
            "case {:?}: the portal must report the products the request included, in order, \
             got {:?}",
            case.case,
            read.body["includedProductArns"]
        );

        // `logoUploadedAt` is a fact about an upload the SERVICE performed, so it is
        // present exactly for a create that brought a logo.
        let logo_uploaded_at = &read.body["portalContent"]["theme"]["logoUploadedAt"];
        assert_eq!(
            logo_uploaded_at.is_null(),
            !case.has_logo,
            "case {:?}: theme.logoUploadedAt must be present exactly for a portal with a \
             logo, got {logo_uploaded_at:?}",
            case.case
        );

        // Nothing has published this portal, so it reports the publish state a portal
        // that was never published is in and none of the members a publish request fills.
        assert_eq!(
            read.body["publishStatus"],
            json!(PUBLISH_STATUS_DISABLED),
            "case {:?}: a portal nothing has published must report publishStatus {:?}, got \
             {:?}",
            case.case,
            PUBLISH_STATUS_DISABLED,
            read.body["publishStatus"]
        );
        for absent in ["publishedAt", "publishDescription", "statusException"] {
            assert!(
                read.body[absent].is_null(),
                "case {:?}: a portal nothing has published or previewed must report no \
                 {absent}, got {:?}",
                case.case,
                read.body[absent]
            );
        }

        // The domains: the default domain is a host this emulator answers on, its hosted
        // zone is the service's, and the custom domain is reported only for the alternative
        // that brought one.
        let endpoint = &read.body["endpointConfiguration"];
        let default_domain = endpoint["portalDefaultDomainName"]
            .as_str()
            .unwrap_or_default();
        assert!(
            service_common::data_plane_addressing::is_announceable_host(default_domain)
                && !service_common::data_plane_addressing::addresses_an_aws_endpoint(
                    default_domain
                )
                && service_common::data_plane_addressing::names_the_loopback_interface(
                    default_domain
                ),
            "case {:?}: the assigned portalDefaultDomainName must be a host this emulator \
             answers on — here the interface its listeners are bound on — got \
             {default_domain:?}",
            case.case
        );
        let hosted_zone = endpoint["portalDomainHostedZoneId"]
            .as_str()
            .unwrap_or_default();
        assert!(
            hosted_zone.starts_with('Z') && hosted_zone.len() > 1,
            "case {:?}: the portal must report a hosted zone id for its domain, got \
             {hosted_zone:?}",
            case.case
        );
        match case.custom_domain {
            Some((domain_name, certificate_arn)) => {
                assert_eq!(
                    endpoint["domainName"],
                    json!(domain_name),
                    "case {:?}: a portal on a brought domain must report it, got {:?}",
                    case.case,
                    endpoint["domainName"]
                );
                assert_eq!(
                    endpoint["certificateArn"],
                    json!(certificate_arn),
                    "case {:?}: a portal on a brought domain must report its certificate, \
                     got {:?}",
                    case.case,
                    endpoint["certificateArn"]
                );
            }
            None => {
                for absent in ["domainName", "certificateArn"] {
                    assert!(
                        endpoint[absent].is_null(),
                        "case {:?}: a portal with no custom domain must report no {absent}, \
                         got {:?}",
                        case.case,
                        endpoint[absent]
                    );
                }
            }
        }

        // The tags the create carried are the portal's own, reported by its read and by
        // the ARN-addressed tagging surface alike — as the empty map for a portal that
        // carries none, since reporting a tag set is not supplying one.
        assert_eq!(
            read.body["tags"], case.tags,
            "case {:?}: the portal must report the tags the request carried, got {:?}",
            case.case, read.body["tags"]
        );
        let tagged = emulator
            .list_tags_for_resource(read.string("portalArn"))
            .await;
        assert_eq!(
            tagged.status, 200,
            "case {:?}: ListTagsForResource must resolve the portal's own ARN, got {} with \
             {:?}",
            case.case, tagged.status, tagged.body
        );
        assert_eq!(
            tagged.body["tags"], case.tags,
            "case {:?}: the tagging surface must report the portal's own tags, got {:?}",
            case.case, tagged.body["tags"]
        );
    }
}

/// One row of the included-product table: what the entries name, and whether the create
/// is refused.
struct IncludedCase {
    case: &'static str,
    /// Built from the ids of the products the emulator holds: `held` is the id of the one
    /// product created for the row.
    arns: fn(&str) -> Vec<String>,
    refused: bool,
}

/// An `includedProductArns` entry is a REFERENCE to a product resource: one naming a
/// product of this account that the account does not hold is refused and nothing is
/// stored, while one naming a product it does hold — or another account's product, which
/// is shareable — is accepted.
///
/// The rows differ in which entry fails to resolve and in how many entries there are: an
/// id nothing minted, a product that was deleted, one unresolved entry among held ones,
/// and a cross-account reference.
#[tokio::test]
async fn a_portal_including_a_product_the_account_does_not_hold_is_refused() {
    let rows = [
        IncludedCase {
            case: "the only entry names a product id nothing minted",
            arns: |_| vec![product_arn("zzzzzzzzzz")],
            refused: true,
        },
        IncludedCase {
            case: "one entry of several names a product id nothing minted",
            arns: |held| {
                vec![
                    product_arn(held),
                    product_arn("zzzzzzzzzz"),
                    product_arn(held),
                ]
            },
            refused: true,
        },
        IncludedCase {
            case: "the entry names a product the account holds",
            arns: |held| vec![product_arn(held)],
            refused: false,
        },
        IncludedCase {
            case: "the entry names another account's product, a shareable resource",
            arns: |_| {
                vec![format!(
                    "arn:aws:apiportal:{REGION}:111111111111:products/p000000001"
                )]
            },
            refused: false,
        },
    ];

    for row in rows {
        let emulator = Emulator::new();
        let held = emulator.product_with_name("held product").await;
        let mut request = minimal_request();
        request["includedProductArns"] = json!((row.arns)(&held));

        let created = emulator.create_portal(&request).await;
        if !row.refused {
            assert_eq!(
                created.status, 201,
                "case {:?}: CreatePortal must answer 201, got {} with {:?}",
                row.case, created.status, created.body
            );
            continue;
        }

        assert_eq!(
            created.status, 400,
            "case {:?}: CreatePortal must refuse the request with 400, got {} with {:?}",
            row.case, created.status, created.body
        );
        assert_eq!(
            created.error_code(),
            "BadRequestException",
            "case {:?}: the refusal must be the modelled BadRequestException, got {:?}",
            row.case,
            created.error_code()
        );
        assert_eq!(
            created.message(),
            PRODUCT_NOT_FOUND,
            "case {:?}: the refusal must name the product that does not exist, got {:?}",
            row.case,
            created.message()
        );
        // A refused create stores nothing: no portal was minted.
        let listed = emulator.list_portals("").await;
        assert!(
            listed.items().is_empty(),
            "case {:?}: a refused create must store no portal, got {:?}",
            row.case,
            listed.body
        );
    }

    // And a product that WAS held stops resolving once it is deleted, so the same
    // reference is refused afterwards.
    let emulator = Emulator::new();
    let deleted = emulator.product_with_name("soon deleted").await;
    let mut request = minimal_request();
    request["includedProductArns"] = json!([product_arn(&deleted)]);
    assert_eq!(
        emulator.create_portal(&request).await.status,
        201,
        "case {:?}: a held product must be includable",
        "a product that is deleted after one portal included it"
    );
    assert_eq!(
        emulator.delete_product(&deleted).await.status,
        204,
        "case {:?}: DeleteProduct must remove the product",
        "a product that is deleted after one portal included it"
    );
    let refused = emulator.create_portal(&request).await;
    assert_eq!(
        (refused.status, refused.error_code(), refused.message()),
        (400, "BadRequestException", PRODUCT_NOT_FOUND),
        "case {:?}: a deleted product must no longer be includable, got {:?}",
        "a product that is deleted after one portal included it",
        refused.body
    );
}

/// Walking `ListPortals` reports every created portal exactly once, whatever page size
/// the caller asks for, and a `nextToken` the service did not issue is refused.
///
/// The rows are the page sizes: both published `maxResults` bounds, the sizes in
/// between, and the request that supplies none.
#[tokio::test]
async fn listing_pages_hold_each_created_portal_once() {
    let emulator = Emulator::new();
    let mut created: Vec<String> = Vec::new();
    for index in 0..5 {
        let request = json!({
            "portalContent": portal_content(&format!("portal {index}"), None),
            "endpointConfiguration": {"none": {}},
            "authorization": portal_public_authorization(),
        });
        let answer = emulator.create_portal(&request).await;
        created.push(minted_portal_id("a portal of the listed account", &answer));
    }

    let page_sizes = [
        Some(MAX_RESULTS_MIN),
        Some(2),
        Some(3),
        Some(MAX_RESULTS_MAX),
        None,
    ];
    for page_size in page_sizes {
        let case = format!("maxResults={page_size:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        // Bounded by construction: one page per portal at most, plus one.
        for _ in 0..=created.len() {
            let mut query: Vec<String> = Vec::new();
            if let Some(page_size) = page_size {
                query.push(format!("maxResults={page_size}"));
            }
            if let Some(token) = next_token.as_deref() {
                query.push(format!("nextToken={token}"));
            }
            let page = emulator.list_portals(&query.join("&")).await;
            assert_eq!(
                page.status, 200,
                "case {case:?}: ListPortals must answer 200, got {} with {:?}",
                page.status, page.body
            );
            let ids = page.item_strings("portalId");
            if let Some(page_size) = page_size {
                assert!(
                    ids.len() as i64 <= page_size,
                    "case {case:?}: a page must hold at most maxResults portals, got {ids:?}"
                );
            }
            walked.extend(ids);
            next_token = page.next_token();
            if next_token.is_none() {
                break;
            }
        }
        assert!(
            next_token.is_none(),
            "case {case:?}: the walk must end with no nextToken, got {next_token:?}"
        );
        assert_eq!(
            walked, created,
            "case {case:?}: the walk must report every created portal exactly once, in the \
             account's creation order, got {walked:?}"
        );
    }

    let refused = emulator.list_portals("nextToken=not-a-token").await;
    assert_eq!(
        (refused.status, refused.error_code()),
        (400, "BadRequestException"),
        "case {:?}: a token this service did not issue must be refused, got {:?}",
        "nextToken=not-a-token",
        refused.body
    );
}

/// The store is bounded: beyond the maximum a create answers the modelled
/// `LimitExceededException` (429), and the refused create stores nothing.
///
/// The bound itself is the case; the rows around it are the last create the bound admits,
/// the first one past it, and a second attempt past it — so a bound that was applied once
/// and then forgotten, or that refused one create early, fails here.
#[tokio::test]
async fn the_portal_store_is_bounded_and_a_create_past_the_bound_is_refused() {
    /// The most portals this account holds, as `CreatePortal` bounds the store.
    const MAX_PORTALS: usize = 200;

    let emulator = Emulator::new();
    for index in 0..MAX_PORTALS {
        let request = json!({
            "portalContent": portal_content(&format!("portal {index}"), None),
            "endpointConfiguration": {"none": {}},
            "authorization": portal_public_authorization(),
        });
        let answer = emulator.create_portal(&request).await;
        assert_eq!(
            answer.status, 201,
            "case {:?}: the create at position {index} must be admitted, got {} with {:?}",
            "the creates the bound admits", answer.status, answer.body
        );
    }

    for attempt in 0..2 {
        let refused = emulator.create_portal(&minimal_request()).await;
        assert_eq!(
            (refused.status, refused.error_code()),
            (429, "LimitExceededException"),
            "case {:?}: attempt {attempt} past the bound must be the modelled quota refusal, \
             got {:?}",
            "a create past the bound",
            refused.body
        );
        assert!(
            refused.message().contains(&MAX_PORTALS.to_string()),
            "case {:?}: the refusal must state the quota that was exceeded, got {:?}",
            "a create past the bound",
            refused.message()
        );
    }

    // The refused creates stored nothing: the account still holds exactly the portals the
    // bound admits, which the walk counts.
    let mut held = 0_usize;
    let mut next_token: Option<String> = None;
    loop {
        let query = match next_token.as_deref() {
            Some(token) => format!("maxResults={MAX_RESULTS_MAX}&nextToken={token}"),
            None => format!("maxResults={MAX_RESULTS_MAX}"),
        };
        let page = emulator.list_portals(&query).await;
        held += page.items().len();
        next_token = page.next_token();
        if next_token.is_none() {
            break;
        }
    }
    assert_eq!(
        held, MAX_PORTALS,
        "case {:?}: the account must still hold exactly {MAX_PORTALS} portals, got {held}",
        "a create past the bound"
    );
}

/// A portal the store does not hold is the modelled `ResourceNotFoundException` (404)
/// with this control plane's own sentence, and the refusal carries no part of the request.
///
/// The rows differ in which portal the id names: one nothing minted, and one minted in
/// another store.
#[tokio::test]
async fn a_portal_the_store_does_not_hold_is_reported_as_not_found() {
    let emulator = Emulator::new();
    let minted_elsewhere = {
        let other = Emulator::new();
        let answer = other.create_portal(&minimal_request()).await;
        minted_portal_id("a portal of another store", &answer)
    };

    for (case, portal_id) in [
        ("an id nothing minted", "zzzzzzzzzz".to_string()),
        ("an id minted in another store", minted_elsewhere),
    ] {
        let read = emulator.get_portal(&portal_id).await;
        assert_eq!(
            (read.status, read.error_code(), read.message()),
            (404, "ResourceNotFoundException", PORTAL_NOT_FOUND),
            "case {case:?}: GetPortal must answer the modelled not-found refusal, got {:?}",
            read.body
        );
        let deleted = emulator.delete_portal(&portal_id).await;
        assert_eq!(
            (deleted.status, deleted.error_code(), deleted.message()),
            (404, "ResourceNotFoundException", PORTAL_NOT_FOUND),
            "case {case:?}: DeletePortal must answer the same refusal when there is nothing \
             to delete, got {:?}",
            deleted.body
        );
    }
}

/// A deleted portal is gone from every reader, and no other portal is touched.
///
/// The rows differ in WHICH of the account's portals is deleted — the first, one in the
/// middle and the last — so a delete that removed the wrong record, or more than one,
/// fails here.
#[tokio::test]
async fn a_deleted_portal_is_gone_from_every_reader() {
    for deleted_index in [0_usize, 1, 2] {
        let case = format!("the portal at position {deleted_index} of three");
        let emulator = Emulator::new();
        let mut created: Vec<String> = Vec::new();
        for index in 0..3 {
            let request = json!({
                "portalContent": portal_content(&format!("portal {index}"), None),
                "endpointConfiguration": {"none": {}},
                "authorization": portal_public_authorization(),
            });
            let answer = emulator.create_portal(&request).await;
            created.push(minted_portal_id(&case, &answer));
        }
        let deleted = created[deleted_index].clone();

        let answer = emulator.delete_portal(&deleted).await;
        assert_eq!(
            answer.status, 204,
            "case {case:?}: DeletePortal must answer the modelled 204, got {} with {:?}",
            answer.status, answer.body
        );

        let read = emulator.get_portal(&deleted).await;
        assert_eq!(
            (read.status, read.error_code(), read.message()),
            (404, "ResourceNotFoundException", PORTAL_NOT_FOUND),
            "case {case:?}: a deleted portal must answer the modelled not-found refusal, \
             got {:?}",
            read.body
        );
        let again = emulator.delete_portal(&deleted).await;
        assert_eq!(
            again.status, 404,
            "case {case:?}: a second delete has nothing to remove, got {} with {:?}",
            again.status, again.body
        );

        let remaining: Vec<String> = created
            .iter()
            .filter(|portal_id| *portal_id != &deleted)
            .cloned()
            .collect();
        let listed = emulator.list_portals("").await;
        assert_eq!(
            listed.item_strings("portalId"),
            remaining,
            "case {case:?}: every portal but the deleted one must still be listed, got {:?}",
            listed.body
        );
        for portal_id in &remaining {
            let read = emulator.get_portal(portal_id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: {portal_id} must still be readable, got {} with {:?}",
                read.status, read.body
            );
        }
    }
}
