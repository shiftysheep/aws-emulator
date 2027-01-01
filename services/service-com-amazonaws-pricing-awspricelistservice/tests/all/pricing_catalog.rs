// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the Price List catalog, driven over the wire.
//!
//! The assertions are RULES over a table of inputs, not one recorded case:
//! `DescribeServices` names the services the catalog holds, `GetAttributeValues`
//! returns the vocabulary the service PUBLISHES for an attribute, each `Filter` type
//! selects exactly the products its documented comparison selects, a page boundary is
//! carried by an opaque `NextToken`, and the `PriceListArn` `ListPriceLists` reports
//! resolves to a stable URL serving a file rendered from the same catalog.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use service_com_amazonaws_pricing_awspricelistservice::state::{
    published_attribute_values, render_price_list_file, PricingState,
};

use super::pricing_support::{
    all_attribute_values, all_items, all_offer_documents, attribute_values, call, column_of,
    csv_rows, err, error_message, fetch_published, list_member, offer_attribute,
    offer_dimension_values, offer_documents, ok, ok_addressed, product_sku, router,
    router_with_engine, service_codes, service_entry, split_https_url, ARN_PREFIX, JAN_1_2022,
    JAN_1_2024, JUL_1_2024, MAX_PAGE,
};

/// The endpoint a client states it dialled this emulator at, as the header set a request
/// carries it in, and the authority a URL announced for that request is rooted at.
///
/// A client resolves nothing but the endpoint it is already talking to, so an address this
/// emulator announces for it to fetch has to lead back to that endpoint.
const REACHED_HOST: &str = "127.0.0.1:9297";
const ANNOUNCED_HOST: &str = REACHED_HOST;
const REACHED_AT: &[(&str, &str)] = &[("host", REACHED_HOST)];

/// The authority this emulator reports for ITSELF when it is served on no port at all,
/// which is what an emulator mounted in a test process is: the authority of
/// `smithy_server_runtime::UNSERVED_URL_BASE`, the host RFC 6761 reserves so that nothing
/// resolves it. Restated here as the rows' expectation and checked against the framework's
/// own constant by the test, so a respelling cannot pass unnoticed.
const UNSERVED_AUTHORITY: &str = "emulator.invalid";

#[tokio::test]
async fn describe_services_reports_the_catalog_and_its_attribute_names() {
    let router = router();

    // Every seeded service, with its format version.
    let all = ok(&router, "DescribeServices", &json!({})).await;
    assert_eq!(
        all.get("FormatVersion").and_then(Value::as_str),
        Some("aws_v1"),
        "unfiltered DescribeServices must report the catalog format version, got {all}"
    );
    let codes = service_codes(&all);
    assert!(
        codes.contains(&"AmazonEC2".to_string()) && codes.contains(&"AmazonS3".to_string()),
        "case unfiltered: expected the seeded services, got {codes:?}"
    );

    // With a ServiceCode: exactly that service, with the attribute names the catalog
    // holds for it — and each is the same entry the unfiltered call reported.
    for service_code in &codes {
        let one = ok(
            &router,
            "DescribeServices",
            &json!({ "ServiceCode": service_code }),
        )
        .await;
        let services = list_member(&one, "Services");
        assert_eq!(
            services.len(),
            1,
            "case {service_code}: expected exactly one Service, got {one}"
        );
        assert_eq!(
            Some(services[0].clone()),
            service_entry(&all, service_code),
            "case {service_code}: the filtered entry must equal the unfiltered one"
        );
        let names: Vec<String> = list_member(&services[0], "AttributeNames")
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        assert!(
            !names.is_empty(),
            "case {service_code}: expected a non-empty AttributeNames, got {one}"
        );

        // Every attribute name reported must have values, and those values must be the
        // vocabulary the service PUBLISHES for it: the values its own products carry,
        // together with the published set of a pair the API publishes a wider one for
        // (`published_attribute_values`, the same source `GetAttributeValues` reads). Both
        // sides are PAGED to the end: a service whose products or values outrun one page
        // would otherwise be compared on two different page boundaries.
        let documents =
            all_offer_documents(&router, &json!({ "ServiceCode": service_code })).await;
        for name in &names {
            let values = all_attribute_values(
                &router,
                &json!({ "ServiceCode": service_code, "AttributeName": name }),
            )
            .await;
            assert!(
                !values.is_empty(),
                "case {service_code}/{name}: an attribute DescribeServices reports must \
                 have values, got {values:?}"
            );
            let published: BTreeSet<String> = documents
                .iter()
                .flat_map(|document| offer_dimension_values(document, name))
                .chain(
                    published_attribute_values(service_code, name)
                        .iter()
                        .map(|value| (*value).to_string()),
                )
                .collect();
            assert_eq!(
                values.iter().cloned().collect::<BTreeSet<String>>(),
                published,
                "case {service_code}/{name}: GetAttributeValues must return the values the \
                 service publishes for the attribute"
            );
        }
    }

    // A read leaves the catalog as it was: the same call answers the same way.
    let again = ok(&router, "DescribeServices", &json!({})).await;
    assert_eq!(
        all, again,
        "DescribeServices must not change what a later caller sees"
    );

    // The catalog is published in one format version; another one is a bad parameter.
    err(
        &router,
        "DescribeServices",
        &json!({ "FormatVersion": "aws_v2" }),
        400,
        "InvalidParameterException",
    )
    .await;
}

#[tokio::test]
async fn get_attribute_values_returns_the_distinct_values_of_the_attribute() {
    let router = router();

    // Rows differ in service, attribute and the number of distinct values the service
    // publishes for it; the expected sets are the published vocabulary of the pair — the
    // values the seeded products carry (which the previous test pins against GetProducts)
    // together with the set the API publishes beyond them. Each list is sorted, which is
    // the order the catalog reports its values in. An attribute whose published value set
    // outruns one page — `instanceType` — is covered by `published_catalog.rs`, which
    // pages it.
    let cases: &[(&str, &str, &[&str])] = &[
        (
            // The instance families the Price List API reports for EC2 compute.
            "AmazonEC2",
            "instanceFamily",
            &[
                "Compute optimized",
                "GPU instance",
                "General purpose",
                "Memory optimized",
                "Storage optimized",
            ],
        ),
        ("AmazonEC2", "operatingSystem", &["Linux", "Windows"]),
        (
            // The EBS volume-type labels the Price List API publishes for EC2.
            "AmazonEC2",
            "volumeType",
            &[
                "Cold HDD",
                "General Purpose",
                "Magnetic",
                "Provisioned IOPS",
                "Throughput Optimized HDD",
            ],
        ),
        ("AmazonEC2", "locationType", &["AWS Region"]),
        // The tenancies the Price List API publishes for EC2: every way the hardware an
        // hour is billed on can be dedicated, the dedicated HOST and the products the
        // dimension does not apply to included — wider than the compute SKUs this catalog
        // prices a separate product for.
        (
            "AmazonEC2",
            "tenancy",
            &["Dedicated", "Host", "NA", "Reserved", "Shared"],
        ),
        (
            "AmazonS3",
            "storageClass",
            &["Archive", "General Purpose", "Infrequent Access"],
        ),
        (
            "AmazonS3",
            "regionCode",
            &["ap-northeast-1", "eu-west-1", "us-east-1", "us-west-2"],
        ),
        (
            "AmazonSNS",
            "locationType",
            &["AWS Region"],
        ),
    ];

    for (service_code, attribute_name, expected) in cases.iter().copied() {
        let response = ok(
            &router,
            "GetAttributeValues",
            &json!({ "ServiceCode": service_code, "AttributeName": attribute_name }),
        )
        .await;
        let actual = attribute_values(&response);
        assert_eq!(
            actual,
            expected.iter().map(|v| (*v).to_string()).collect::<Vec<_>>(),
            "case {service_code}/{attribute_name}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            response.get("NextToken").is_none() || response["NextToken"].is_null(),
            "case {service_code}/{attribute_name}: a single page must carry no NextToken, \
             got {response}"
        );

        // Each value the catalog prices a product for selects at least one, and every
        // product it selects carries exactly that value. A value the API publishes for the
        // pair that this catalog prices no product for selects an empty page instead — a
        // legitimate empty selection, since the vocabulary is the API's and not a promise
        // that this catalog prices every combination of it.
        let published = published_attribute_values(service_code, attribute_name);
        for value in &actual {
            let products = ok(
                &router,
                "GetProducts",
                &json!({
                    "ServiceCode": service_code,
                    "Filters": [{ "Type": "TERM_MATCH", "Field": attribute_name, "Value": value }],
                }),
            )
            .await;
            let documents = offer_documents(&products);
            if documents.is_empty() {
                assert!(
                    published.contains(&value.as_str()),
                    "case {service_code}/{attribute_name}={value}: a value no published \
                     vocabulary states must select at least one product, got {products}"
                );
                continue;
            }
            for document in &documents {
                assert_eq!(
                    offer_attribute(document, attribute_name).as_deref(),
                    Some(value.as_str()),
                    "case {service_code}/{attribute_name}={value}: a filtered product must \
                     carry the filtered value, got {document}"
                );
            }
        }
    }

    // An unknown service, and an attribute the service does not publish: both SELECT no
    // value, which is an empty list rather than a refusal (see
    // `a_selection_that_matches_nothing_is_an_empty_page`).
    for body in [
        json!({ "ServiceCode": "NoSuchService", "AttributeName": "instanceType" }),
        json!({ "ServiceCode": "AmazonEC2", "AttributeName": "noSuchAttribute" }),
    ] {
        let response = ok(&router, "GetAttributeValues", &body).await;
        let actual = attribute_values(&response);
        assert!(
            actual.is_empty(),
            "case {body}: expected no values, got {actual:?}"
        );
    }
}

/// Whether `document` satisfies the filter, by the comparison the `FilterType` member
/// documents: `TERM_MATCH`/`EQUALS` the same value, `CONTAINS` a substring, and
/// `ANY_OF`/`NONE_OF` membership of the comma-separated list. A filter's VALUE is
/// compared to the attribute's without regard to case. `ServiceCode` is the pseudo-field
/// the `Filter.Field` doc names beside the attribute names.
fn selects(filter_type: &str, field: &str, value: &str, document: &Value) -> bool {
    let field_value = if field == "ServiceCode" {
        document
            .get("serviceCode")
            .and_then(Value::as_str)
            .map(str::to_string)
    } else {
        offer_attribute(document, field)
    };
    let field_value = field_value.as_deref();
    let listed = |candidate: &str| {
        value
            .split(',')
            .map(str::trim)
            .any(|alternative| alternative.eq_ignore_ascii_case(candidate))
    };
    match filter_type {
        "TERM_MATCH" | "EQUALS" => {
            field_value.is_some_and(|actual| actual.eq_ignore_ascii_case(value))
        }
        "CONTAINS" => field_value.is_some_and(|actual| {
            actual
                .to_ascii_lowercase()
                .contains(&value.to_ascii_lowercase())
        }),
        "ANY_OF" => field_value.is_some_and(listed),
        "NONE_OF" => field_value.is_none_or(|actual| !listed(actual)),
        other => panic!("case {field}={value}: unexpected filter type {other}"),
    }
}

#[tokio::test]
async fn get_products_applies_every_filter_type() {
    let router = router();

    let unfiltered = ok(
        &router,
        "GetProducts",
        &json!({ "ServiceCode": "AmazonEC2" }),
    )
    .await;
    assert_eq!(
        unfiltered.get("FormatVersion").and_then(Value::as_str),
        Some("aws_v1"),
        "GetProducts must echo the catalog format version, got {unfiltered}"
    );
    // The whole result set, paged to the end: the service prices more products than one
    // page holds, so the universe a filter is judged against must be the whole catalog.
    let documents = all_offer_documents(&router, &json!({ "ServiceCode": "AmazonEC2" })).await;

    // One row per filter type the model declares (FilterType: TERM_MATCH, EQUALS,
    // CONTAINS, ANY_OF, NONE_OF), over fields that differ in how many products they
    // select, plus the `ServiceCode` pseudo-field. `min_matches` is what the row must
    // actually exercise, so a row can never pass by matching nothing by accident.
    let cases: &[(&str, &str, &str, usize)] = &[
        ("TERM_MATCH", "instanceType", "t2.micro", 1),
        ("TERM_MATCH", "location", "Asia Pacific (Tokyo)", 3),
        ("EQUALS", "operatingSystem", "Windows", 2),
        ("EQUALS", "volumeApiName", "gp3", 3),
        ("CONTAINS", "usagetype", "BoxUsage:t3", 4),
        ("CONTAINS", "volumeType", "HDD", 2),
        ("ANY_OF", "instanceType", "t2.micro,t2.small,t2.medium", 3),
        ("ANY_OF", "regionCode", "eu-west-1,ap-northeast-1", 5),
        ("NONE_OF", "instanceType", "t2.micro,t2.small", 10),
        ("NONE_OF", "operatingSystem", "Windows", 10),
        ("TERM_MATCH", "ServiceCode", "AmazonEC2", 20),
        // A filter on another service's code selects nothing in this one.
        ("TERM_MATCH", "ServiceCode", "AmazonS3", 0),
    ];

    for (filter_type, field, value, min_matches) in cases.iter().copied() {
        // The documented comparison, applied here to the unfiltered result set: the
        // handler must return exactly the products it selects, no more and no fewer.
        let expected: BTreeSet<String> = documents
            .iter()
            .filter(|document| selects(filter_type, field, value, document))
            .map(product_sku)
            .collect();
        assert!(
            expected.len() >= min_matches,
            "case {filter_type} {field}={value}: the catalog must exercise this filter, \
             only {} of the {} products match",
            expected.len(),
            documents.len()
        );
        let actual: BTreeSet<String> = all_offer_documents(
            &router,
            &json!({
                "ServiceCode": "AmazonEC2",
                "Filters": [{ "Type": filter_type, "Field": field, "Value": value }],
            }),
        )
        .await
        .iter()
        .map(product_sku)
        .collect();
        assert_eq!(
            actual, expected,
            "case {filter_type} {field}={value}: expected {expected:?}, got {actual:?}"
        );
    }

    // Two filters that must BOTH hold select the intersection.
    let both: BTreeSet<String> = all_offer_documents(
        &router,
        &json!({
            "ServiceCode": "AmazonEC2",
            "Filters": [
                { "Type": "TERM_MATCH", "Field": "instanceType", "Value": "m5.large" },
                { "Type": "TERM_MATCH", "Field": "operatingSystem", "Value": "Windows" },
            ],
        }),
    )
    .await
    .iter()
    .map(product_sku)
    .collect();
    let expected: BTreeSet<String> = documents
        .iter()
        .filter(|document| {
            selects("TERM_MATCH", "instanceType", "m5.large", document)
                && selects("TERM_MATCH", "operatingSystem", "Windows", document)
        })
        .map(product_sku)
        .collect();
    assert!(
        !expected.is_empty(),
        "the catalog must hold a Windows m5.large for this row to mean anything"
    );
    assert_eq!(
        both, expected,
        "case two filters: expected {expected:?}, got {both:?}"
    );

    // A ServiceCode the catalog publishes no offers for selects no product, which is an
    // empty PriceList rather than a refusal.
    let unknown = ok(
        &router,
        "GetProducts",
        &json!({ "ServiceCode": "NoSuchService" }),
    )
    .await;
    assert!(
        list_member(&unknown, "PriceList").is_empty(),
        "case an unknown ServiceCode: expected an empty PriceList, got {unknown}"
    );
    err(
        &router,
        "GetProducts",
        &json!({ "ServiceCode": "AmazonEC2", "FormatVersion": "aws_v2" }),
        400,
        "InvalidParameterException",
    )
    .await;
}

/// One row of the re-casing table: the filter type, the field it names, the canonical
/// value the catalog publishes for that field, and the canonical filter set that narrows
/// the query to a handful of products.
type RecasedFilterRow = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

#[tokio::test]
async fn a_filter_value_selects_the_same_products_however_it_is_cased() {
    let router = router();

    // Rows: one per filter type the model declares, over fields whose published values
    // carry upper- and lower-case letters, digits, dots, hyphens and spaces, plus the
    // `ServiceCode` pseudo-field. `scope` is a canonical filter set that narrows the
    // query to a handful of products, so each row reads the whole selection off one
    // page; the filter UNDER TEST is the one that gets re-cased.
    let cases: &[RecasedFilterRow] = &[
        (
            "TERM_MATCH",
            "instanceType",
            "t3.micro",
            &[("regionCode", "us-west-2"), ("capacitystatus", "Used")],
        ),
        (
            "TERM_MATCH",
            "operatingSystem",
            "Linux",
            &[("regionCode", "us-west-2"), ("instanceType", "t3.micro")],
        ),
        (
            "TERM_MATCH",
            "operatingSystem",
            "Windows",
            &[("regionCode", "us-west-2"), ("instanceType", "t3.micro")],
        ),
        (
            "TERM_MATCH",
            "location",
            "US West (Oregon)",
            &[("instanceType", "t3.nano"), ("capacitystatus", "Used")],
        ),
        (
            "TERM_MATCH",
            "capacitystatus",
            "AllocatedCapacityReservation",
            &[("regionCode", "us-west-2"), ("instanceType", "t3.micro")],
        ),
        (
            "TERM_MATCH",
            "ServiceCode",
            "AmazonEC2",
            &[("regionCode", "us-west-2"), ("instanceType", "t3.micro")],
        ),
        ("EQUALS", "volumeApiName", "gp3", &[("regionCode", "us-west-2")]),
        (
            "EQUALS",
            "licenseModel",
            "No License required",
            &[("regionCode", "us-west-2"), ("instanceType", "t3.micro")],
        ),
        (
            "CONTAINS",
            "usagetype",
            "BoxUsage:t3",
            &[("regionCode", "us-west-2"), ("operatingSystem", "Linux")],
        ),
        ("CONTAINS", "volumeType", "HDD", &[("regionCode", "us-west-2")]),
        (
            "ANY_OF",
            "instanceType",
            "t2.micro,t2.small",
            &[("regionCode", "us-east-1"), ("capacitystatus", "Used")],
        ),
        (
            "ANY_OF",
            "regionCode",
            "eu-west-1,ap-northeast-1",
            &[("instanceType", "t3.micro"), ("capacitystatus", "Used")],
        ),
        (
            "NONE_OF",
            "instanceType",
            "t2.micro,t2.small",
            &[
                ("regionCode", "us-west-2"),
                ("operatingSystem", "Linux"),
                ("capacitystatus", "Used"),
            ],
        ),
        (
            "NONE_OF",
            "tenancy",
            "Dedicated",
            &[("regionCode", "us-west-2"), ("instanceType", "t3.micro")],
        ),
    ];

    for (filter_type, field, canonical, scope) in cases.iter().copied() {
        let query = |value: String| {
            let mut filters: Vec<Value> = scope
                .iter()
                .map(|(scope_field, scope_value)| {
                    json!({ "Type": "TERM_MATCH", "Field": scope_field, "Value": scope_value })
                })
                .collect();
            filters.push(json!({ "Type": filter_type, "Field": field, "Value": value }));
            json!({
                "ServiceCode": "AmazonEC2",
                "Filters": Value::Array(filters),
                "MaxResults": 100,
            })
        };

        let canonical_answer = ok(&router, "GetProducts", &query(canonical.to_string())).await;
        assert!(
            canonical_answer
                .get("NextToken")
                .is_none_or(Value::is_null),
            "case {filter_type} {field}={canonical}: the narrowed query must fit one page, \
             got {canonical_answer}"
        );
        let expected: BTreeSet<String> = offer_documents(&canonical_answer)
            .iter()
            .map(product_sku)
            .collect();
        assert!(
            !expected.is_empty(),
            "case {filter_type} {field}={canonical}: the canonical casing must select \
             products for this row to mean anything"
        );

        // The same value in every casing a client can hold it in.
        for recased in [
            canonical.to_ascii_lowercase(),
            canonical.to_ascii_uppercase(),
            swap_case(canonical),
        ] {
            let case = format!("{filter_type} {field}={recased}");
            let response = ok(&router, "GetProducts", &query(recased.clone())).await;
            let documents = offer_documents(&response);
            let actual: BTreeSet<String> = documents.iter().map(product_sku).collect();
            assert_eq!(
                actual, expected,
                "case {case}: a re-cased value must select the products the canonical \
                 {canonical:?} selects, got {} of them",
                actual.len()
            );

            // The selected products keep the canonical attribute values the catalog
            // publishes: the comparison ignores case, the answer re-cases nothing.
            if matches!(filter_type, "TERM_MATCH" | "EQUALS") && field != "ServiceCode" {
                for document in &documents {
                    assert_eq!(
                        offer_attribute(document, field).as_deref(),
                        Some(canonical),
                        "case {case}: {} must still report {field}={canonical}, got {document}",
                        product_sku(document)
                    );
                }
            }
        }
    }
}

/// `text` with the case of every ASCII letter flipped: a casing that is neither the
/// value's own nor either uniform one.
fn swap_case(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_ascii_uppercase() {
                character.to_ascii_lowercase()
            } else {
                character.to_ascii_uppercase()
            }
        })
        .collect()
}

#[tokio::test]
async fn paginated_reads_walk_the_whole_result_set_once() {
    let router = router();

    // Rows differ in operation, page size and result-set size; each must yield every
    // item of the unpaged call exactly once, in the same order.
    let cases: &[(&str, Value, i64, &str)] = &[
        (
            "GetProducts",
            json!({ "ServiceCode": "AmazonS3" }),
            1,
            "PriceList",
        ),
        (
            "GetProducts",
            json!({ "ServiceCode": "AmazonS3" }),
            5,
            "PriceList",
        ),
        ("DescribeServices", json!({}), 25, "Services"),
        (
            "GetAttributeValues",
            json!({ "ServiceCode": "AmazonEC2", "AttributeName": "volumeType" }),
            2,
            "AttributeValues",
        ),
        (
            "ListPriceLists",
            json!({
                "ServiceCode": "AmazonS3",
                "CurrencyCode": "USD",
                "EffectiveDate": JUL_1_2024,
            }),
            3,
            "PriceLists",
        ),
    ];

    for (operation, mut body, page_size, items_member) in cases.iter().cloned() {
        // The whole selected set, walked to the end at the largest page the operations
        // accept: a selection wider than one page — the price lists the API publishes per
        // Region — is not what one call answers, so the expectation is the walk, not a
        // single response.
        let expected = all_items(&router, operation, &body, items_member).await;
        assert!(
            expected.len() > usize::try_from(page_size).expect("a small page size"),
            "case {operation}: the test needs more items than one page to page over, got \
             {}",
            expected.len()
        );

        let mut collected: Vec<Value> = Vec::new();
        let mut next_token: Option<String> = None;
        // Bounded so a token that never advances fails the test instead of hanging.
        for _ in 0..=expected.len() {
            body["MaxResults"] = json!(page_size);
            match &next_token {
                Some(token) => body["NextToken"] = json!(token),
                None => {
                    body.as_object_mut()
                        .expect("an object body")
                        .remove("NextToken");
                }
            }
            let page = ok(&router, operation, &body).await;
            let items = list_member(&page, items_member);
            assert!(
                items.len() <= usize::try_from(page_size).expect("a small page size"),
                "case {operation} page size {page_size}: a page must not exceed \
                 MaxResults, got {}",
                items.len()
            );
            collected.extend(items);
            next_token = page
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            if next_token.is_none() {
                break;
            }
        }
        assert!(
            next_token.is_none(),
            "case {operation} page size {page_size}: paging must terminate, still holding \
             {next_token:?}"
        );
        assert_eq!(
            collected, expected,
            "case {operation} page size {page_size}: paging must yield every item once, \
             in order"
        );
    }

    // A token minted for one query cannot be replayed against another: the same offset
    // would name an unrelated item.
    let first_page = ok(
        &router,
        "GetProducts",
        &json!({ "ServiceCode": "AmazonEC2", "MaxResults": 1 }),
    )
    .await;
    let ec2_token = first_page
        .get("NextToken")
        .and_then(Value::as_str)
        .expect("a first page of one has a NextToken")
        .to_string();
    let (status, parsed) = call(
        &router,
        "GetProducts",
        &json!({ "ServiceCode": "AmazonS3", "NextToken": ec2_token }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case token minted for another query: expected HTTP 400, got {status} with {parsed}"
    );
    assert_eq!(
        parsed.get("__type").and_then(Value::as_str),
        Some("InvalidNextTokenException"),
        "case token minted for another query: expected InvalidNextTokenException, got \
         {parsed}"
    );
}

#[tokio::test]
async fn list_price_lists_selects_by_service_currency_region_and_effective_date() {
    let router = router();

    // Rows differ in the member that selects: service, currency, Region and the
    // effective instant. `expect_any` says whether the catalog publishes anything for
    // the row at all.
    let cases: &[(&str, &str, Option<&str>, i64, bool)] = &[
        ("AmazonEC2", "USD", None, JUL_1_2024, true),
        ("AmazonEC2", "USD", Some("eu-west-1"), JUL_1_2024, true),
        ("AmazonEC2", "USD", Some("ap-northeast-1"), JAN_1_2024, true),
        ("AmazonEC2", "CNY", Some("cn-north-1"), JUL_1_2024, true),
        ("AmazonS3", "USD", None, JAN_1_2024, true),
        // The service the catalog prices with one usage type per Region is just as
        // reachable as the two it prices in depth.
        ("AmazonSNS", "USD", Some("us-east-1"), JUL_1_2024, true),
        // No version is in effect before the earliest one.
        ("AmazonEC2", "USD", None, JAN_1_2022, false),
        // A Region the catalog publishes nothing in, and a currency/Region mismatch.
        ("AmazonEC2", "USD", Some("us-east-9"), JUL_1_2024, false),
        ("AmazonEC2", "CNY", Some("us-east-1"), JUL_1_2024, false),
    ];

    for (service_code, currency, region, effective, expect_any) in cases.iter().copied() {
        let mut body = json!({
            "ServiceCode": service_code,
            "CurrencyCode": currency,
            "EffectiveDate": effective,
        });
        if let Some(region) = region {
            body["RegionCode"] = json!(region);
        }
        let case = format!("{service_code}/{currency}/{region:?}@{effective}");
        let response = ok(&router, "ListPriceLists", &body).await;
        let lists = list_member(&response, "PriceLists");
        assert_eq!(
            !lists.is_empty(),
            expect_any,
            "case {case}: expected any={expect_any}, got {response}"
        );
        for entry in &lists {
            assert_eq!(
                entry.get("CurrencyCode").and_then(Value::as_str),
                Some(currency),
                "case {case}: every entry must be denominated in the requested currency, \
                 got {entry}"
            );
            if let Some(region) = region {
                assert_eq!(
                    entry.get("RegionCode").and_then(Value::as_str),
                    Some(region),
                    "case {case}: every entry must be for the requested Region, got {entry}"
                );
            }
            let arn = entry
                .get("PriceListArn")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert!(
                arn.starts_with(ARN_PREFIX) && arn.len() >= 18,
                "case {case}: the ARN must match the modelled pattern, got {arn:?}"
            );
            assert!(
                !list_member(entry, "FileFormats").is_empty(),
                "case {case}: every entry must report its file formats, got {entry}"
            );
        }
    }

    // The requested instant SELECTS a version rather than accumulating the history:
    // each Region is reported exactly once, and the version the ARN names is the newest
    // one in effect at that instant — so a later instant names a newer version where one
    // was published since, and never an older one.
    let entries_by_region = |response: &Value| -> BTreeMap<String, String> {
        let mut by_region: BTreeMap<String, String> = BTreeMap::new();
        for entry in list_member(response, "PriceLists") {
            let region = entry
                .get("RegionCode")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let arn = entry
                .get("PriceListArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                by_region.insert(region.clone(), arn).is_none(),
                "case {region}: a Region's price list must be reported once, got \
                 {response}"
            );
        }
        by_region
    };
    for service_code in ["AmazonEC2", "AmazonS3", "AWSLambda"] {
        let query = |effective: i64| {
            json!({
                "ServiceCode": service_code,
                "CurrencyCode": "USD",
                "EffectiveDate": effective,
            })
        };
        let earlier = entries_by_region(&ok(&router, "ListPriceLists", &query(JAN_1_2024)).await);
        let later = entries_by_region(&ok(&router, "ListPriceLists", &query(JUL_1_2024)).await);
        assert!(
            !earlier.is_empty(),
            "case {service_code}: the catalog must publish a price list at the earlier \
             instant"
        );
        assert_eq!(
            earlier.keys().collect::<Vec<&String>>(),
            later.keys().collect::<Vec<&String>>(),
            "case {service_code}: both instants must cover the same Regions"
        );
        // The version is the ARN's next-to-last segment; it moves forward with the
        // instant, never back.
        let version = |arn: &str| -> String {
            arn.rsplit('/')
                .nth(1)
                .unwrap_or_default()
                .to_string()
        };
        for (region, earlier_arn) in &earlier {
            let later_arn = &later[region];
            assert!(
                version(later_arn) > version(earlier_arn),
                "case {service_code}/{region}: the later instant must name the newer \
                 version, got {earlier_arn} then {later_arn}"
            );
        }
    }

    // The ARNs are stored, not minted per call: the same query answers identically.
    let query = json!({
        "ServiceCode": "AmazonEC2",
        "CurrencyCode": "USD",
        "EffectiveDate": JUL_1_2024,
    });
    assert_eq!(
        ok(&router, "ListPriceLists", &query).await,
        ok(&router, "ListPriceLists", &query).await,
        "ListPriceLists must report the stored ARNs, not freshly randomized ones"
    );

    // An unfiltered listing covers every Region the service reports products in, within
    // the partition the currency belongs to — and MORE: the API publishes a price list per
    // Region of the service's footprint, which is wider than the Regions this catalog seeds
    // products in, so the listing has to be PAGED to be read whole and its breadth outruns
    // one maximum page.
    for service_code in ["AmazonEC2", "AmazonS3", "AWSLambda"] {
        let product_regions: BTreeSet<String> = attribute_values(
            &ok(
                &router,
                "GetAttributeValues",
                &json!({ "ServiceCode": service_code, "AttributeName": "regionCode" }),
            )
            .await,
        )
        .into_iter()
        .filter(|region| !region.starts_with("cn-"))
        .collect();
        let listed = all_items(
            &router,
            "ListPriceLists",
            &json!({
                "ServiceCode": service_code,
                "CurrencyCode": "USD",
                "EffectiveDate": JUL_1_2024,
            }),
            "PriceLists",
        )
        .await;
        let listed_regions: BTreeSet<String> = listed
            .iter()
            .filter_map(|entry| entry.get("RegionCode").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        assert!(
            product_regions.is_subset(&listed_regions),
            "case {service_code}: every Region the service reports products in must have a \
             USD price list, missing {:?}",
            product_regions
                .difference(&listed_regions)
                .collect::<Vec<&String>>()
        );
        assert!(
            listed_regions.len() > usize::try_from(MAX_PAGE).expect("a small page"),
            "case {service_code}: the API publishes more price lists than one maximum page, \
             got {}",
            listed_regions.len()
        );
    }

    // Every Region the catalog reports for a service has a price list for it, in the
    // currency of that Region's partition — the linkage the model documents on
    // `PriceList.RegionCode`.
    let regions = attribute_values(
        &ok(
            &router,
            "GetAttributeValues",
            &json!({ "ServiceCode": "AmazonEC2", "AttributeName": "regionCode" }),
        )
        .await,
    );
    assert!(
        regions.len() > 10,
        "the catalog must price EC2 in more Regions than one page of ten, got {}",
        regions.len()
    );
    for region in &regions {
        let currency = if region.starts_with("cn-") { "CNY" } else { "USD" };
        let response = ok(
            &router,
            "ListPriceLists",
            &json!({
                "ServiceCode": "AmazonEC2",
                "CurrencyCode": currency,
                "RegionCode": region,
                "EffectiveDate": JUL_1_2024,
            }),
        )
        .await;
        let lists = list_member(&response, "PriceLists");
        assert!(
            !lists.is_empty(),
            "case RegionCode {region}: a Region the catalog reports must have a price \
             list, got {response}"
        );
        for entry in &lists {
            assert_eq!(
                entry.get("RegionCode").and_then(Value::as_str),
                Some(region.as_str()),
                "case RegionCode {region}: every entry must be for that Region, got {entry}"
            );
        }
    }

    // A `ServiceCode` the API publishes no service for is a resource this operation
    // RESOLVES and cannot: a refusal rather than a page.
    let unknown = err(
        &router,
        "ListPriceLists",
        &json!({
            "ServiceCode": "NoSuchService",
            "CurrencyCode": "USD",
            "EffectiveDate": JAN_1_2024,
        }),
        400,
        "ResourceNotFoundException",
    )
    .await;
    assert_eq!(
        error_message(&unknown),
        "The specified service does not exist.",
        "case an unknown ServiceCode: expected the API's fixed sentence, got {unknown}"
    );
}

/// The currencies every `pricePerUnit` in a price-list file is keyed by.
///
/// The file nests `terms.<term type>.<SKU>.<offer term code>.priceDimensions.<rate
/// code>.pricePerUnit`, so this walks all five levels.
fn price_per_unit_currencies(file: &Value) -> BTreeSet<String> {
    let mut currencies = BTreeSet::new();
    let Some(by_term_type) = file.get("terms").and_then(Value::as_object) else {
        return currencies;
    };
    for by_sku in by_term_type.values() {
        for by_term_code in by_sku.as_object().into_iter().flat_map(|skus| skus.values()) {
            for term in by_term_code
                .as_object()
                .into_iter()
                .flat_map(|terms| terms.values())
            {
                for dimension in term
                    .get("priceDimensions")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flat_map(|dimensions| dimensions.values())
                {
                    for currency in dimension
                        .get("pricePerUnit")
                        .and_then(Value::as_object)
                        .into_iter()
                        .flat_map(|rates| rates.keys())
                    {
                        currencies.insert(currency.clone());
                    }
                }
            }
        }
    }
    currencies
}

#[tokio::test]
async fn every_listed_price_list_arn_resolves_to_a_stable_file_url() {
    let (router, engine) = router_with_engine();

    // Rows differ in the service, the Region the price list covers and the currency it
    // is denominated in, including a service the catalog prices with a single usage
    // type per Region and the partition whose files are not denominated in USD.
    let cases: &[(&str, &str, &str)] = &[
        ("AmazonEC2", "us-east-1", "USD"),
        ("AmazonEC2", "eu-west-1", "USD"),
        ("AmazonEC2", "cn-north-1", "CNY"),
        ("AmazonS3", "us-east-1", "USD"),
        ("AmazonSNS", "us-east-1", "USD"),
    ];

    let mut urls: BTreeSet<String> = BTreeSet::new();
    for (service_code, region_code, currency_code) in cases.iter().copied() {
        let listed = ok(
            &router,
            "ListPriceLists",
            &json!({
                "ServiceCode": service_code,
                "CurrencyCode": currency_code,
                "RegionCode": region_code,
                "EffectiveDate": JUL_1_2024,
            }),
        )
        .await;
        let entries = list_member(&listed, "PriceLists");
        assert!(
            !entries.is_empty(),
            "case {service_code}/{region_code}: the round trip needs a listed price list, \
             got {listed}"
        );

        // The products the price list covers: the ones GetProducts returns for its
        // Region, paged to the end. The file must carry exactly these, priced as their
        // offer documents price them.
        let in_region: BTreeSet<String> = all_offer_documents(
            &router,
            &json!({
                "ServiceCode": service_code,
                "Filters": [{
                    "Type": "TERM_MATCH",
                    "Field": "regionCode",
                    "Value": region_code,
                }],
            }),
        )
        .await
        .iter()
        .map(product_sku)
        .collect();
        assert!(
            !in_region.is_empty(),
            "case {service_code}/{region_code}: the Region must have products"
        );

        for entry in &entries {
            let arn = entry
                .get("PriceListArn")
                .and_then(Value::as_str)
                .expect("a listed price list carries its ARN");
            let formats: Vec<String> = list_member(entry, "FileFormats")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            assert!(
                !formats.is_empty(),
                "case {arn}: a listed price list carries its file formats"
            );
            for file_format in &formats {
                let request = json!({ "PriceListArn": arn, "FileFormat": file_format });
                let first = ok_addressed(&router, "GetPriceListFileUrl", &request, REACHED_AT)
                    .await;
                let url = first
                    .get("Url")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                assert!(
                    url.ends_with(&format!(".{file_format}")),
                    "case {arn}/{file_format}: expected a URL for the requested format, \
                     got {url:?}"
                );
                // The URL must address the endpoint this call was made against — the one
                // address the caller that asked for it can reach.
                let (host, path) = split_https_url(&url).unwrap_or_else(|| {
                    panic!("case {arn}/{file_format}: not an https URL: {url:?}")
                });
                assert_eq!(
                    host, ANNOUNCED_HOST,
                    "case {arn}/{file_format}: the file host must be the endpoint the \
                     call reached, got {host:?} in {url:?}"
                );

                // And something must actually be served there: the same renderer the
                // emulator's front door runs produces the file from the catalog.
                let state = engine.state::<PricingState>();
                let (content_type, body) =
                    render_price_list_file(&state, &path).unwrap_or_else(|| {
                        panic!("case {arn}/{file_format}: nothing is served at {path:?}")
                    });
                // Every format the entry lists is served, in that format's own media
                // type, carrying the same products and the same currency.
                match file_format.as_str() {
                    "json" => {
                        assert_eq!(
                            content_type, "application/json",
                            "case {arn}/{file_format}: wrong content type"
                        );
                        let file: Value = serde_json::from_str(&body).unwrap_or_else(|e| {
                            panic!("case {arn}/{file_format}: the file must be JSON: {e}")
                        });
                        assert_eq!(
                            file.get("offerCode").and_then(Value::as_str),
                            Some(service_code),
                            "case {arn}/{file_format}: the file must name its service, got \
                             {file}"
                        );
                        assert_eq!(
                            file.get("currencyCode").and_then(Value::as_str),
                            Some(currency_code),
                            "case {arn}/{file_format}: the file must be denominated as listed"
                        );
                        // And denominated in that currency all the way down: a file priced
                        // in another currency than the one its header names cannot be read
                        // as a price list at all.
                        let rates = price_per_unit_currencies(&file);
                        assert!(
                            !rates.is_empty(),
                            "case {arn}/{file_format}: the file must carry priced dimensions"
                        );
                        assert_eq!(
                            rates,
                            BTreeSet::from([currency_code.to_string()]),
                            "case {arn}/{file_format}: every rate must be in the file's \
                             currency"
                        );
                        let in_file: BTreeSet<String> = file
                            .get("products")
                            .and_then(Value::as_object)
                            .map(|products| products.keys().cloned().collect())
                            .unwrap_or_default();
                        assert_eq!(
                            in_file, in_region,
                            "case {arn}/{file_format}: the file must carry the products of \
                             its Region"
                        );
                        for sku in &in_region {
                            assert!(
                                file.pointer(&format!("/terms/OnDemand/{sku}")).is_some(),
                                "case {arn}/{file_format}: every product in the file must be \
                                 priced, {sku} is not"
                            );
                        }
                    }
                    "csv" => {
                        assert_eq!(
                            content_type, "text/csv",
                            "case {arn}/{file_format}: wrong content type"
                        );
                        let (header, rows) = csv_rows(&body);
                        for column in ["SKU", "RateCode", "TermType", "PricePerUnit", "Currency"] {
                            assert!(
                                header.iter().any(|name| name == column),
                                "case {arn}/{file_format}: the header must carry the \
                                 {column} column, got {header:?}"
                            );
                        }
                        let priced: BTreeSet<String> =
                            rows.iter().filter_map(|row| row.first().cloned()).collect();
                        assert_eq!(
                            priced, in_region,
                            "case {arn}/{file_format}: the rows must price the products of \
                             its Region"
                        );
                        let currencies: BTreeSet<String> = rows
                            .iter()
                            .filter_map(|row| column_of(&header, row, "Currency"))
                            .collect();
                        assert_eq!(
                            currencies,
                            BTreeSet::from([currency_code.to_string()]),
                            "case {arn}/{file_format}: every row must be denominated as \
                             listed, got {currencies:?}"
                        );
                        // Flat and nested are the same data: a row per price dimension.
                        for row in &rows {
                            let rate = column_of(&header, row, "PricePerUnit").unwrap_or_default();
                            assert!(
                                rate.parse::<f64>().is_ok(),
                                "case {arn}/{file_format}: every row must state its rate, \
                                 got {rate:?}"
                            );
                        }
                    }
                    other => panic!("case {arn}: unexpected file format {other:?}"),
                }

                // The same ARN and format must resolve to the same URL on every call.
                let second = ok_addressed(&router, "GetPriceListFileUrl", &request, REACHED_AT)
                    .await;
                assert_eq!(
                    first, second,
                    "case {arn}/{file_format}: the URL must be the same on every call"
                );
                assert!(
                    urls.insert(url.clone()),
                    "case {arn}/{file_format}: each price-list file must have its own URL, \
                     {url:?} was already seen"
                );
            }
        }
    }

    // A path no price list publishes is served nothing, so a stray fetch cannot read
    // some other file.
    let state = engine.state::<PricingState>();
    assert!(
        render_price_list_file(&state, "/offers/v1.0/aws/AmazonEC2/nope/index.json").is_none(),
        "an unknown file path must serve nothing"
    );
}

/// RULE: a URL this API hands a caller to fetch later is rooted at the endpoint the CALL
/// was made against — the address a forwarding front end states the client dialled, else
/// the host the request states about itself, else the address this process reports for
/// itself — and that address really serves the file, through the same front door, to a
/// client holding it.
///
/// The rows span what the rule generalises over: the form of the endpoint a request states
/// (both loopback literals, one bracketed; the loopback zone with and without a port), what
/// a front end in front of this process states instead (host and port), a host of AWS's own
/// that this process does not answer on by name, and a request that states nothing at all.
/// In every row the announced authority is one this process answers on, and never an address
/// private to it.
#[tokio::test]
async fn a_published_file_url_is_rooted_at_the_endpoint_the_call_reached() {
    let router = router();

    // One published (ARN, format) of the catalog, read the way a client finds it.
    let listed = ok(
        &router,
        "ListPriceLists",
        &json!({
            "ServiceCode": "AmazonEC2",
            "CurrencyCode": "USD",
            "EffectiveDate": JAN_1_2024,
            "RegionCode": "us-east-1",
        }),
    )
    .await;
    let entry = list_member(&listed, "PriceLists")
        .into_iter()
        .next()
        .expect("the catalog publishes a price list for the Region");
    let arn = entry
        .get("PriceListArn")
        .and_then(Value::as_str)
        .expect("a listed price list carries its ARN")
        .to_string();
    let formats: Vec<String> = list_member(&entry, "FileFormats")
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    assert!(
        !formats.is_empty(),
        "the listed price list must advertise its file formats"
    );

    // (case, the headers the request carries, the authority the URL must be rooted at)
    type AddressingRow = (&'static str, &'static [(&'static str, &'static str)], &'static str);
    let rows: &[AddressingRow] = &[
        (
            "a loopback literal with the port it was dialled at",
            &[("host", "127.0.0.1:9297")],
            "127.0.0.1:9297",
        ),
        (
            "another port of the same interface",
            &[("host", "127.0.0.1:33971")],
            "127.0.0.1:33971",
        ),
        (
            "the IPv6 loopback literal",
            &[("host", "[::1]:9297")],
            "[::1]:9297",
        ),
        (
            "the loopback zone with a port",
            &[("host", "localhost:8443")],
            "localhost:8443",
        ),
        (
            "an endpoint stated with no port",
            &[("host", "localhost")],
            "localhost",
        ),
        (
            "a front end that states where the client dialled IT",
            &[
                ("host", "127.0.0.1:9297"),
                ("x-forwarded-host", "10.0.0.5"),
                ("x-forwarded-port", "8443"),
            ],
            "10.0.0.5:8443",
        ),
        (
            "a caller that resolves one of AWS's own hosts, which this process does not \
             answer on by name",
            &[("host", "pricing.us-east-1.amazonaws.com")],
            UNSERVED_AUTHORITY,
        ),
        ("a request that states nothing", &[], UNSERVED_AUTHORITY),
    ];

    // The two rows above expect the address this process reports for itself, which for an
    // emulator served on no port is the framework's own unserved base.
    assert_eq!(
        smithy_server_runtime::UNSERVED_URL_BASE,
        format!("https://{UNSERVED_AUTHORITY}"),
        "the unserved base this suite expects must be the framework's own"
    );

    for (case, addressing, expected_authority) in rows {
        for file_format in &formats {
            let resolved = ok_addressed(
                &router,
                "GetPriceListFileUrl",
                &json!({ "PriceListArn": &arn, "FileFormat": file_format }),
                addressing,
            )
            .await;
            let url = resolved
                .get("Url")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let (authority, path) = split_https_url(&url).unwrap_or_else(|| {
                panic!("case {case}/{file_format}: not an https URL: {url:?}")
            });
            assert_eq!(
                &authority, expected_authority,
                "case {case}/{file_format}: the URL must be rooted at the endpoint the \
                 call reached, got {authority:?} in {url:?}"
            );

            // The path is the published offer-file layout, and the announced address
            // really serves the file: a plain GET of it through the same front door, with
            // no credential and no modelled operation named, answers the file itself.
            assert!(
                path.starts_with("/offers/v1.0/"),
                "case {case}/{file_format}: the URL must address the offer-file tree, \
                 got {path:?}"
            );
            let (status, content_type, body) = fetch_published(&router, &path, addressing).await;
            assert_eq!(
                status, 200,
                "case {case}/{file_format}: the announced address must serve the file, \
                 got HTTP {status} with {body:.120?}"
            );
            let expected_type = match file_format.as_str() {
                "json" => "application/json",
                "csv" => "text/csv",
                other => panic!("case {case}: {other} is listed but no file is served for it"),
            };
            assert_eq!(
                content_type, expected_type,
                "case {case}/{file_format}: the file must be served in its own media type"
            );
            assert!(
                !body.is_empty(),
                "case {case}/{file_format}: the served file must carry the price list"
            );
        }
    }

    // And nothing else in that tree is served: a path the catalog publishes no file at is
    // a 404, not some other file.
    let (status, _, _) = fetch_published(
        &router,
        "/offers/v1.0/aws/AmazonEC2/nope/us-east-1/index.json",
        REACHED_AT,
    )
    .await;
    assert_eq!(
        status, 404,
        "case an unpublished path: expected HTTP 404, got {status}"
    );
}
