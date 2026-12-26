// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the RESTRICTED ("governed") glossary terms an asset carries.
//!
//! Every case drives the service the way a client does — a real `restJson1` request through
//! the router, with only the response body as evidence — and reuses the `Emulator` harness
//! from [`crate::harness`], so nothing here reaches into `crate::state` and a handler
//! answering from a hardcoded value would fail.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. `AssociateGovernedTerms` associates the terms a request names with the ASSET it
//!    addresses and persists them, so `GetAsset` reports exactly the terms associated, in
//!    the order they were first associated; the call is a UNION, so a term already carried
//!    is not carried twice and a repeat of a call changes nothing.
//! 2. A term that is not a governed term is refused and NOTHING is associated: a term whose
//!    glossary carries no `ASSET_GOVERNED_TERMS` usage restriction is outside the vocabulary
//!    these calls govern, so it is DENIED (`AccessDeniedException`, 403) with the
//!    designation-policy refusal rather than reported as bad input; a term that is not
//!    `ENABLED` is bad input; an id no term of the domain is stored under — and an asset or
//!    domain this store does not serve — are a miss or a domain-scope denial.
//! 3. The terms an asset carries reach its CATALOG RECORD: `GetListing` reports each of
//!    them with the name and short description the domain's stored term holds.
//! 4. An asset carries at most the number of governed terms every report of the member can
//!    carry (`crate::state::MAX_GOVERNED_TERMS_PER_ASSET`, the modelled 0..20); the request
//!    that would cross it is refused as bad input.
//! 5. `DisassociateGovernedTerms` takes the terms a request names back off the asset and
//!    persists what is left, so `GetAsset` reports exactly the terms still carried, in the
//!    order they were first associated; the call is a SET DIFFERENCE, so naming a term the
//!    asset does not carry takes nothing away and repeating a call changes nothing.

use crate::harness::Emulator;
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    designation_policy_denied_message, governed_term_not_enabled_message,
    GLOSSARY_TERM_STATUS_DISABLED, GLOSSARY_TERM_STATUS_ENABLED,
    GLOSSARY_USAGE_RESTRICTION_ASSET_GOVERNED_TERMS, MAX_GOVERNED_TERMS_PER_ASSET,
};

/// The only member of `GovernedEntityType` (smithy_query shape="GovernedEntityType":
/// ASSET) — the entity kind a governed term is associated with, carried in the path.
const GOVERNED_ENTITY_TYPE: &str = "ASSET";

/// An asset type the SERVICE defines, which every domain is born holding, so an asset can
/// be created without registering a type first.
const ASSET_TYPE: &str = "amazon.datazone.RelationalTable";

/// Create one glossary and answer its id. A RESTRICTED glossary is one carrying the
/// `ASSET_GOVERNED_TERMS` usage restriction, which is what makes its terms governed terms.
async fn glossary(dz: &Emulator, domain: &str, project: &str, name: &str, restricted: bool) -> String {
    let mut body = json!({ "name": name, "owningProjectIdentifier": project });
    if restricted {
        body["usageRestrictions"] = json!([GLOSSARY_USAGE_RESTRICTION_ASSET_GOVERNED_TERMS]);
    }
    let created = dz
        .call("POST", &format!("/v2/domains/{domain}/glossaries"), Some(body))
        .await;
    assert_eq!(
        created.status, 201,
        "creating glossary {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Create one glossary term under `glossary_id` and answer its id.
async fn term(
    dz: &Emulator,
    domain: &str,
    glossary_id: &str,
    name: &str,
    short_description: Option<&str>,
    status: &str,
) -> String {
    let mut body = json!({
        "glossaryIdentifier": glossary_id,
        "name": name,
        "status": status,
    });
    if let Some(description) = short_description {
        body["shortDescription"] = json!(description);
    }
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/glossary-terms"),
            Some(body),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating term {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Create one asset owned by `project` and answer its id.
async fn asset(dz: &Emulator, domain: &str, project: &str, name: &str) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{domain}/assets"),
            Some(json!({
                "name": name,
                "typeIdentifier": ASSET_TYPE,
                "owningProjectIdentifier": project,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "creating asset {name:?}: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Send one `AssociateGovernedTerms` for `entity`, naming `terms`.
async fn associate(
    dz: &Emulator,
    domain: &str,
    entity_type: &str,
    entity: &str,
    terms: &[String],
) -> crate::harness::Answer {
    dz.call(
        "PATCH",
        &format!("/v2/domains/{domain}/entities/{entity_type}/{entity}/associate-governed-terms"),
        Some(json!({ "governedGlossaryTerms": terms })),
    )
    .await
}

/// Send one `DisassociateGovernedTerms` for `entity`, naming `terms`.
async fn disassociate(
    dz: &Emulator,
    domain: &str,
    entity_type: &str,
    entity: &str,
    terms: &[String],
) -> crate::harness::Answer {
    dz.call(
        "PATCH",
        &format!(
            "/v2/domains/{domain}/entities/{entity_type}/{entity}/disassociate-governed-terms"
        ),
        Some(json!({ "governedGlossaryTerms": terms })),
    )
    .await
}

/// The `governedGlossaryTerms` a report of an ASSET carries: the term ids, in the order
/// reported, or an empty vector when the member is absent.
fn reported_terms(body: &Value) -> Vec<String> {
    body.get("governedGlossaryTerms")
        .and_then(Value::as_array)
        .map(|terms| {
            terms
                .iter()
                .map(|term| term.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// The `governedGlossaryTerms` a report of an asset's CATALOG RECORD carries: each term's
/// name and short description, in the order reported.
fn listing_terms(body: &Value) -> Vec<(String, Option<String>)> {
    body.get("item")
        .and_then(|item| item.get("assetListing"))
        .and_then(|listing| listing.get("governedGlossaryTerms"))
        .and_then(Value::as_array)
        .map(|terms| {
            terms
                .iter()
                .map(|term| {
                    (
                        term.get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        term.get("shortDescription")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Read one asset back the way a client does.
async fn get_asset(dz: &Emulator, domain: &str, asset_id: &str) -> crate::harness::Answer {
    dz.call("GET", &format!("/v2/domains/{domain}/assets/{asset_id}"), None)
        .await
}

/// One association case: the calls made against one asset, and the term ids the asset must
/// then report.
struct AssociateCase {
    label: &'static str,
    /// Each call's `governedGlossaryTerms`, as INDEXES into the restricted terms the
    /// fixture created, so a row says what it associates rather than carrying minted ids.
    calls: Vec<Vec<usize>>,
    /// The indexes the asset must then report, in order.
    expect: Vec<usize>,
}

/// The cases span what the rule generalises over: how many terms one call names (the
/// modelled `governedGlossaryTerms` is 1..5), how many calls are made, whether successive
/// calls overlap or repeat, and which restricted glossary the terms come from.
fn associate_cases() -> Vec<AssociateCase> {
    vec![
        AssociateCase {
            label: "one term in one call",
            calls: vec![vec![0]],
            expect: vec![0],
        },
        AssociateCase {
            label: "five terms in one call, the modelled maximum per call",
            calls: vec![vec![0, 1, 2, 3, 4]],
            expect: vec![0, 1, 2, 3, 4],
        },
        AssociateCase {
            label: "two calls whose terms do not overlap",
            calls: vec![vec![2, 1], vec![4]],
            expect: vec![2, 1, 4],
        },
        AssociateCase {
            label: "two calls whose terms overlap",
            calls: vec![vec![0, 3], vec![3, 5]],
            expect: vec![0, 3, 5],
        },
        AssociateCase {
            label: "the same call repeated",
            calls: vec![vec![1, 2], vec![1, 2]],
            expect: vec![1, 2],
        },
        AssociateCase {
            label: "terms of a second restricted glossary",
            calls: vec![vec![6, 7]],
            expect: vec![6, 7],
        },
        AssociateCase {
            label: "terms of two restricted glossaries in one call",
            calls: vec![vec![5, 6, 0]],
            expect: vec![5, 6, 0],
        },
    ]
}

/// The fixture every case drives: a settled domain with a project, two RESTRICTED
/// glossaries and one that is not restricted, plus the terms under them.
struct Fixture {
    domain: String,
    project: String,
    /// Enabled terms of a restricted glossary: indexes 0..6 under the first glossary,
    /// 6..8 under the second.
    restricted_terms: Vec<String>,
    /// The short description each restricted term was created with, by the same index.
    descriptions: Vec<Option<String>>,
    /// An enabled term of a glossary that carries no usage restriction.
    unrestricted_term: String,
    /// A DISABLED term of a restricted glossary.
    disabled_term: String,
}

impl Fixture {
    async fn build(dz: &Emulator, domain_name: &str) -> Self {
        let domain = dz.available_domain(domain_name).await;
        let project = dz.project(&domain, "governed terms owner").await;
        let first = glossary(dz, &domain, &project, "restricted glossary", true).await;
        let second = glossary(dz, &domain, &project, "second restricted glossary", true).await;
        let plain = glossary(dz, &domain, &project, "plain glossary", false).await;

        let mut restricted_terms = Vec::new();
        let mut descriptions = Vec::new();
        for index in 0..8usize {
            let glossary_id = if index < 6 { &first } else { &second };
            // Every other term carries a short description, so the listing projection is
            // asserted both with one and without.
            let description = (index % 2 == 0).then(|| format!("restricted term {index}"));
            restricted_terms.push(
                term(
                    dz,
                    &domain,
                    glossary_id,
                    &format!("governed-{index}"),
                    description.as_deref(),
                    GLOSSARY_TERM_STATUS_ENABLED,
                )
                .await,
            );
            descriptions.push(description);
        }
        let unrestricted_term = term(
            dz,
            &domain,
            &plain,
            "ordinary term",
            Some("not a governed term"),
            GLOSSARY_TERM_STATUS_ENABLED,
        )
        .await;
        let disabled_term = term(
            dz,
            &domain,
            &first,
            "retired governed term",
            None,
            GLOSSARY_TERM_STATUS_DISABLED,
        )
        .await;
        Self {
            domain,
            project,
            restricted_terms,
            descriptions,
            unrestricted_term,
            disabled_term,
        }
    }

    /// The minted ids of the restricted terms at `indexes`.
    fn ids(&self, indexes: &[usize]) -> Vec<String> {
        indexes
            .iter()
            .map(|index| self.restricted_terms[*index].clone())
            .collect()
    }
}

#[tokio::test]
async fn associated_governed_terms_are_persisted_and_reported_by_get_asset() {
    let dz = Emulator::new();
    let fixture = Fixture::build(&dz, "governed-terms-domain").await;

    for case in associate_cases() {
        let asset_id = asset(&dz, &fixture.domain, &fixture.project, case.label).await;
        // Rule 1: before any association the asset carries nothing at all, so the member
        // is not reported.
        let before = get_asset(&dz, &fixture.domain, &asset_id).await;
        assert!(
            before.body.get("governedGlossaryTerms").is_none(),
            "case {:?}: an asset nothing was associated with reports no governedGlossaryTerms, \
             got {:?}",
            case.label,
            before.body.get("governedGlossaryTerms")
        );

        for (round, call) in case.calls.iter().enumerate() {
            let answer = associate(
                &dz,
                &fixture.domain,
                GOVERNED_ENTITY_TYPE,
                &asset_id,
                &fixture.ids(call),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {:?}: call {round}: expected 200, got {} {:?}",
                case.label, answer.status, answer.body
            );
        }

        let read = get_asset(&dz, &fixture.domain, &asset_id).await;
        assert_eq!(
            reported_terms(&read.body),
            fixture.ids(&case.expect),
            "case {:?}: expected the associated terms in association order, got {:?}",
            case.label,
            read.body.get("governedGlossaryTerms")
        );
        // The asset's OWN `glossaryTerms` are a different member, set by the create: an
        // association never writes there.
        assert!(
            read.body.get("glossaryTerms").is_none(),
            "case {:?}: associating a governed term must not attach a glossary term, got {:?}",
            case.label,
            read.body.get("glossaryTerms")
        );
    }
}

/// One refusal case: a request that must be refused, and how.
struct RefusalCase {
    label: &'static str,
    /// The domain the request addresses, or `None` for the fixture's own domain.
    domain: Option<&'static str>,
    /// The asset the request addresses, or `None` for the fixture's own asset.
    entity: Option<&'static str>,
    entity_type: &'static str,
    /// The term ids the request names.
    terms: Vec<String>,
    expect_status: u16,
    expect_error: &'static str,
    /// The message the refusal must carry, where this service words one for the case.
    expect_message: Option<String>,
}

#[tokio::test]
async fn a_term_that_is_not_a_governed_term_is_refused_and_nothing_is_associated() {
    let dz = Emulator::new();
    let fixture = Fixture::build(&dz, "governed-refusal-domain").await;
    let asset_id = asset(&dz, &fixture.domain, &fixture.project, "refusal asset").await;
    // One term IS associated first, so every refusal below is asserted to leave the
    // asset's stored terms exactly as they were rather than merely empty.
    let held = fixture.ids(&[0]);
    let accepted = associate(
        &dz,
        &fixture.domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        &held,
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "the fixture's own association: expected 200, got {} {:?}",
        accepted.status, accepted.body
    );

    let cases = vec![
        RefusalCase {
            label: "a term that is not ENABLED",
            domain: None,
            entity: None,
            entity_type: GOVERNED_ENTITY_TYPE,
            terms: vec![fixture.disabled_term.clone()],
            expect_status: 400,
            expect_error: "ValidationException",
            expect_message: Some(governed_term_not_enabled_message(&fixture.disabled_term)),
        },
        RefusalCase {
            label: "a term of a glossary with no usage restriction",
            domain: None,
            entity: None,
            entity_type: GOVERNED_ENTITY_TYPE,
            terms: vec![fixture.unrestricted_term.clone()],
            // Outside the vocabulary these calls govern, which is what the caller's
            // designation policy grants: a DENIAL, not bad input.
            expect_status: 403,
            expect_error: "AccessDeniedException",
            expect_message: Some(designation_policy_denied_message("AssociateGovernedTerms")),
        },
        RefusalCase {
            label: "one associable term beside one that is not",
            domain: None,
            entity: None,
            entity_type: GOVERNED_ENTITY_TYPE,
            terms: vec![
                fixture.restricted_terms[1].clone(),
                fixture.unrestricted_term.clone(),
            ],
            expect_status: 403,
            expect_error: "AccessDeniedException",
            expect_message: Some(designation_policy_denied_message("AssociateGovernedTerms")),
        },
        RefusalCase {
            label: "an id no term of the domain is stored under",
            domain: None,
            entity: None,
            entity_type: GOVERNED_ENTITY_TYPE,
            // Well-formed for `GlossaryTermId` (^[a-zA-Z0-9_-]{1,36}$), so the request
            // reaches the handler and is answered from the store.
            terms: vec!["absent-governed-term-00000001".to_string()],
            expect_status: 404,
            expect_error: "ResourceNotFoundException",
            expect_message: None,
        },
        RefusalCase {
            label: "an asset the domain does not hold",
            domain: None,
            entity: Some("absent-asset-000000000000001"),
            entity_type: GOVERNED_ENTITY_TYPE,
            terms: fixture.ids(&[2]),
            expect_status: 404,
            expect_error: "ResourceNotFoundException",
            expect_message: None,
        },
        RefusalCase {
            label: "a domain this store serves none of",
            // Well-formed for `DomainId` (^dzd[-_][a-zA-Z0-9_-]{1,36}$).
            domain: Some("dzd_absentgoverneddomain01"),
            entity: None,
            entity_type: GOVERNED_ENTITY_TYPE,
            terms: fixture.ids(&[2]),
            // A DataZone permission is held ON a domain, so a caller holds none on an
            // identifier this store serves no domain for.
            expect_status: 403,
            expect_error: "AccessDeniedException",
            expect_message: None,
        },
    ];

    for case in cases {
        let answer = associate(
            &dz,
            case.domain.unwrap_or(&fixture.domain),
            case.entity_type,
            case.entity.unwrap_or(&asset_id),
            &case.terms,
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (case.expect_status, case.expect_error),
            "case {:?}: expected {} {}, got {} {:?}",
            case.label,
            case.expect_status,
            case.expect_error,
            answer.status,
            answer.body
        );
        if let Some(expected) = case.expect_message.as_deref() {
            assert_eq!(
                answer.s("message"),
                expected,
                "case {:?}: unexpected message, got {:?}",
                case.label,
                answer.body
            );
        }
        let read = get_asset(&dz, &fixture.domain, &asset_id).await;
        assert_eq!(
            reported_terms(&read.body),
            held,
            "case {:?}: a refused association must leave the asset's terms as they were, \
             got {:?}",
            case.label,
            read.body.get("governedGlossaryTerms")
        );
    }
}

#[tokio::test]
async fn governed_terms_reach_the_published_catalog_record_of_the_asset() {
    let dz = Emulator::new();
    let fixture = Fixture::build(&dz, "governed-listing-domain").await;

    // The rule holds whichever order the two calls are made in: a governed term is
    // associated with the ASSET, so the catalog's record of that asset reports the terms it
    // carries when the record is read.
    for (label, associate_first) in [
        ("associated before the asset is published", true),
        ("associated after the asset is published", false),
    ] {
        let asset_id = asset(&dz, &fixture.domain, &fixture.project, label).await;
        let terms = fixture.ids(&[0, 1]);

        if associate_first {
            let answer = associate(
                &dz,
                &fixture.domain,
                GOVERNED_ENTITY_TYPE,
                &asset_id,
                &terms,
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {label:?}: associating: expected 200, got {} {:?}",
                answer.status, answer.body
            );
        }
        let published = dz
            .call(
                "POST",
                &format!("/v2/domains/{}/listings/change-set", fixture.domain),
                Some(json!({
                    "entityIdentifier": asset_id,
                    "entityType": GOVERNED_ENTITY_TYPE,
                    "action": "PUBLISH",
                })),
            )
            .await;
        assert_eq!(
            published.status, 200,
            "case {label:?}: publishing: expected 200, got {} {:?}",
            published.status, published.body
        );
        let listing_id = published.s("listingId");
        if !associate_first {
            let answer = associate(
                &dz,
                &fixture.domain,
                GOVERNED_ENTITY_TYPE,
                &asset_id,
                &terms,
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {label:?}: associating: expected 200, got {} {:?}",
                answer.status, answer.body
            );
        }

        // Wait for the CONDITION the clock owes — the publish landing — never for a fixed
        // time.
        let listing = dz
            .await_listing_status(&fixture.domain, &listing_id, "ACTIVE")
            .await;
        let expected: Vec<(String, Option<String>)> = [0usize, 1]
            .iter()
            .map(|index| {
                (
                    format!("governed-{index}"),
                    fixture.descriptions[*index].clone(),
                )
            })
            .collect();
        assert_eq!(
            listing_terms(&listing.body),
            expected,
            "case {label:?}: the listing reports each governed term's name and short \
             description, got {:?}",
            listing.body.get("item")
        );
    }
}

#[tokio::test]
async fn an_asset_carries_at_most_the_number_of_governed_terms_a_report_can_hold() {
    let dz = Emulator::new();
    let domain = dz.available_domain("governed-bound-domain").await;
    let project = dz.project(&domain, "governed bound owner").await;
    let restricted = glossary(&dz, &domain, &project, "bounded restricted glossary", true).await;
    // One more term than an asset can carry, so the request that crosses the bound is a
    // request this store could otherwise serve.
    let mut terms = Vec::new();
    for index in 0..=MAX_GOVERNED_TERMS_PER_ASSET {
        terms.push(
            term(
                &dz,
                &domain,
                &restricted,
                &format!("bound-term-{index}"),
                None,
                GLOSSARY_TERM_STATUS_ENABLED,
            )
            .await,
        );
    }
    let asset_id = asset(&dz, &domain, &project, "bounded asset").await;

    // `governedGlossaryTerms` is 1..5 per call, so the bound is reached by repeating the
    // call rather than by one oversized request.
    let at_the_bound = &terms[..MAX_GOVERNED_TERMS_PER_ASSET];
    for (round, chunk) in at_the_bound.chunks(5).enumerate() {
        let answer = associate(&dz, &domain, GOVERNED_ENTITY_TYPE, &asset_id, chunk).await;
        assert_eq!(
            answer.status, 200,
            "call {round}: a call up to the bound is served: expected 200, got {} {:?}",
            answer.status, answer.body
        );
    }
    let full = get_asset(&dz, &domain, &asset_id).await;
    assert_eq!(
        reported_terms(&full.body),
        at_the_bound.to_vec(),
        "at the bound: expected every associated term reported, got {:?}",
        full.body.get("governedGlossaryTerms")
    );

    // One past it: refused as bad input, and the asset keeps exactly the terms it had.
    let past = associate(
        &dz,
        &domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        &terms[MAX_GOVERNED_TERMS_PER_ASSET..],
    )
    .await;
    assert_eq!(
        (past.status, past.error_code.as_str()),
        (400, "ValidationException"),
        "past the bound: expected 400 ValidationException, got {} {:?}",
        past.status,
        past.body
    );
    let after = get_asset(&dz, &domain, &asset_id).await;
    assert_eq!(
        reported_terms(&after.body),
        at_the_bound.to_vec(),
        "past the bound: a refused association changes nothing, got {:?}",
        after.body.get("governedGlossaryTerms")
    );
    // A term the asset already carries is not a term past the bound: the union does not
    // grow, so the call is served.
    let repeat = associate(
        &dz,
        &domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        &at_the_bound[..5],
    )
    .await;
    assert_eq!(
        repeat.status, 200,
        "at the bound: re-associating a term already carried is served, got {} {:?}",
        repeat.status, repeat.body
    );
}

/// One governed-term call naming a term OUTSIDE the restricted vocabulary these calls
/// govern: which of the two operations it drives and what it names.
struct DeniedCase {
    label: &'static str,
    /// The operation the call invokes, which is also the one substitution the denial's
    /// message takes.
    operation: &'static str,
    /// The asset the request addresses, or `None` for this case's own asset.
    entity: Option<&'static str>,
    /// The term ids the request names.
    terms: Vec<String>,
}

#[tokio::test]
async fn a_term_outside_the_restricted_vocabulary_is_denied_rather_than_refused_as_bad_input() {
    let dz = Emulator::new();
    let domain = dz.available_domain("governed-designation-domain").await;
    let project = dz.project(&domain, "governed designation owner").await;
    let restricted = glossary(&dz, &domain, &project, "restricted glossary", true).await;
    // Two glossaries that are NOT restricted, owned by two different projects, so the rule is
    // asserted on more than one unrestricted glossary rather than on one fixture glossary.
    let plain = glossary(&dz, &domain, &project, "plain glossary", false).await;
    let other_project = dz.project(&domain, "second glossary owner").await;
    let other_plain = glossary(
        &dz,
        &domain,
        &other_project,
        "second plain glossary",
        false,
    )
    .await;

    let governed_term = term(
        &dz,
        &domain,
        &restricted,
        "governed term",
        None,
        GLOSSARY_TERM_STATUS_ENABLED,
    )
    .await;
    let plain_term = term(
        &dz,
        &domain,
        &plain,
        "ordinary term",
        None,
        GLOSSARY_TERM_STATUS_ENABLED,
    )
    .await;
    let disabled_plain_term = term(
        &dz,
        &domain,
        &plain,
        "retired ordinary term",
        None,
        GLOSSARY_TERM_STATUS_DISABLED,
    )
    .await;
    let unrestricted_list_term = term(
        &dz,
        &domain,
        &other_plain,
        "term of the second plain glossary",
        None,
        GLOSSARY_TERM_STATUS_ENABLED,
    )
    .await;

    // The cases span what a request can name beside a term outside the vocabulary: one such
    // term alone, one beside a governed term, several of them, a term of each unrestricted
    // glossary, a term that is additionally not ENABLED — so the denial does not depend on the
    // term's own state — and both operations the rule covers.
    let cases = vec![
        DeniedCase {
            label: "one term of a glossary carrying no usage restriction",
            operation: "AssociateGovernedTerms",
            entity: None,
            terms: vec![plain_term.clone()],
        },
        DeniedCase {
            label: "a governed term named before one that is not",
            operation: "AssociateGovernedTerms",
            entity: None,
            terms: vec![governed_term.clone(), plain_term.clone()],
        },
        DeniedCase {
            label: "a term that is not governed named before one that is",
            operation: "AssociateGovernedTerms",
            entity: None,
            terms: vec![plain_term.clone(), governed_term.clone()],
        },
        DeniedCase {
            label: "a term of the second unrestricted glossary",
            operation: "AssociateGovernedTerms",
            entity: None,
            terms: vec![unrestricted_list_term.clone()],
        },
        DeniedCase {
            label: "a term that is outside the vocabulary and not ENABLED either",
            operation: "AssociateGovernedTerms",
            entity: None,
            terms: vec![disabled_plain_term.clone()],
        },
        DeniedCase {
            label: "three terms, none of them governed",
            operation: "AssociateGovernedTerms",
            entity: None,
            terms: vec![
                plain_term.clone(),
                disabled_plain_term.clone(),
                unrestricted_list_term.clone(),
            ],
        },
        DeniedCase {
            label: "taking a term outside the vocabulary back off the asset",
            operation: "DisassociateGovernedTerms",
            entity: None,
            terms: vec![plain_term.clone()],
        },
        DeniedCase {
            label: "taking a governed term and one outside the vocabulary off together",
            operation: "DisassociateGovernedTerms",
            entity: None,
            terms: vec![governed_term.clone(), unrestricted_list_term.clone()],
        },
    ];

    for case in &cases {
        // A fresh asset per row, carrying the one governed term, so a row that is denied is
        // asserted to leave the asset's terms exactly as they were.
        let asset_id = asset(&dz, &domain, &project, case.label).await;
        let held = vec![governed_term.clone()];
        let accepted = associate(&dz, &domain, GOVERNED_ENTITY_TYPE, &asset_id, &held).await;
        assert_eq!(
            accepted.status, 200,
            "case {:?}: the row's own association of a governed term: expected 200, got {} {:?}",
            case.label, accepted.status, accepted.body
        );

        let answer = if case.operation == "AssociateGovernedTerms" {
            associate(
                &dz,
                &domain,
                GOVERNED_ENTITY_TYPE,
                case.entity.unwrap_or(&asset_id),
                &case.terms,
            )
            .await
        } else {
            disassociate(
                &dz,
                &domain,
                GOVERNED_ENTITY_TYPE,
                case.entity.unwrap_or(&asset_id),
                &case.terms,
            )
            .await
        };
        assert_eq!(
            (answer.status, answer.error_code.as_str()),
            (403, "AccessDeniedException"),
            "case {:?} ({}): expected 403 AccessDeniedException, got {} {:?}",
            case.label,
            case.operation,
            answer.status,
            answer.body
        );
        assert_eq!(
            answer.s("message"),
            designation_policy_denied_message(case.operation),
            "case {:?} ({}): unexpected message, got {:?}",
            case.label,
            case.operation,
            answer.body
        );
        let read = get_asset(&dz, &domain, &asset_id).await;
        assert_eq!(
            reported_terms(&read.body),
            held,
            "case {:?} ({}): a denied call changes nothing, got {:?}",
            case.label,
            case.operation,
            read.body.get("governedGlossaryTerms")
        );
    }

    // The very same calls, naming a term that IS inside the vocabulary, are served: the
    // denials above are about which vocabulary the call names, not about the caller, the
    // asset or the operation.
    let asset_id = asset(&dz, &domain, &project, "served asset").await;
    let served = associate(
        &dz,
        &domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        std::slice::from_ref(&governed_term),
    )
    .await;
    assert_eq!(
        served.status, 200,
        "a governed term: expected 200, got {} {:?}",
        served.status, served.body
    );
    let read = get_asset(&dz, &domain, &asset_id).await;
    assert_eq!(
        reported_terms(&read.body),
        vec![governed_term.clone()],
        "a governed term: expected it reported back, got {:?}",
        read.body.get("governedGlossaryTerms")
    );
    let taken_back = disassociate(
        &dz,
        &domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        std::slice::from_ref(&governed_term),
    )
    .await;
    assert_eq!(
        taken_back.status, 200,
        "a governed term: expected 200 for the disassociation, got {} {:?}",
        taken_back.status, taken_back.body
    );
    let emptied = get_asset(&dz, &domain, &asset_id).await;
    assert!(
        emptied.body.get("governedGlossaryTerms").is_none(),
        "a governed term: expected it taken back off, got {:?}",
        emptied.body.get("governedGlossaryTerms")
    );
}

/// One disassociation case: the terms taken off an asset that carries every term the fixture
/// associated, and the terms it must then report.
struct DisassociateCase {
    label: &'static str,
    /// Each call's `governedGlossaryTerms`, as INDEXES into the restricted terms the fixture
    /// created, so a row says what it removes rather than carrying minted ids.
    calls: Vec<Vec<usize>>,
    /// The indexes the asset must then report, in order.
    expect: Vec<usize>,
}

/// The cases span what the rule generalises over: how many terms one call names, how many
/// calls are made, whether a call names a term the asset carries, one it does not, or both,
/// and whether the removal empties the asset.
fn disassociate_cases() -> Vec<DisassociateCase> {
    vec![
        DisassociateCase {
            label: "one term of several",
            calls: vec![vec![1]],
            expect: vec![0, 2, 3, 4],
        },
        DisassociateCase {
            label: "two terms in one call",
            calls: vec![vec![0, 4]],
            expect: vec![1, 2, 3],
        },
        DisassociateCase {
            label: "two calls, each naming one term",
            calls: vec![vec![3], vec![0]],
            expect: vec![1, 2, 4],
        },
        DisassociateCase {
            label: "the same call repeated",
            calls: vec![vec![2], vec![2]],
            expect: vec![0, 1, 3, 4],
        },
        DisassociateCase {
            label: "a term the asset does not carry, beside one it does",
            calls: vec![vec![5, 1]],
            expect: vec![0, 2, 3, 4],
        },
        DisassociateCase {
            label: "a term the asset does not carry on its own",
            calls: vec![vec![6]],
            expect: vec![0, 1, 2, 3, 4],
        },
        DisassociateCase {
            label: "every term the asset carries",
            calls: vec![vec![0, 1, 2, 3, 4]],
            expect: vec![],
        },
    ]
}

#[tokio::test]
async fn disassociated_governed_terms_are_removed_and_reported_by_get_asset() {
    let dz = Emulator::new();
    let fixture = Fixture::build(&dz, "governed-disassociate-domain").await;

    for case in disassociate_cases() {
        let asset_id = asset(&dz, &fixture.domain, &fixture.project, case.label).await;
        let carried = fixture.ids(&[0, 1, 2, 3, 4]);
        let associated = associate(
            &dz,
            &fixture.domain,
            GOVERNED_ENTITY_TYPE,
            &asset_id,
            &carried,
        )
        .await;
        assert_eq!(
            associated.status, 200,
            "case {:?}: associating the terms to take off: expected 200, got {} {:?}",
            case.label, associated.status, associated.body
        );

        for (round, call) in case.calls.iter().enumerate() {
            let answer = disassociate(
                &dz,
                &fixture.domain,
                GOVERNED_ENTITY_TYPE,
                &asset_id,
                &fixture.ids(call),
            )
            .await;
            assert_eq!(
                answer.status, 200,
                "case {:?}: call {round}: expected 200, got {} {:?}",
                case.label, answer.status, answer.body
            );
        }

        let read = get_asset(&dz, &fixture.domain, &asset_id).await;
        assert_eq!(
            reported_terms(&read.body),
            fixture.ids(&case.expect),
            "case {:?}: expected the terms still carried, in association order, got {:?}",
            case.label,
            read.body.get("governedGlossaryTerms")
        );
    }

    // An id no term of the domain is stored under is a MISS, and a refused disassociation
    // leaves the asset carrying exactly what it carried.
    let asset_id = asset(&dz, &fixture.domain, &fixture.project, "miss asset").await;
    let held = fixture.ids(&[0, 1]);
    let associated = associate(
        &dz,
        &fixture.domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        &held,
    )
    .await;
    assert_eq!(
        associated.status, 200,
        "the miss case's own association: expected 200, got {} {:?}",
        associated.status, associated.body
    );
    let missed = disassociate(
        &dz,
        &fixture.domain,
        GOVERNED_ENTITY_TYPE,
        &asset_id,
        &["absent-governed-term-00000002".to_string()],
    )
    .await;
    assert_eq!(
        (missed.status, missed.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "an id no term is stored under: expected 404 ResourceNotFoundException, got {} {:?}",
        missed.status,
        missed.body
    );
    let read = get_asset(&dz, &fixture.domain, &asset_id).await;
    assert_eq!(
        reported_terms(&read.body),
        held,
        "a refused disassociation changes nothing, got {:?}",
        read.body.get("governedGlossaryTerms")
    );
}

