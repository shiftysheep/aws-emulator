// SPDX-License-Identifier: CC0-1.0

//! A product's navigation order end to end over HTTP: what `UpdateProduct` persists
//! into `displayOrder`, and what `GetProduct` reports it as.
//!
//! The rules under test, all stated by this service's own model:
//!
//! 1. `DisplayOrder`'s collection members are part of the order a product carries and
//!    are REPORTED, as the empty list when nothing is ordered: `productPageArns`,
//!    `contents` and each `Section`'s `productApiPageArns` all admit `@length(min: 0)`
//!    (`smithy_query(query="shape", shape="DisplayOrder,Section")`), so "nothing
//!    ordered" is the value `[]` — a member that is present and empty, not an absent
//!    one — and `GetProduct` makes `displayOrder` `@required`, so every product reports
//!    one.
//! 2. Every entry of a navigation order is a REFERENCE to a page resource, and the
//!    order the service persists carries only references it can dereference: an
//!    `overviewPageArn`/`productPageArns` entry naming a product page the service does
//!    not hold is refused, a `contents[].productApiPageArns` entry naming a product API
//!    page it does not hold is no part of the section that named it, and deleting a
//!    page takes every entry that pointed at it out of the order.
//! 3. A reference is read against the ARN form the service ISSUES for that resource,
//!    not against the member's `@pattern` alone: a `productApiPageArns` entry outside
//!    that form — a partition, service or account no resource of this emulator is
//!    issued in — names no API page at all, so the write is refused 400
//!    `ProductApiPage ARN is malformed` and the order the product already carried is
//!    left alone.
//!
//! Each table spans the class rather than one request: orders differ in which members
//! they supply, in how many pages and sections they carry (the published 40-page bound
//! included), and in the order they list them.

use serde_json::{json, Value};

use crate::product_harness::{
    is_well_formed_product_page_arn, Emulator, ACCOUNT_ID, MAX_PAGES_PER_PRODUCT, REGION,
};

/// The fixed sentence `ResourceNotFoundException` carries for a product page the
/// service holds no record of.
const PRODUCT_PAGE_NOT_FOUND: &str = "ProductPage not found";

/// The fixed sentence `BadRequestException` carries for a navigation entry that is not
/// an API page ARN at all.
const API_PAGE_ARN_MALFORMED: &str = "ProductApiPage ARN is malformed";

/// The error code this service's model declares for an invalid request.
const BAD_REQUEST: &str = "BadRequestException";

/// A `ProductApiPageArn` of `product_id` naming the page `page_id`, inside the
/// modelled pattern
/// `^arn:aws[a-z\-]*:apiportal:[a-z0-9\-]+:[0-9]{12}:products/[a-z0-9]{10,30}/apipages/[a-z0-9]{10,30}$`
/// (`smithy_query(query="shape", shape="ProductApiPageArn")`).
fn api_page_arn(product_id: &str, page_id: &str) -> String {
    format!("arn:aws:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}/apipages/{page_id}")
}

/// One navigation order a product is given, and the whole `displayOrder` every later
/// read of that product must report.
struct OrderCase {
    case: &'static str,
    /// How many pages of the product the case creates for its order to reference.
    pages: usize,
    /// The `displayOrder` the update supplies, built from those pages' ARNs, or `None`
    /// for a product no update ever ordered.
    display_order: Option<fn(&[String]) -> Value>,
    /// The `displayOrder` member, in full, that the read must answer.
    expected: fn(&[String]) -> Value,
}

fn order_cases() -> Vec<OrderCase> {
    vec![
        OrderCase {
            case: "a product no update has ordered yet",
            pages: 0,
            display_order: None,
            expected: |_| json!({"contents": [], "productPageArns": []}),
        },
        OrderCase {
            case: "an order that names no member at all",
            pages: 0,
            display_order: Some(|_| json!({})),
            expected: |_| json!({"contents": [], "productPageArns": []}),
        },
        OrderCase {
            case: "an order whose lists are explicitly empty",
            pages: 1,
            display_order: Some(|_| json!({"contents": [], "productPageArns": []})),
            expected: |_| json!({"contents": [], "productPageArns": []}),
        },
        OrderCase {
            case: "one page, as the overview and as the only ordered page",
            pages: 1,
            display_order: Some(|pages| {
                json!({"overviewPageArn": pages[0], "productPageArns": [pages[0]]})
            }),
            expected: |pages| {
                json!({
                    "overviewPageArn": pages[0],
                    "productPageArns": [pages[0]],
                    "contents": [],
                })
            },
        },
        OrderCase {
            case: "sections that group no API page",
            pages: 0,
            display_order: Some(|_| {
                json!({"contents": [{"sectionName": "Guides"}, {"sectionName": "Reference"}]})
            }),
            expected: |_| {
                json!({
                    "contents": [
                        {"sectionName": "Guides", "productApiPageArns": []},
                        {"sectionName": "Reference", "productApiPageArns": []},
                    ],
                    "productPageArns": [],
                })
            },
        },
        OrderCase {
            case: "a section that carries no name either",
            pages: 0,
            display_order: Some(|_| json!({"contents": [{}]})),
            expected: |_| {
                json!({
                    "contents": [{"productApiPageArns": []}],
                    "productPageArns": [],
                })
            },
        },
        OrderCase {
            case: "pages ordered back to front, without an overview",
            pages: 3,
            display_order: Some(|pages| {
                json!({"productPageArns": [pages[2], pages[0], pages[1]]})
            }),
            expected: |pages| {
                json!({
                    "productPageArns": [pages[2], pages[0], pages[1]],
                    "contents": [],
                })
            },
        },
        OrderCase {
            case: "the longest page list the published bound admits",
            pages: MAX_PAGES_PER_PRODUCT,
            display_order: Some(|pages| json!({"productPageArns": pages})),
            expected: |pages| json!({"productPageArns": pages, "contents": []}),
        },
    ]
}

/// Every product reports a whole `displayOrder`: the lists it orders nothing with come
/// back as `[]` rather than as absent members, from the update that wrote them and from
/// every read afterwards.
#[tokio::test]
async fn a_product_reports_every_member_of_its_navigation_order() {
    let emulator = Emulator::new();

    for OrderCase {
        case,
        pages,
        display_order,
        expected,
    } in order_cases()
    {
        let product_id = emulator.product_with_name(case).await;
        let mut page_arns = Vec::new();
        for index in 0..pages {
            let (_, arn) = emulator
                .page_with_title(&product_id, &format!("Page {index}"))
                .await;
            assert!(
                is_well_formed_product_page_arn(&arn),
                "case {case:?}: CreateProductPage must mint a ProductPageArn, got {arn:?}"
            );
            page_arns.push(arn);
        }

        let expected = expected(&page_arns);

        if let Some(display_order) = display_order {
            let request = json!({"displayOrder": display_order(&page_arns)});
            let updated = emulator.update_product(&product_id, &request).await;
            assert_eq!(
                updated.status, 200,
                "case {case:?}: UpdateProduct must answer 200, got {} with {:?}",
                updated.status, updated.body
            );
            assert_eq!(
                updated.display_order(),
                &expected,
                "case {case:?}: expected the update to report displayOrder {expected:?}, got {:?}",
                updated.body
            );
        }

        let read = emulator.get_product(&product_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetProduct must answer 200, got {} with {:?}",
            read.status, read.body
        );
        assert_eq!(
            read.display_order(),
            &expected,
            "case {case:?}: expected GetProduct to report displayOrder {expected:?}, got {:?}",
            read.body
        );
    }
}

/// The sections one update supplies, and the `contents` every later read must report.
struct SectionCase {
    case: &'static str,
    /// The `contents` the update supplies, built from the product's id.
    requested: fn(&str) -> Value,
    /// The `contents` member, in full, the update and every read must answer.
    expected: fn() -> Value,
}

fn section_cases() -> Vec<SectionCase> {
    vec![
        SectionCase {
            case: "one API page reference the service holds no page for",
            requested: |product_id| {
                json!([{
                    "sectionName": "Reference",
                    "productApiPageArns": [api_page_arn(product_id, "ap00000001")],
                }])
            },
            expected: || json!([{"sectionName": "Reference", "productApiPageArns": []}]),
        },
        SectionCase {
            case: "several of them",
            requested: |product_id| {
                json!([{
                    "sectionName": "Reference",
                    "productApiPageArns": [
                        api_page_arn(product_id, "ap00000001"),
                        api_page_arn(product_id, "ap00000002"),
                        api_page_arn(product_id, "ap00000003"),
                    ],
                }])
            },
            expected: || json!([{"sectionName": "Reference", "productApiPageArns": []}]),
        },
        SectionCase {
            case: "one naming another product's API page",
            requested: |_| {
                json!([{
                    "sectionName": "Reference",
                    "productApiPageArns": [api_page_arn("p999999999", "ap00000009")],
                }])
            },
            expected: || json!([{"sectionName": "Reference", "productApiPageArns": []}]),
        },
        SectionCase {
            case: "an explicitly empty list",
            requested: |_| json!([{"sectionName": "Reference", "productApiPageArns": []}]),
            expected: || json!([{"sectionName": "Reference", "productApiPageArns": []}]),
        },
        SectionCase {
            case: "a section that supplies no list at all",
            requested: |_| json!([{"sectionName": "Reference"}]),
            expected: || json!([{"sectionName": "Reference", "productApiPageArns": []}]),
        },
        SectionCase {
            case: "a section carrying only references, with no name",
            requested: |product_id| {
                json!([{"productApiPageArns": [api_page_arn(product_id, "ap00000001")]}])
            },
            expected: || json!([{"productApiPageArns": []}]),
        },
        SectionCase {
            case: "sections in every position, supplied every way at once",
            requested: |product_id| {
                json!([
                    {
                        "sectionName": "Guides",
                        "productApiPageArns": [api_page_arn(product_id, "ap00000001")],
                    },
                    {"sectionName": "Reference", "productApiPageArns": []},
                    {"sectionName": "Tutorials"},
                ])
            },
            expected: || {
                json!([
                    {"sectionName": "Guides", "productApiPageArns": []},
                    {"sectionName": "Reference", "productApiPageArns": []},
                    {"sectionName": "Tutorials", "productApiPageArns": []},
                ])
            },
        },
    ]
}

/// A section keeps only the API page references the service can dereference, and keeps
/// the MEMBER that listed them whether or not any survived: no operation that mints a
/// product API page is implemented yet, so every reference resolves to nothing and each
/// section reports `productApiPageArns` as `[]` — from the update that supplied them and
/// from every read afterwards, at every position of `contents`.
#[tokio::test]
async fn a_section_keeps_only_the_api_page_references_the_service_holds() {
    let emulator = Emulator::new();

    for SectionCase {
        case,
        requested,
        expected,
    } in section_cases()
    {
        let product_id = emulator.product_with_name(case).await;
        let request = json!({"displayOrder": {"contents": requested(&product_id)}});
        let expected = json!({
            "contents": expected(),
            "productPageArns": [],
        });

        let updated = emulator.update_product(&product_id, &request).await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: UpdateProduct must answer 200, got {} with {:?}",
            updated.status, updated.body
        );
        assert_eq!(
            updated.display_order(),
            &expected,
            "case {case:?}: expected the update to report displayOrder {expected:?}, got {:?}",
            updated.body
        );

        let read = emulator.get_product(&product_id).await;
        assert_eq!(
            read.display_order(),
            &expected,
            "case {case:?}: expected GetProduct to report displayOrder {expected:?}, got {:?}",
            read.body
        );
    }
}

/// One `productApiPageArns` entry that is INSIDE the member's modelled `@pattern` and
/// `@length` — so the boundary hands it to the handler — and whether it is an ARN of the
/// form this service issues its own API page ARNs in.
struct ReferenceCase {
    case: &'static str,
    /// The entries one section supplies, built from the product's id.
    entries: fn(&str) -> Vec<String>,
    /// Whether the service holds a resource an entry of this form could name, i.e.
    /// whether the update is served rather than refused as malformed.
    well_formed: bool,
}

/// A partition segment inside `ProductApiPageArn`'s own `aws[a-z\-]*`
/// (`smithy_query(query="shape", shape="ProductApiPageArn")`) that is nonetheless not
/// the partition this emulator issues ARNs in.
fn arn_in_partition(partition: &str, product_id: &str, page_id: &str) -> String {
    format!(
        "arn:{partition}:apiportal:{REGION}:{ACCOUNT_ID}:products/{product_id}/apipages/{page_id}"
    )
}

fn reference_cases() -> Vec<ReferenceCase> {
    vec![
        ReferenceCase {
            case: "a partition of letters appended to the real one",
            entries: |product_id| {
                vec![arn_in_partition("awsxxxxxxxx", product_id, "ap00000001")]
            },
            well_formed: false,
        },
        ReferenceCase {
            case: "a partition that only begins with the real one",
            entries: |product_id| {
                vec![arn_in_partition("aws-not-a-partition", product_id, "ap00000001")]
            },
            well_formed: false,
        },
        ReferenceCase {
            case: "an account the service issues no ARN for",
            entries: |product_id| {
                vec![format!(
                    "arn:aws:apiportal:{REGION}:111111111111:products/{product_id}/apipages/ap00000001"
                )]
            },
            well_formed: false,
        },
        ReferenceCase {
            case: "one malformed entry after a well-formed one",
            entries: |product_id| {
                vec![
                    api_page_arn(product_id, "ap00000001"),
                    arn_in_partition("awsxxxxxxxx", product_id, "ap00000002"),
                ]
            },
            well_formed: false,
        },
        ReferenceCase {
            case: "the form the service issues, in the region it was signed for",
            entries: |product_id| vec![api_page_arn(product_id, "ap00000001")],
            well_formed: true,
        },
        ReferenceCase {
            case: "the form the service issues, with the longest ids it admits",
            entries: |_| vec![api_page_arn(&"a".repeat(30), &"b".repeat(30))],
            well_formed: true,
        },
    ]
}

/// An entry that is not an ARN of the form the service issues names no API page at all:
/// the update is refused 400 with the fixed malformed sentence and the order the product
/// already carried is left exactly as it was, where an entry inside that form is served
/// and resolved against the store.
#[tokio::test]
async fn an_entry_that_is_not_an_api_page_arn_is_refused() {
    let emulator = Emulator::new();

    for ReferenceCase {
        case,
        entries,
        well_formed,
    } in reference_cases()
    {
        let product_id = emulator.product_with_name(case).await;
        // An order the product already carries, which a refused update must not touch.
        let (_, page_arn) = emulator.page_with_title(&product_id, "Overview").await;
        let carried = json!({
            "overviewPageArn": page_arn,
            "productPageArns": [page_arn],
            "contents": [],
        });
        let ordered = emulator
            .update_product(
                &product_id,
                &json!({"displayOrder": {
                    "overviewPageArn": page_arn,
                    "productPageArns": [page_arn],
                }}),
            )
            .await;
        assert_eq!(
            ordered.status, 200,
            "case {case:?}: UpdateProduct must answer 200, got {} with {:?}",
            ordered.status, ordered.body
        );

        let answer = emulator
            .update_product(
                &product_id,
                &json!({"displayOrder": {
                    "contents": [{"sectionName": "Reference", "productApiPageArns": entries(&product_id)}],
                }}),
            )
            .await;

        if well_formed {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: an entry of the issued form must be served, got {} with {:?}",
                answer.status, answer.body
            );
            // Served means resolved against the store, not stored verbatim: no API page
            // exists yet, so the section reports the member it carries, holding nothing.
            let expected = json!({
                "contents": [{"sectionName": "Reference", "productApiPageArns": []}],
                "productPageArns": [],
            });
            assert_eq!(
                answer.display_order(),
                &expected,
                "case {case:?}: expected the update to report displayOrder {expected:?}, got {:?}",
                answer.body
            );
            continue;
        }

        assert_eq!(
            answer.status, 400,
            "case {case:?}: an entry that is no API page ARN must answer 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            BAD_REQUEST,
            "case {case:?}: expected {BAD_REQUEST}, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.message(),
            API_PAGE_ARN_MALFORMED,
            "case {case:?}: expected {API_PAGE_ARN_MALFORMED:?}, got {:?}",
            answer.body
        );

        let read = emulator.get_product(&product_id).await;
        assert_eq!(
            read.display_order(),
            &carried,
            "case {case:?}: a refused update must leave the order alone, expected \
             {carried:?}, got {:?}",
            read.body
        );
    }
}

/// Deleting a page takes every navigation entry that pointed at it out of the order,
/// and leaves every entry that pointed elsewhere exactly where it was.
#[tokio::test]
async fn a_deleted_page_leaves_the_navigation_order() {
    let emulator = Emulator::new();
    let product_id = emulator.product_with_name("Payments API").await;

    let mut pages = Vec::new();
    for index in 0..3 {
        pages.push(
            emulator
                .page_with_title(&product_id, &format!("Page {index}"))
                .await,
        );
    }
    let arns: Vec<String> = pages.iter().map(|(_, arn)| arn.clone()).collect();

    let ordered = emulator
        .update_product(
            &product_id,
            &json!({
                "displayOrder": {
                    "overviewPageArn": arns[0],
                    "productPageArns": [arns[0], arns[1], arns[2]],
                    "contents": [{"sectionName": "Guides"}],
                },
            }),
        )
        .await;
    assert_eq!(
        ordered.status, 200,
        "UpdateProduct must answer 200, got {} with {:?}",
        ordered.status, ordered.body
    );

    // A page the order lists but is not the overview: only its own entry goes.
    let deleted = emulator.delete_product_page(&product_id, &pages[1].0).await;
    assert_eq!(
        deleted.status, 204,
        "case {:?}: DeleteProductPage must answer 204, got {} with {:?}",
        pages[1].0, deleted.status, deleted.body
    );
    let read = emulator.get_product(&product_id).await;
    let expected = json!({
        "overviewPageArn": arns[0],
        "productPageArns": [arns[0], arns[2]],
        "contents": [{"sectionName": "Guides", "productApiPageArns": []}],
    });
    assert_eq!(
        read.display_order(),
        &expected,
        "case \"the middle page deleted\": expected displayOrder {expected:?}, got {:?}",
        read.body
    );

    // The overview page: its entry goes from both members at once.
    let deleted = emulator.delete_product_page(&product_id, &pages[0].0).await;
    assert_eq!(
        deleted.status, 204,
        "case {:?}: DeleteProductPage must answer 204, got {} with {:?}",
        pages[0].0, deleted.status, deleted.body
    );
    let read = emulator.get_product(&product_id).await;
    let expected = json!({
        "productPageArns": [arns[2]],
        "contents": [{"sectionName": "Guides", "productApiPageArns": []}],
    });
    assert_eq!(
        read.display_order(),
        &expected,
        "case \"the overview page deleted\": expected displayOrder {expected:?}, got {:?}",
        read.body
    );

    // The page itself is gone from its own read, so nothing dereferences it either.
    let page = emulator.get_product_page(&product_id, &pages[0].0).await;
    assert_eq!(
        page.status, 404,
        "case \"a deleted page\": GetProductPage must answer 404, got {} with {:?}",
        page.status, page.body
    );
    assert_eq!(
        page.message(),
        PRODUCT_PAGE_NOT_FOUND,
        "case \"a deleted page\": expected {PRODUCT_PAGE_NOT_FOUND:?}, got {:?}",
        page.body
    );
}

/// What one update names, and whether a product page reference the service cannot
/// dereference is what makes it unacceptable.
struct DanglingCase {
    case: &'static str,
    /// The `displayOrder` the update supplies, built from the ARN of a page that was
    /// created for this product and then deleted.
    display_order: fn(&str) -> Value,
}

fn dangling_cases() -> Vec<DanglingCase> {
    vec![
        DanglingCase {
            case: "the deleted page as the overview",
            display_order: |arn| json!({"overviewPageArn": arn}),
        },
        DanglingCase {
            case: "the deleted page in the ordered pages",
            display_order: |arn| json!({"productPageArns": [arn]}),
        },
        DanglingCase {
            case: "the deleted page in both members at once",
            display_order: |arn| json!({"overviewPageArn": arn, "productPageArns": [arn]}),
        },
    ]
}

/// An order that points at a product page the service does not hold is refused, and the
/// order the product already carried is untouched: the reference never reaches the
/// store, so no read ever reports a page that cannot be fetched.
#[tokio::test]
async fn an_order_naming_a_page_the_service_does_not_hold_is_refused() {
    let emulator = Emulator::new();

    for DanglingCase { case, display_order } in dangling_cases() {
        let product_id = emulator.product_with_name(case).await;
        let (_, kept_arn) = emulator.page_with_title(&product_id, "Kept").await;
        let (gone_page_id, gone_arn) = emulator.page_with_title(&product_id, "Gone").await;

        let ordered = emulator
            .update_product(
                &product_id,
                &json!({"displayOrder": {"productPageArns": [kept_arn]}}),
            )
            .await;
        assert_eq!(
            ordered.status, 200,
            "case {case:?}: UpdateProduct must answer 200, got {} with {:?}",
            ordered.status, ordered.body
        );
        let deleted = emulator.delete_product_page(&product_id, &gone_page_id).await;
        assert_eq!(
            deleted.status, 204,
            "case {case:?}: DeleteProductPage must answer 204, got {} with {:?}",
            deleted.status, deleted.body
        );

        let refused = emulator
            .update_product(&product_id, &json!({"displayOrder": display_order(&gone_arn)}))
            .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404 for a page the service does not hold, got {} with {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.message(),
            PRODUCT_PAGE_NOT_FOUND,
            "case {case:?}: expected {PRODUCT_PAGE_NOT_FOUND:?}, got {:?}",
            refused.body
        );

        let read = emulator.get_product(&product_id).await;
        let expected = json!({"productPageArns": [kept_arn], "contents": []});
        assert_eq!(
            read.display_order(),
            &expected,
            "case {case:?}: a refused update must leave the order alone, expected \
             {expected:?}, got {:?}",
            read.body
        );
    }
}
