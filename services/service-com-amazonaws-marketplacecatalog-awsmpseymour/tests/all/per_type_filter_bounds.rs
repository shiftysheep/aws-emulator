// SPDX-License-Identifier: CC0-1.0

//! The two bounds `ListEntities` holds one entity type's own filter surface to, over every
//! `*Filters` shape the model declares.
//!
//! One rule is under test: a request may name at most eight fields of the type's own
//! `*Filters` shape and at most one of them by a wildcard, and the same two bounds hold for
//! every type the model declares such a shape for. Eight of the eleven shapes state the
//! count "a maximum of 8 filters in a single `ListEntities` request" — the seven carrying
//! the whole sentence "Client can add only one wildcard filter and a maximum of 8 filters
//! …" (the four product shapes plus `OfferFilters`, `PrincipalOfferFilters` and
//! `ResaleAuthorizationFilters`) and `OfferSetFilters`, which drops the wildcard clause —
//! and the wildcard clause is carried by those seven plus `SubsidiaryAuthorizationFilters`,
//! which states it without the count
//! (`smithy_query(query="doc", shape="OfferSetFilters")` /
//! `smithy_query(query="doc", shape="SubsidiaryAuthorizationFilters")`). So each bound is
//! stated by every shape whose fields can REACH it — only three shapes declare more than
//! eight fields and only four declare more than one `WildCardValue` field, and each of
//! those states the bound it can reach — while the shapes omitting a clause declare too few
//! fields, or too few wildcard fields, for the uniform bound to refuse anything their
//! documentation admits.
//!
//! The table below is the model's own answer, spelled out here rather than read from the
//! crate's own constants, so a bound that drifts from the model cannot make this suite pass
//! by quoting itself: each row carries how many fields that type's `*Filters` shape
//! declares, how many of them declare `WildCardValue`, a request naming as many fields as
//! the shape admits up to the maximum, a request one field past it where the shape has
//! enough fields to go past it, and the one- and two-wildcard requests.
//!
//! Every case goes through the router over HTTP against two persisted entities of the type,
//! so an accepted request is answered from state — the page carries the one entity its
//! fields name — and a refused one serves no page at all.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Map, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::state::{
    entity_arn, service_state, EntityRecord, SHAPED_ENTITY_TYPES,
};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The catalog every operation's `Catalog` member documents as its fixed value.
const CATALOG: &str = "AWSMarketplace";

/// The region the seeded entities' ARNs are written for, which is also the region the
/// requests below are signed for.
const REGION: &str = "eu-west-1";

/// A SigV4 credential scope naming this service's signing name (`aws-marketplace`), which
/// is what routes a request here.
const SIGNED_FOR_EU_WEST_1: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/aws-marketplace/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The `LastModifiedDate` every seeded entity carries, in `DateTimeISO8601`'s form.
const LAST_MODIFIED: &str = "2026-02-27T13:45:22Z";

/// The `Visibility` every seeded entity carries: a value every `*VisibilityString` enum of
/// the model publishes, so one row's visibility is filterable for every type.
const VISIBILITY: &str = "Limited";

/// The most fields of one entity type a request may filter on, as the `*Filters` shapes
/// that can reach it state it ("a maximum of 8 filters in a single `ListEntities`
/// request").
const DOCUMENTED_MAX_FIELDS: usize = 8;

/// The most of those fields a request may filter by a wildcard, as the `*Filters` shapes
/// declaring more than one `WildCardValue` field state it ("only one wildcard filter in a
/// single `ListEntities` request").
const DOCUMENTED_MAX_WILD_CARDS: usize = 1;

/// The `EntityId` of the entity each row's filters name.
fn match_id(entity_type: &str) -> String {
    entity_id(entity_type, "match")
}

/// The `EntityId` of the second entity of the type, which every accepted request below must
/// leave out of its page.
fn other_id(entity_type: &str) -> String {
    entity_id(entity_type, "other")
}

/// The `EntityId` of the entity of `entity_type` tagged `tag`, in the form that type's own
/// `EntityId` filter publishes: `OfferSetEntityIdFilterValueList`'s member is
/// `^offerset-[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$`, while the other types' members are
/// the generic `^[a-zA-Z0-9][.a-zA-Z0-9/-]+[a-zA-Z0-9]$`
/// (`smithy_query(query="shape", shape="OfferSetEntityIdFilterValueList")`).
fn entity_id(entity_type: &str, tag: &str) -> String {
    match entity_type {
        "OfferSet" => format!("offerset-{tag}"),
        _ => format!("ent-{}-{tag}", entity_type.to_lowercase()),
    }
}

/// One entity type's own filter surface, as the model declares it.
struct FilterSurface {
    /// The `EntityType` a request lists.
    entity_type: &'static str,
    /// How many filter fields this type's own `*Filters` shape declares.
    declared: usize,
    /// How many of those fields declare a `WildCardValue` member.
    wild_card_fields: usize,
    /// The fields this request filters on, each naming what the matching entity holds: as
    /// many as the shape declares, up to [`DOCUMENTED_MAX_FIELDS`].
    at_bound: Vec<(&'static str, Value)>,
    /// The same request with one more field, for a shape declaring more than
    /// [`DOCUMENTED_MAX_FIELDS`] fields; `None` for a shape that cannot name that many.
    past_bound: Option<Vec<(&'static str, Value)>>,
    /// One wildcard field, naming a substring of the matching entity's attribute; `None`
    /// for a shape declaring no `WildCardValue` field at all.
    one_wild_card: Option<Vec<(&'static str, Value)>>,
    /// Two wildcard fields, for a shape declaring more than one; `None` otherwise.
    two_wild_cards: Option<Vec<(&'static str, Value)>>,
}

/// A `DateRange` filter spanning every instant the seeded entities carry.
fn spanning_range() -> Value {
    json!({"DateRange": {"AfterValue": "2026-01-01T00:00:00Z", "BeforeValue": "2026-12-31T23:59:59Z"}})
}

/// A `ValueList` filter naming exactly `value`.
fn value(value: &str) -> Value {
    json!({"ValueList": [value]})
}

/// A `WildCardValue` filter naming the substring `fragment`.
fn wild_card(fragment: &str) -> Value {
    json!({"WildCardValue": fragment})
}

/// The details the entity of `entity_type` tagged `tag` (`match` or `other`) carries: every
/// attribute that type's own filter fields select on, so a request naming every one of them
/// selects the `match` entity and leaves the `other` one out.
fn details(entity_type: &str, tag: &str) -> Value {
    match entity_type {
        "Offer" => json!({
            "Name": format!("offer {tag}"),
            "ProductId": format!("prod-offer-{tag}"),
            "ResaleAuthorizationId": format!("resale-offer-{tag}"),
            // `OfferSubsidiaryAuthorizationIdFilterValueList`'s member is
            // `^subauthz-[a-zA-Z0-9]{13}$`, which the id below satisfies.
            "SubsidiaryAuthorizationId": format!("subauthz-offer{tag}001"),
            "OfferSetId": format!("offerset-offer-{tag}"),
            "TargetAgreementId": format!("agreement-offer-{tag}"),
            "TargetAgreementIntent": "Renew",
            "CreatedBySource": "Seller",
            "State": "Released",
            "Targeting": ["BuyerAccounts"],
            "BuyerAccounts": ["111122223333"],
            "ReleaseDate": "2026-02-01T00:00:00Z",
            "AvailabilityEndDate": "2026-11-01T00:00:00Z",
        }),
        "PrincipalOffer" => json!({
            "Name": format!("principal {tag}"),
            "State": "Released",
            "TargetAgreementId": format!("agreement-principal-{tag}"),
            "TargetAgreementIntent": "Amend",
            "AcceptanceStrategy": "AutoAcceptance",
            "BuyerAccounts": ["111122223333"],
            "ReleaseDate": "2026-02-01T00:00:00Z",
            "AvailabilityEndDate": "2026-11-01T00:00:00Z",
        }),
        "OfferSet" => json!({
            "Name": format!("set {tag}"),
            "State": "Released",
            "AssociatedOfferIds": [format!("offer-{tag}")],
            "SolutionId": format!("solution-{tag}"),
            "ReleaseDate": "2026-02-01T00:00:00Z",
        }),
        "ResaleAuthorization" => json!({
            "Name": format!("resale {tag}"),
            "ProductId": format!("prod-resale-{tag}"),
            "ProductName": format!("resale product {tag}"),
            "ManufacturerLegalName": format!("manufacturer {tag}"),
            "ResellerLegalName": format!("reseller {tag}"),
            "ManufacturerAccountId": "111122223333",
            "ResellerAccountID": "444455556666",
            "Status": "Active",
            "CreatedDate": "2026-01-10T00:00:00Z",
            "AvailabilityEndDate": "2026-11-01T00:00:00Z",
        }),
        "ExpressPrivateOfferConfiguration" => json!({
            "ProductId": format!("prod-epoc-{tag}"),
            "State": "ACTIVE",
        }),
        "SubsidiaryAuthorization" => json!({
            "Name": format!("subsidiary {tag}"),
            "Status": "Active",
            "ResourceId": format!("prod-subauthz-{tag}"),
            "ResourceName": format!("authorized product {tag}"),
            "SubsidiaryAccountId": "111122223333",
            "CreatedDate": "2026-01-05T00:00:00Z",
        }),
        // Every product type's own filter shape declares the same four fields.
        _ => json!({
            "ProductTitle": format!("{entity_type} {tag}"),
            "Visibility": VISIBILITY,
        }),
    }
}

/// The filter surface of every type the model declares a `*Filters` shape for.
///
/// The field counts are the members of each shape
/// (`smithy_query(query="shape", shape="AmiProductFilters,ContainerProductFilters,
/// DataProductFilters,SaaSProductFilters,MachineLearningProductFilters,OfferFilters,
/// PrincipalOfferFilters,OfferSetFilters,ResaleAuthorizationFilters,
/// ExpressPrivateOfferConfigurationFilters,SubsidiaryAuthorizationFilters")`), and the
/// wildcard counts are how many of those members target a filter shape declaring
/// `WildCardValue` (`smithy_query(query="shape", shape="AmiProductTitleFilter")`).
fn filter_surfaces() -> Vec<FilterSurface> {
    let mut surfaces: Vec<FilterSurface> = Vec::new();

    // The five product types: `EntityId`, `LastModifiedDate`, `ProductTitle` (the one
    // wildcard field) and `Visibility`.
    for entity_type in [
        "AmiProduct",
        "ContainerProduct",
        "DataProduct",
        "MachineLearningProduct",
        "SaaSProduct",
    ] {
        surfaces.push(FilterSurface {
            entity_type,
            declared: 4,
            wild_card_fields: 1,
            at_bound: vec![
                ("EntityId", value(&match_id(entity_type))),
                ("LastModifiedDate", spanning_range()),
                (
                    "ProductTitle",
                    value(&format!("{entity_type} match")),
                ),
                ("Visibility", value(VISIBILITY)),
            ],
            past_bound: None,
            one_wild_card: Some(vec![("ProductTitle", wild_card("match"))]),
            two_wild_cards: None,
        });
    }

    surfaces.push(FilterSurface {
        entity_type: "Offer",
        declared: 15,
        wild_card_fields: 2,
        at_bound: vec![
            ("EntityId", value(&match_id("Offer"))),
            ("ProductId", value("prod-offer-match")),
            ("ResaleAuthorizationId", value("resale-offer-match")),
            ("SubsidiaryAuthorizationId", value("subauthz-offermatch001")),
            ("OfferSetId", value("offerset-offer-match")),
            ("TargetAgreementId", value("agreement-offer-match")),
            ("ReleaseDate", spanning_range()),
            ("AvailabilityEndDate", spanning_range()),
        ],
        past_bound: Some(vec![
            ("EntityId", value(&match_id("Offer"))),
            ("ProductId", value("prod-offer-match")),
            ("ResaleAuthorizationId", value("resale-offer-match")),
            ("SubsidiaryAuthorizationId", value("subauthz-offermatch001")),
            ("OfferSetId", value("offerset-offer-match")),
            ("TargetAgreementId", value("agreement-offer-match")),
            ("ReleaseDate", spanning_range()),
            ("AvailabilityEndDate", spanning_range()),
            ("LastModifiedDate", spanning_range()),
        ]),
        one_wild_card: Some(vec![("Name", wild_card("match"))]),
        two_wild_cards: Some(vec![
            ("Name", wild_card("match")),
            ("BuyerAccounts", wild_card("1111")),
        ]),
    });

    surfaces.push(FilterSurface {
        entity_type: "PrincipalOffer",
        declared: 10,
        wild_card_fields: 2,
        at_bound: vec![
            ("EntityId", value(&match_id("PrincipalOffer"))),
            ("Name", value("principal match")),
            ("State", value("Released")),
            ("TargetAgreementId", value("agreement-principal-match")),
            ("TargetAgreementIntent", value("Amend")),
            ("AcceptanceStrategy", value("AutoAcceptance")),
            ("ReleaseDate", spanning_range()),
            ("AvailabilityEndDate", spanning_range()),
        ],
        past_bound: Some(vec![
            ("EntityId", value(&match_id("PrincipalOffer"))),
            ("Name", value("principal match")),
            ("State", value("Released")),
            ("TargetAgreementId", value("agreement-principal-match")),
            ("TargetAgreementIntent", value("Amend")),
            ("AcceptanceStrategy", value("AutoAcceptance")),
            ("ReleaseDate", spanning_range()),
            ("AvailabilityEndDate", spanning_range()),
            ("LastModifiedDate", spanning_range()),
        ]),
        one_wild_card: Some(vec![("Name", wild_card("match"))]),
        two_wild_cards: Some(vec![
            ("Name", wild_card("match")),
            ("BuyerAccounts", wild_card("1111")),
        ]),
    });

    surfaces.push(FilterSurface {
        entity_type: "OfferSet",
        declared: 7,
        wild_card_fields: 0,
        at_bound: vec![
            ("EntityId", value(&match_id("OfferSet"))),
            ("Name", value("set match")),
            ("State", value("Released")),
            ("ReleaseDate", spanning_range()),
            ("AssociatedOfferIds", value("offer-match")),
            ("SolutionId", value("solution-match")),
            ("LastModifiedDate", spanning_range()),
        ],
        past_bound: None,
        one_wild_card: None,
        two_wild_cards: None,
    });

    surfaces.push(FilterSurface {
        entity_type: "ResaleAuthorization",
        declared: 16,
        wild_card_fields: 7,
        at_bound: vec![
            ("EntityId", value(&match_id("ResaleAuthorization"))),
            ("Name", value("resale match")),
            ("ProductId", value("prod-resale-match")),
            ("Status", value("Active")),
            ("ManufacturerAccountId", value("111122223333")),
            ("ResellerAccountID", value("444455556666")),
            ("CreatedDate", spanning_range()),
            ("AvailabilityEndDate", spanning_range()),
        ],
        past_bound: Some(vec![
            ("EntityId", value(&match_id("ResaleAuthorization"))),
            ("Name", value("resale match")),
            ("ProductId", value("prod-resale-match")),
            ("Status", value("Active")),
            ("ManufacturerAccountId", value("111122223333")),
            ("ResellerAccountID", value("444455556666")),
            ("CreatedDate", spanning_range()),
            ("AvailabilityEndDate", spanning_range()),
            ("LastModifiedDate", spanning_range()),
        ]),
        one_wild_card: Some(vec![("Name", wild_card("match"))]),
        two_wild_cards: Some(vec![
            ("Name", wild_card("match")),
            ("ProductName", wild_card("resale product")),
        ]),
    });

    surfaces.push(FilterSurface {
        entity_type: "ExpressPrivateOfferConfiguration",
        declared: 3,
        wild_card_fields: 0,
        at_bound: vec![
            (
                "EntityId",
                value(&match_id("ExpressPrivateOfferConfiguration")),
            ),
            ("ProductId", value("prod-epoc-match")),
            ("State", value("ACTIVE")),
        ],
        past_bound: None,
        one_wild_card: None,
        two_wild_cards: None,
    });

    surfaces.push(FilterSurface {
        entity_type: "SubsidiaryAuthorization",
        declared: 8,
        wild_card_fields: 2,
        at_bound: vec![
            ("EntityId", value(&match_id("SubsidiaryAuthorization"))),
            ("Status", value("Active")),
            ("ResourceId", value("prod-subauthz-match")),
            ("ResourceName", value("authorized product match")),
            ("Name", value("subsidiary match")),
            ("SubsidiaryAccountId", value("111122223333")),
            ("CreatedDate", spanning_range()),
            ("LastModifiedDate", spanning_range()),
        ],
        past_bound: None,
        one_wild_card: Some(vec![("Name", wild_card("match"))]),
        two_wild_cards: Some(vec![
            ("Name", wild_card("match")),
            ("ResourceName", wild_card("authorized")),
        ]),
    });

    surfaces
}

/// One emulator holding two entities of every type the model declares a `*Filters` shape
/// for: the one each row's filters name and one the same filters must leave out.
///
/// The records are seeded rather than created by a change set because the rule under test
/// is how many filter fields a READ admits, not how an entity comes to exist
/// (`change_set_lifecycle.rs` drives that path). Everything asserted after this point goes
/// through the router.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = service_state(&*engine).expect("the marketplace catalog store");
        let mut store = state.lock();
        for entity_type in SHAPED_ENTITY_TYPES {
            for (id, tag) in [
                (match_id(entity_type), "match"),
                (other_id(entity_type), "other"),
            ] {
                store.entities.insert(
                    id.clone(),
                    EntityRecord {
                        id: id.clone(),
                        entity_type: (*entity_type).to_string(),
                        entity_type_version: Some("1.0".to_string()),
                        arn: entity_arn(REGION, entity_type, &id),
                        revision: 1,
                        name: Some(format!("the {entity_type} {tag}")),
                        visibility: VISIBILITY.to_string(),
                        last_modified_date: LAST_MODIFIED.to_string(),
                        details: details(entity_type, tag),
                        tags: Vec::new(),
                    },
                );
            }
        }
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The wire error code (`__type`), or the empty string on a success.
    fn error_code(&self) -> &str {
        let raw = self.body["__type"].as_str().unwrap_or_default();
        raw.rsplit('#').next().unwrap_or(raw)
    }

    /// The fault this answer carries: `ValidationException$Message`.
    fn message(&self) -> String {
        self.body["Message"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The `EntityId`s this answer listed, in the order it listed them.
    fn listed_ids(&self) -> Vec<String> {
        self.body
            .pointer("/EntitySummaryList")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|summary| {
                summary["EntityId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect()
    }
}

/// The `EntityTypeFilters` union member of `entity_type`, carrying `fields`.
fn entity_type_filters(entity_type: &str, fields: &[(&str, Value)]) -> Value {
    let mut members = Map::new();
    for (member, filter) in fields {
        members.insert((*member).to_string(), filter.clone());
    }
    json!({ format!("{entity_type}Filters"): Value::Object(members) })
}

/// One `ListEntities` call over the router, filtering `entity_type` on `fields`.
async fn list_entities(
    router: &MultiServiceRouter,
    entity_type: &str,
    fields: &[(&str, Value)],
) -> Answer {
    let request = json!({
        "Catalog": CATALOG,
        "EntityType": entity_type,
        "EntityTypeFilters": entity_type_filters(entity_type, fields),
    });
    let http_request = ::http::Request::builder()
        .method("POST")
        .uri("/ListEntities")
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1)
        .header("content-type", "application/json")
        .body(Bytes::from(request.to_string()))
        .expect("the test request is well formed");

    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "ListEntities answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

/// Every type the model declares a `*Filters` shape for is covered by a row, so no type the
/// bounds are applied to goes unasserted.
#[test]
fn every_shaped_type_is_covered_by_a_row() {
    let covered: Vec<&str> = filter_surfaces()
        .iter()
        .map(|surface| surface.entity_type)
        .collect();
    for entity_type in SHAPED_ENTITY_TYPES {
        assert!(
            covered.contains(entity_type),
            "case {entity_type:?}: every type carrying a per-type filter shape must be \
             covered, got {covered:?}"
        );
    }
}

/// A request naming as many filter fields as its type's `*Filters` shape admits, up to the
/// documented maximum of eight, is served — and the page it serves is the entity those
/// fields name, read from persisted state.
#[tokio::test]
async fn filtering_up_to_the_documented_maximum_is_served_from_state() {
    let router = emulator();

    for surface in filter_surfaces() {
        let case = surface.entity_type;
        let wanted = surface.declared.min(DOCUMENTED_MAX_FIELDS);
        assert_eq!(
            surface.at_bound.len(),
            wanted,
            "case {case:?}: the row must filter on {wanted} fields — the fewer of the \
             {} the shape declares and the documented maximum — got {}",
            surface.declared,
            surface.at_bound.len()
        );

        let answer = list_entities(&router, case, &surface.at_bound).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: filtering on {wanted} fields must be served, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.listed_ids(),
            vec![match_id(case)],
            "case {case:?}: the page must carry the one entity those fields name, got {:?}",
            answer.body
        );
    }
}

/// One field past the documented maximum is refused, on every type whose `*Filters` shape
/// declares enough fields to go past it — and a shape declaring no more than the maximum
/// cannot reach the refusal at all, which is why the uniform bound refuses nothing the
/// shapes that state no count admit.
#[tokio::test]
async fn filtering_past_the_documented_maximum_is_refused() {
    let router = emulator();
    let mut refused = 0;

    for surface in filter_surfaces() {
        let case = surface.entity_type;
        let Some(past_bound) = surface.past_bound.as_ref() else {
            assert!(
                surface.declared <= DOCUMENTED_MAX_FIELDS,
                "case {case:?}: a shape declaring {} fields can name more than the \
                 documented maximum, so the row must carry a request past it",
                surface.declared
            );
            continue;
        };
        assert_eq!(
            past_bound.len(),
            DOCUMENTED_MAX_FIELDS + 1,
            "case {case:?}: the row past the bound must name one field more than the \
             documented maximum, got {}",
            past_bound.len()
        );

        let answer = list_entities(&router, case, past_bound).await;
        assert_eq!(
            answer.status, 422,
            "case {case:?}: naming {} fields must be refused with 422, got {} with {:?}",
            past_bound.len(),
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: must answer ValidationException, got {:?}",
            answer.body
        );
        let message = answer.message();
        assert!(
            message.contains("EntityTypeFilters")
                && message.contains(&DOCUMENTED_MAX_FIELDS.to_string())
                && message.contains(&past_bound.len().to_string()),
            "case {case:?}: the fault must name EntityTypeFilters, the maximum \
             {DOCUMENTED_MAX_FIELDS} and the {} fields asked for, got {message:?}",
            past_bound.len()
        );
        assert!(
            answer.listed_ids().is_empty(),
            "case {case:?}: a refused call serves no page, got {:?}",
            answer.body
        );
        refused += 1;
    }

    assert_eq!(
        refused, 3,
        "the three shapes declaring more than {DOCUMENTED_MAX_FIELDS} fields must each be \
         refused past it, got {refused}"
    );
}

/// One wildcard field is served and a second is refused, on every type whose `*Filters`
/// shape declares more than one `WildCardValue` field — and a shape declaring at most one
/// cannot reach that refusal, which is why the uniform bound refuses nothing the shapes
/// that state no wildcard clause admit.
#[tokio::test]
async fn one_wildcard_field_is_served_and_a_second_is_refused() {
    let router = emulator();

    for surface in filter_surfaces() {
        let case = surface.entity_type;
        match surface.one_wild_card.as_ref() {
            Some(one) => {
                assert_eq!(
                    one.len(),
                    DOCUMENTED_MAX_WILD_CARDS,
                    "case {case:?}: the accepted wildcard row must name the one wildcard \
                     field the documentation admits, got {}",
                    one.len()
                );
                let answer = list_entities(&router, case, one).await;
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: one wildcard field must be served, got {} with {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.listed_ids(),
                    vec![match_id(case)],
                    "case {case:?}: the page must carry the one entity the wildcard \
                     matches, got {:?}",
                    answer.body
                );
            }
            None => assert_eq!(
                surface.wild_card_fields, 0,
                "case {case:?}: a shape declaring {} wildcard fields must carry an \
                 accepted wildcard row",
                surface.wild_card_fields
            ),
        }

        let Some(two) = surface.two_wild_cards.as_ref() else {
            assert!(
                surface.wild_card_fields <= DOCUMENTED_MAX_WILD_CARDS,
                "case {case:?}: a shape declaring {} wildcard fields can name more than \
                 one, so the row must carry a request naming two",
                surface.wild_card_fields
            );
            continue;
        };
        assert_eq!(
            two.len(),
            DOCUMENTED_MAX_WILD_CARDS + 1,
            "case {case:?}: the refused wildcard row must name one wildcard field more \
             than the documentation admits, got {}",
            two.len()
        );

        let answer = list_entities(&router, case, two).await;
        assert_eq!(
            answer.status, 422,
            "case {case:?}: two wildcard fields must be refused with 422, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: must answer ValidationException, got {:?}",
            answer.body
        );
        let message = answer.message();
        assert!(
            message.contains("EntityTypeFilters") && message.contains("wildcard"),
            "case {case:?}: the fault must name EntityTypeFilters and the wildcard bound, \
             got {message:?}"
        );
        assert!(
            answer.listed_ids().is_empty(),
            "case {case:?}: a refused call serves no page, got {:?}",
            answer.body
        );
    }
}

/// The two types whose `*Filters` fields the model documents neither as unique nor in the
/// phrasings the product shapes use — `PrincipalOffer` ("… with list input") and
/// `SubsidiaryAuthorization` ("A list of names to filter by. … You can include up to 10
/// names in this list") — take a value named twice, as every field stating no uniqueness
/// does.
#[tokio::test]
async fn a_repeated_value_is_served_where_these_types_state_no_uniqueness() {
    let router = emulator();

    // (entity type, field, the value named twice, the entities it selects)
    let rows: Vec<(&str, &str, String, Vec<String>)> = vec![
        (
            "PrincipalOffer",
            "EntityId",
            match_id("PrincipalOffer"),
            vec![match_id("PrincipalOffer")],
        ),
        (
            "PrincipalOffer",
            "Name",
            "principal match".to_string(),
            vec![match_id("PrincipalOffer")],
        ),
        (
            // A value BOTH entities of the type carry, so the repetition is served
            // and still selects on the attribute.
            "PrincipalOffer",
            "State",
            "Released".to_string(),
            vec![match_id("PrincipalOffer"), other_id("PrincipalOffer")],
        ),
        (
            "SubsidiaryAuthorization",
            "EntityId",
            match_id("SubsidiaryAuthorization"),
            vec![match_id("SubsidiaryAuthorization")],
        ),
        (
            "SubsidiaryAuthorization",
            "Name",
            "subsidiary match".to_string(),
            vec![match_id("SubsidiaryAuthorization")],
        ),
        (
            "SubsidiaryAuthorization",
            "Status",
            "Active".to_string(),
            vec![
                match_id("SubsidiaryAuthorization"),
                other_id("SubsidiaryAuthorization"),
            ],
        ),
    ];

    for (entity_type, member, repeated, expected) in rows {
        let case = format!("{entity_type}.{member}");
        let fields: Vec<(&str, Value)> = vec![(
            member,
            json!({"ValueList": [repeated.clone(), repeated.clone()]}),
        )];
        let answer = list_entities(&router, entity_type, &fields).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a field the documentation states no uniqueness for must take \
             the repetition, got {} with {:?}",
            answer.status, answer.body
        );
        let mut listed = answer.listed_ids();
        listed.sort();
        let mut wanted = expected.clone();
        wanted.sort();
        assert_eq!(
            listed, wanted,
            "case {case:?}: the page must carry the entities the repeated value names, got \
             {:?}",
            answer.body
        );
    }
}
