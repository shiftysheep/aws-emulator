// SPDX-License-Identifier: CC0-1.0

//! The per-type surface every entity type this catalog serves is reported through, end to
//! end over HTTP.
//!
//! One rule is under test: the types this service serves, and the types it reports a
//! per-type summary for, are the sets the MODEL declares — no type the model names is
//! left out of either. So every type `ListEntitiesRequest$EntityType` documents as a
//! valid value, and every type the model declares per-type shapes for, is listed; a type
//! whose `EntitySummary` per-type summary member the model declares is reported through
//! that member and through no other, each of its members read from the details member of
//! that name; and a type the model declares no summary for is reported through the
//! members every entity carries alone.
//!
//! The table below is the model's own answer, spelled out here rather than read from the
//! crate's own censuses, so a census that undercounts the model cannot make this suite
//! pass by quoting itself.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_marketplacecatalog_awsmpseymour::state::{
    entity_arn, service_state, EntityRecord, ENTITY_TYPES, SHAPED_ENTITY_TYPES,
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

/// The `Visibility` every seeded entity carries: a value every `*VisibilityString` enum
/// of the model publishes, so one row's visibility is readable for every type.
const VISIBILITY: &str = "Limited";

/// One entity type and the per-type surface the model declares for it.
struct TypeSurface {
    /// The `EntityType` a request lists.
    entity_type: &'static str,
    /// The `EntitySummary` member that reports this type's own summary, or `None` for a
    /// type the model declares no per-type summary for.
    summary_member: Option<&'static str>,
    /// The member of that summary which names the entity itself, as the model spells it
    /// (`ProductTitle` for a product summary, `Name` for the others), or `None` for a
    /// summary that names the entity through neither.
    name_member: Option<&'static str>,
    /// The details this entity is seeded with.
    details: &'static str,
    /// The further members that summary reports beyond the entity's own name, each read
    /// from the details member of that name.
    further: &'static [&'static str],
}

/// Every entity type the model names, with the per-type summary member it declares for it
/// (`smithy_query(query="shape", shape="EntitySummary")` for the members, and
/// `smithy_query(query="shape", shape="AmiProductSummary,ContainerProductSummary,
/// DataProductSummary,SaaSProductSummary,MachineLearningProductSummary,OfferSummary,
/// PrincipalOfferSummary,OfferSetSummary,ResaleAuthorizationSummary,
/// ExpressPrivateOfferConfigurationSummary,SubsidiaryAuthorizationSummary")` for each
/// summary's own members).
///
/// The first eleven rows are the types the model declares a per-type summary, filter and
/// sort shape for; the rest are the types it names only in
/// `ListEntitiesRequest$EntityType`'s documented valid values, which carry no per-type
/// summary at all.
const TYPE_SURFACES: &[TypeSurface] = &[
    TypeSurface {
        entity_type: "AmiProduct",
        summary_member: Some("AmiProductSummary"),
        name_member: Some("ProductTitle"),
        details: r#"{"Visibility": "Limited"}"#,
        further: &["Visibility"],
    },
    TypeSurface {
        entity_type: "ContainerProduct",
        summary_member: Some("ContainerProductSummary"),
        name_member: Some("ProductTitle"),
        details: r#"{"Visibility": "Limited"}"#,
        further: &["Visibility"],
    },
    TypeSurface {
        entity_type: "DataProduct",
        summary_member: Some("DataProductSummary"),
        name_member: Some("ProductTitle"),
        details: r#"{"Visibility": "Limited"}"#,
        further: &["Visibility"],
    },
    TypeSurface {
        entity_type: "MachineLearningProduct",
        summary_member: Some("MachineLearningProductSummary"),
        name_member: Some("ProductTitle"),
        details: r#"{"Visibility": "Limited"}"#,
        further: &["Visibility"],
    },
    TypeSurface {
        entity_type: "SaaSProduct",
        summary_member: Some("SaaSProductSummary"),
        name_member: Some("ProductTitle"),
        details: r#"{"Visibility": "Limited"}"#,
        further: &["Visibility"],
    },
    TypeSurface {
        entity_type: "Offer",
        summary_member: Some("OfferSummary"),
        name_member: Some("Name"),
        details: r#"{
            "ProductId": "prod-1a2b3c",
            "State": "Released",
            "ReleaseDate": "2026-01-03T00:00:00Z",
            "BuyerAccounts": ["123456789012"],
            "Targeting": ["BuyerAccounts"]
        }"#,
        further: &[
            "ProductId",
            "State",
            "ReleaseDate",
            "BuyerAccounts",
            "Targeting",
        ],
    },
    TypeSurface {
        entity_type: "PrincipalOffer",
        summary_member: Some("PrincipalOfferSummary"),
        name_member: Some("Name"),
        details: r#"{
            "State": "Released",
            "TargetAgreementId": "agreement-1",
            "AcceptanceStrategy": "AutoAcceptance"
        }"#,
        further: &["State", "TargetAgreementId", "AcceptanceStrategy"],
    },
    TypeSurface {
        entity_type: "OfferSet",
        summary_member: Some("OfferSetSummary"),
        name_member: Some("Name"),
        details: r#"{
            "State": "Draft",
            "SolutionId": "solution-1",
            "AssociatedOfferIds": ["offer-1a2b3c"]
        }"#,
        further: &["State", "SolutionId", "AssociatedOfferIds"],
    },
    TypeSurface {
        entity_type: "ResaleAuthorization",
        summary_member: Some("ResaleAuthorizationSummary"),
        name_member: Some("Name"),
        details: r#"{
            "ProductId": "prod-4d5e6f",
            "Status": "Active",
            "ManufacturerAccountId": "123456789012",
            "CreatedDate": "2026-01-04T00:00:00Z"
        }"#,
        further: &[
            "ProductId",
            "Status",
            "ManufacturerAccountId",
            "CreatedDate",
        ],
    },
    TypeSurface {
        entity_type: "ExpressPrivateOfferConfiguration",
        summary_member: Some("ExpressPrivateOfferConfigurationSummary"),
        // `ExpressPrivateOfferConfigurationSummary` declares neither `Name` nor
        // `ProductTitle`, so this type's name is reported by the common member alone.
        name_member: None,
        details: r#"{"ProductId": "prod-7g8h9i", "State": "ACTIVE"}"#,
        further: &["ProductId", "State"],
    },
    TypeSurface {
        entity_type: "SubsidiaryAuthorization",
        summary_member: Some("SubsidiaryAuthorizationSummary"),
        name_member: Some("Name"),
        details: r#"{
            "Status": "Active",
            "ResourceId": "prod-9j8k7l",
            "ResourceName": "an authorized product",
            "SubsidiaryAccountId": "123456789012",
            "CreatedDate": "2026-01-05T00:00:00Z"
        }"#,
        further: &[
            "Status",
            "ResourceId",
            "ResourceName",
            "SubsidiaryAccountId",
            "CreatedDate",
        ],
    },
    TypeSurface {
        entity_type: "Audience",
        summary_member: None,
        name_member: None,
        details: "{}",
        further: &[],
    },
    TypeSurface {
        entity_type: "BrandingSettings",
        summary_member: None,
        name_member: None,
        details: "{}",
        further: &[],
    },
    TypeSurface {
        entity_type: "Experience",
        summary_member: None,
        name_member: None,
        details: "{}",
        further: &[],
    },
    TypeSurface {
        entity_type: "ProcurementPolicy",
        summary_member: None,
        name_member: None,
        details: "{}",
        further: &[],
    },
    TypeSurface {
        entity_type: "Seller",
        summary_member: None,
        name_member: None,
        details: "{}",
        further: &[],
    },
    TypeSurface {
        entity_type: "Solution",
        summary_member: None,
        name_member: None,
        details: "{}",
        further: &[],
    },
];

/// The `Name` the entity seeded for `entity_type` carries.
fn seeded_name(entity_type: &str) -> String {
    format!("the {entity_type} this suite seeded")
}

/// The `EntityId` the entity seeded for `entity_type` carries, in `ResourceId`'s form.
fn seeded_id(entity_type: &str) -> String {
    format!("ent-{entity_type}")
}

/// Every per-type summary member the model declares, which is the set a listed entity is
/// checked against: exactly its own is reported and every other is not.
fn every_summary_member() -> Vec<&'static str> {
    TYPE_SURFACES
        .iter()
        .filter_map(|surface| surface.summary_member)
        .collect()
}

/// One emulator whose store already holds one entity per row of [`TYPE_SURFACES`].
///
/// The records are seeded rather than created by a change set because the rule under test
/// is about the projection a READ reports, not about how an entity comes to exist
/// (`change_set_lifecycle.rs` drives that path). Everything asserted after this point
/// goes through the router.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    {
        let state = service_state(&*engine).expect("the marketplace catalog store");
        let mut store = state.lock();
        for surface in TYPE_SURFACES {
            let id = seeded_id(surface.entity_type);
            store.entities.insert(
                id.clone(),
                EntityRecord {
                    id: id.clone(),
                    entity_type: surface.entity_type.to_string(),
                    entity_type_version: Some("1.0".to_string()),
                    arn: entity_arn(REGION, surface.entity_type, &id),
                    revision: 1,
                    name: Some(seeded_name(surface.entity_type)),
                    visibility: VISIBILITY.to_string(),
                    last_modified_date: LAST_MODIFIED.to_string(),
                    details: details_of(surface),
                    tags: Vec::new(),
                },
            );
        }
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// The details of one row, as the JSON the seeded record holds.
fn details_of(surface: &TypeSurface) -> Value {
    serde_json::from_str(surface.details).unwrap_or_else(|error| {
        panic!(
            "case {:?}: the row's details must be JSON ({error})",
            surface.entity_type
        )
    })
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The array at `pointer`, or an empty one.
    fn list(&self, pointer: &str) -> Vec<Value> {
        self.body
            .pointer(pointer)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }
}

async fn list_entities(router: &MultiServiceRouter, request: Value) -> Answer {
    let payload = request.to_string();
    let http_request = ::http::Request::builder()
        .method("POST")
        .uri("/ListEntities")
        .header("host", "catalog.marketplace.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_EU_WEST_1)
        .header("content-type", "application/json")
        .body(Bytes::from(payload))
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

/// Every type the model names is listed, and the entity it holds of that type is reported
/// through the per-type summary the model declares for it — that one and no other — with
/// each member of that summary read from the details member of the same name.
#[tokio::test]
async fn every_modelled_type_is_served_through_its_own_per_type_summary() {
    let router = emulator();
    let members = every_summary_member();

    for surface in TYPE_SURFACES {
        let case = surface.entity_type;
        let answer = list_entities(
            &router,
            json!({"Catalog": CATALOG, "EntityType": case}),
        )
        .await;
        let served = answer.list("/EntitySummaryList");
        assert_eq!(
            (answer.status, served.len()),
            (200, 1),
            "case {case:?}: the one entity of the type must be served, got {} with {:?}",
            answer.status,
            answer.body
        );

        let summary = &served[0];
        assert_eq!(
            (
                summary["EntityType"].as_str().unwrap_or_default(),
                summary["EntityId"].as_str().unwrap_or_default(),
                summary["Name"].as_str().unwrap_or_default(),
                summary["Visibility"].as_str().unwrap_or_default(),
            ),
            (
                case,
                seeded_id(case).as_str(),
                seeded_name(case).as_str(),
                VISIBILITY,
            ),
            "case {case:?}: the members every entity carries must report the persisted \
             entity, got {summary:?}"
        );

        // Exactly the per-type summary member the model declares for this type is
        // reported, and no member belonging to another type is.
        for member in &members {
            let present = summary.get(*member).is_some_and(|value| !value.is_null());
            assert_eq!(
                present,
                surface.summary_member == Some(*member),
                "case {case:?}: {member} must be reported only for the type the model \
                 declares it for, got {summary:?}"
            );
        }

        let Some(member) = surface.summary_member else {
            continue;
        };
        let reported = &summary[member];
        if let Some(name_member) = surface.name_member {
            assert_eq!(
                reported[name_member].as_str().unwrap_or_default(),
                seeded_name(case),
                "case {case:?}: {member}${name_member} must name the persisted entity, \
                 got {reported:?}"
            );
        }
        let details = details_of(surface);
        for further in surface.further {
            assert_eq!(
                reported.get(*further),
                details.get(*further),
                "case {case:?}: {member}${further} must report the details member of \
                 that name ({:?}), got {reported:?}",
                details.get(*further)
            );
        }
    }
}

/// The censuses this service judges an `EntityType` and its per-type surface against name
/// every type the model names, and nothing else: the types it serves are the union of the
/// two places the model names them, and the types with a per-type summary are the ones the
/// model declares one for.
#[test]
fn the_censuses_name_every_type_the_model_names() {
    let mut modelled: Vec<&str> = TYPE_SURFACES
        .iter()
        .map(|surface| surface.entity_type)
        .collect();
    modelled.sort_unstable();
    let mut served: Vec<&str> = ENTITY_TYPES.to_vec();
    served.sort_unstable();
    assert_eq!(
        served, modelled,
        "the types this catalog serves must be every type the model names, got {served:?}"
    );

    let mut modelled_shaped: Vec<&str> = TYPE_SURFACES
        .iter()
        .filter(|surface| surface.summary_member.is_some())
        .map(|surface| surface.entity_type)
        .collect();
    modelled_shaped.sort_unstable();
    let mut shaped: Vec<&str> = SHAPED_ENTITY_TYPES.to_vec();
    shaped.sort_unstable();
    assert_eq!(
        shaped, modelled_shaped,
        "the types with per-type shapes must be every type the model declares one for, \
         got {shaped:?}"
    );

    // And the per-type surface is a surface of the catalog: every type that has one is a
    // type the catalog serves.
    for shaped_type in SHAPED_ENTITY_TYPES {
        assert!(
            ENTITY_TYPES.contains(shaped_type),
            "case {shaped_type:?}: a type with per-type shapes must be a type this \
             catalog serves, got {ENTITY_TYPES:?}"
        );
    }
}
