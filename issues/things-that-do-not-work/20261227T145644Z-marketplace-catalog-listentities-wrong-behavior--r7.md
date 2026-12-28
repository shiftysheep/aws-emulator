Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: d9c830dc9e9dce48b885a1e4018c7270e810fb7d

# The two censuses that justify ListEntities' per-type filter rules quote sentences the model does not carry: 4 of the 11 *Filters shapes lack the "one wildcard filter and a maximum of 8 filters" sentence, and the uniqueness census omits two of the seven types it says it covers

_Filed: 2026-12-27T14:56:44Z_
_Operation: ListEntities | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d9c830dc9e9dce48b885a1e4018c7270e810fb7d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The per-type filter surface of `ListEntities` is governed by three hand-maintained rules, and each one records its justification as a quotation from the Smithy model. Two of those recorded justifications are quotations the model does not contain for the shapes they claim to cover, so a maintainer re-deriving either rule from the model cannot reproduce it.

1. `MAX_TYPE_FILTERS` / `MAX_WILD_CARD_FILTERS` (`src/ops/list_entities.rs:456-463`) claim that *every* `*Filters` shape documents one sentence: "Client can add only one wildcard filter and a maximum of 8 filters in a single `ListEntities` request". The model declares eleven `*Filters` shapes (one per `SHAPED_ENTITY_TYPES` entry, `src/state.rs:595-607`). Seven of them carry that sentence verbatim; four do not. `OfferSetFilters` carries it with the wildcard clause removed, `SubsidiaryAuthorizationFilters` carries only the wildcard clause and never the "maximum of 8", and `MachineLearningProductFilters` and `ExpressPrivateOfferConfigurationFilters` carry neither clause at all. So the "from the same sentence" cross-reference on `MAX_WILD_CARD_FILTERS` points at a sentence that, for four of the eleven shapes the constant is applied to, is not there.

2. `type_filter_values_unique`'s census (`src/state.rs:300-320`) splits the eleven types into the four whose filter fields the model documents as unique and "every other `*Filters` field", then enumerates the others — but names only five of the seven: `MachineLearningProduct`, `Offer`, `OfferSet`, `ResaleAuthorization` and `ExpressPrivateOfferConfiguration`. `PrincipalOffer` and `SubsidiaryAuthorization` are also handled by the `_ => false` arm beneath and appear nowhere in the sentence that is supposed to account for them, and the `SubsidiaryAuthorization` fields are not documented in either of the two phrasings the census quotes.

No response changes: the code applies 8 / 1 / the four-type uniqueness set uniformly, and for every shape whose doc omits a clause the bound happens not to bind differently (`MachineLearningProductFilters` and `ExpressPrivateOfferConfigurationFilters` declare fewer than 8 fields and at most one wildcard field; `OfferSetFilters` declares no wildcard field at all). The defect is that the only recorded reason for these three refusal rules is a quotation the model contradicts, so the next model refresh cannot be checked against it. The fix is to the prose on `list_entities.rs:456-463` and `state.rs:300-320` only — every response, every refusal sentence and every existing test must stay exactly as they are.

## Evidence

CLAIM 1 — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_entities.rs:456-463:
```
/// How many fields of one entity type a request may filter on: every `*Filters`
/// shape documents "Client can add only one wildcard filter and a maximum of 8
/// filters in a single `ListEntities` request".
const MAX_TYPE_FILTERS: usize = 8;

/// How many of those fields may be filtered by a wildcard, from the same
/// sentence.
const MAX_WILD_CARD_FILTERS: usize = 1;
```
and the code applying both to whichever union member the request named — list_entities.rs:221-249: `if criteria.len() > MAX_TYPE_FILTERS { ... }` / `if wild_cards > MAX_WILD_CARD_FILTERS { ... }`.

CONTRADICTION 1 — `smithy_query(query="doc", shape=...)` on services/service-com-amazonaws-marketplacecatalog-awsmpseymour/smithy-model/com-amazonaws-marketplacecatalog-awsmpseymour.json:
* `AmiProductFilters`: "Object containing all the filter fields for AMI products. Client can add only one wildcard filter and a maximum of 8 filters in a single ListEntities request." (the sentence the comment quotes — also `ContainerProductFilters`, `DataProductFilters`, `SaaSProductFilters`, `OfferFilters`, `PrincipalOfferFilters`, `ResaleAuthorizationFilters`)
* `OfferSetFilters`: "Object containing all the filter fields for offer sets entity. Client can add a maximum of 8 filters in a single ListEntities request." — no wildcard clause
* `SubsidiaryAuthorizationFilters`: "... You can filter by EntityId, Status, ResourceId, ResourceName, Name, SubsidiaryAccountId, CreatedDate, and LastModifiedDate. You can add only one wildcard filter in a single ListEntities request." — no "maximum of 8"
* `MachineLearningProductFilters`: "The filters that you can use with the ListEntities operation to filter machine learning products. You can filter by EntityId, astModifiedDate, ProductTitle, and Visibility." — neither clause
* `ExpressPrivateOfferConfigurationFilters`: "The filter fields for the express private offer configuration entity." — neither clause

The eleven shapes the constants are applied to are the eleven `type_criteria` match arms (list_entities.rs:559-744) and the eleven entries of src/state.rs:595-607:
```
pub const SHAPED_ENTITY_TYPES: &[&str] = &[
    "AmiProduct", "ContainerProduct", "DataProduct", "ExpressPrivateOfferConfiguration",
    "MachineLearningProduct", "Offer", "OfferSet", "PrincipalOffer",
    "ResaleAuthorization", "SaaSProduct", "SubsidiaryAuthorization",
];
```

CLAIM 2 — src/state.rs:300-328 (doc and the table beneath it):
```
/// The per-type filter shapes state it per field, exactly as `Filter$ValueList`
/// does for the generic filter surface ([`filter_values_unique`]): the four
/// product types whose filter fields are documented "A string array of unique
/// entity id / product title / visibility values to be filtered on" ...
///
/// Every other `*Filters` field's `ValueList` states no uniqueness — the
/// `MachineLearningProduct` fields are documented "A list of entity IDs to
/// filter by", and the `Offer`, `OfferSet`, `ResaleAuthorization` and
/// `ExpressPrivateOfferConfiguration` fields "with list input" / "A list of
/// `ProductId` values to filter on" ...
pub fn type_filter_values_unique(entity_type: &str, member: &str) -> bool {
    match entity_type {
        "AmiProduct" | "ContainerProduct" | "DataProduct" | "SaaSProduct" => matches!(
            member,
            ENTITY_ID_FILTER_NAME | "ProductTitle" | ENTITY_VISIBILITY_DETAIL_MEMBER
        ),
        _ => false,
    }
}
```
CONTRADICTION 2 — the `_ => false` arm covers SEVEN types (the eleven of `SHAPED_ENTITY_TYPES` less the four named), while the sentence that accounts for "every other" names only five. `PrincipalOffer` and `SubsidiaryAuthorization` appear in neither list. And the `SubsidiaryAuthorization` field docs match neither quoted phrasing — `smithy_query(query="shape", shape="SubsidiaryAuthorizationNameFilter")`: `"ValueList": { ... "doc": "A list of names to filter by. The operation returns subsidiary authorizations with a name that matches any value in this list. You can include up to 10 names in this list."}`.

The caller that reads this census per criterion — src/ops/list_entities.rs:257-268:
```
                for criterion in &criteria {
                    if !crate::state::type_filter_values_unique(filtered, &criterion.member) {
                        continue;
                    }
```

Test coverage of the behaviour that must stay unchanged: tests/all/type_filter_value_uniqueness.rs, tests/all/framework_filters_scope.rs, tests/all/entity_type_projections.rs, tests/all/filter_validation.rs, tests/all/per_type_shape_census.rs — none of them asserts either census sentence.

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/ops/list_entities.rs:456-463 and read the recorded justification for both constants: "every `*Filters` shape documents 'Client can add only one wildcard filter and a maximum of 8 filters in a single ListEntities request'" and "from the same sentence".
2. List the eleven shapes the constants are applied to: the eleven `type_criteria` match arms (list_entities.rs:559-744), which are the eleven entries of `SHAPED_ENTITY_TYPES` (src/state.rs:595-607).
3. Run smithy_query(query="doc", shape="OfferSetFilters") — the wildcard clause is absent; smithy_query(query="doc", shape="SubsidiaryAuthorizationFilters") — the "maximum of 8" clause is absent; smithy_query(query="doc", shape="MachineLearningProductFilters") and smithy_query(query="doc", shape="ExpressPrivateOfferConfigurationFilters") — neither clause is present. Four of eleven do not carry the quoted sentence.
4. Open src/state.rs:300-328 and read the second census: four product types are documented unique, and "every other `*Filters` field" is accounted for by naming `MachineLearningProduct`, `Offer`, `OfferSet`, `ResaleAuthorization` and `ExpressPrivateOfferConfiguration`.
5. Count the types the `_ => false` arm beneath it actually covers: seven (the eleven of `SHAPED_ENTITY_TYPES` less the four named above). `PrincipalOffer` and `SubsidiaryAuthorization` are covered by the code and named nowhere in the sentence.
6. Run smithy_query(query="shape", shape="SubsidiaryAuthorizationNameFilter") and confirm its `ValueList` doc ("A list of names to filter by. … You can include up to 10 names in this list.") is neither of the two phrasings the census quotes for the types it does enumerate.
