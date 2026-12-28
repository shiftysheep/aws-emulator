Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.marketplacecatalog#AWSMPSeymour
Issue-Commit: 30159d00490f3ca8f37759541b2491f8ba9ada5b

# SUBSIDIARY_AUTHORIZATION_SUMMARY_MEMBERS' doc says three of its members are bounded by length alone with `bounded` as their whole contract — four are, and only two carry `bounded`

_Filed: 2026-12-26T15:23:48Z_
_Operation: StartChangeSet | Class: validation_

> _Note: this issue was identified against the code base at commit `30159d00490f3ca8f37759541b2491f8ba9ada5b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SUBSIDIARY_AUTHORIZATION_SUMMARY_MEMBERS` is the table `details_defects` judges a change's details against for a `SubsidiaryAuthorization` entity (and that `EntityRecord::summary_text` reads back when `ListEntities` projects one), so its doc is the census a maintainer checks that type's per-member contracts against. The doc under it makes three claims and the table immediately beneath contradicts all three.

1. "Three of its members target a string shape the model bounds by LENGTH alone" — the model's `SubsidiaryAuthorizationSummary` has FOUR such members: `Name` (1..255, no pattern), `Status` (1..64, no pattern), `ResourceId` (1..255, no pattern) and `ResourceName` (1..255, no pattern). Only `SubsidiaryAccountId` (`^[0-9]{12}$`) and `CreatedDate` (`DateTimeISO8601`'s pattern) carry one.
2. "so [`bounded`] is their whole contract" — the table hands `bounded` to exactly TWO entries, `ResourceId` and `ResourceName`. `Status`, the third length-only member it lists, is given `choice(SUBSIDIARY_AUTHORIZATION_STATUS_STRING_VALUES)` instead, and for an enumerated contract `admits_text` short-circuits on the value set and ignores the length entirely (`DetailContract::length` is documented "Unused for an enumerated member"). `Name` is not in this table at all: its contract comes from `entity_name_contract`, which for this type yields length `(1, ENTITY_NAME_MAX)` plus `DetailSyntax::NonBlankStart`.
3. "the model declares no `@pattern` for them, and this service adds none of its own" — this service does add constraints of its own to two of the four: a closed three-value set to `Status` (read off the SEPARATE enum shape `SubsidiaryAuthorizationStatusString`, which the summary member does not target) and `NonBlankStart` to `Name`.

Whichever three members the sentence means, `bounded` is not their whole contract and this service does add constraints the model's summary member does not state. A maintainer reading this census would conclude that a change submitting `Status: "Expired"` for a `SubsidiaryAuthorization` is carried through unjudged, when `details_defects` in fact produces an `ErrorDetail` for it and fails the change set.

## Evidence

The doc and the table it heads — services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/detail_contracts.rs:415-430:

    /// The same for `SubsidiaryAuthorizationSummary`
    /// (`smithy_query(query="shape", shape="SubsidiaryAuthorizationSummary")`).
    ///
    /// Three of its members target a string shape the model bounds by LENGTH alone,
    /// so [`bounded`] is their whole contract: the model declares no `@pattern` for
    /// them, and this service adds none of its own.
    pub(super) const SUBSIDIARY_AUTHORIZATION_SUMMARY_MEMBERS: &[(&str, DetailContract)] = &[
        (
            "Status",
            choice(SUBSIDIARY_AUTHORIZATION_STATUS_STRING_VALUES),
        ),
        ("ResourceId", bounded(255)),
        ("ResourceName", bounded(255)),
        ("SubsidiaryAccountId", ACCOUNT_ID),
        ("CreatedDate", INSTANT),
    ];

(`bounded` appears twice, not three times.)

What `bounded` means — detail_contracts.rs:229-239:

    /// The contract of a member targeting a string the model bounds by LENGTH
    /// alone: `@length(min: 1, max)` with no `@pattern` beside it, so the value's
    /// characters are unconstrained.
    pub(super) const fn bounded(max: usize) -> DetailContract {

What `choice` means, and that it is NOT a length bound — detail_contracts.rs:208-216 and :137-139 and :165-172:

    /// The contract of a member whose target ENUMERATES its values.
    pub(super) const fn choice(values: &'static [&'static str]) -> DetailContract {
        DetailContract { values, length: (0, 0), syntax: &[], items: None }

    /// The target's `@length(min, max)`, in characters. Unused for an
    /// enumerated member, whose contract is its value set.
    pub(super) length: (usize, usize),

    pub(super) fn admits_text(&self, value: &str) -> bool {
        if !self.values.is_empty() {
            return self.values.contains(&value);
        }

The value set it is held to is read off a DIFFERENT shape than the summary member targets — src/ops/types/shared_types.rs:295-296:

    /// The values `SubsidiaryAuthorizationStatusString` accepts on the wire.
    pub const SUBSIDIARY_AUTHORIZATION_STATUS_STRING_VALUES: &[&str] = &["Active", "Draft", "Restricted"];

The fourth length-only member is contracted elsewhere, with a pattern — detail_contracts.rs:484-489 and :504-521:

    pub(super) const NAMED_ENTITY_TYPES: &[&str] = &[
        "Offer",
        "OfferSet",
        "PrincipalOffer",
        "ResaleAuthorization",
    ];
    ...
        /// `EntityNameString`'s pattern alone.
        const COMMON: &[DetailSyntax] = &[DetailSyntax::NonBlankStart];

The model, which settles the count — `smithy_query(query="shape", shape="SubsidiaryAuthorizationSummary")`:

    "Name": {"target": "SubsidiaryAuthorizationSummaryNameString", "length": {"min": 1, "max": 255}, ...}
    "Status": {"target": "SubsidiaryAuthorizationSummaryStatusString", "length": {"min": 1, "max": 64}, ...}
    "ResourceId": {"target": "SubsidiaryAuthorizationSummaryResourceIdString", "length": {"min": 1, "max": 255}, ...}
    "ResourceName": {"target": "SubsidiaryAuthorizationSummaryResourceNameString", "length": {"min": 1, "max": 255}, ...}
    "SubsidiaryAccountId": {... "pattern": "^[0-9]{12}$" ...}
    "CreatedDate": {"target": "DateTimeISO8601", ... pattern ...}

and `smithy_query(query="shape", shape="SubsidiaryAuthorizationSummaryStatusString,SubsidiaryAuthorizationStatusString")`, which shows the summary member targets a plain string while the enum this service holds it to is a separate shape:

    "SubsidiaryAuthorizationSummaryStatusString": {"type": "string", "length": {"min": 1, "max": 64}}
    "SubsidiaryAuthorizationStatusString": {"type": "enum", "length": {"min": 1, "max": 64}, "values": ["Draft", "Active", "Restricted"]}

Test coverage of the surface this census describes: tests/all/summary_member_contracts.rs, tests/all/enumerated_details_follow_the_model.rs, tests/all/subsidiary_authorization_entities.rs, tests/all/entity_attribute_claims.rs — none of them asserts the census itself.

## Steps to Reproduce

1. Open services/service-com-amazonaws-marketplacecatalog-awsmpseymour/src/state/detail_contracts.rs:418-420 and read the claim: "Three of its members target a string shape the model bounds by LENGTH alone, so [`bounded`] is their whole contract: the model declares no `@pattern` for them, and this service adds none of its own."
2. Count the `bounded(...)` entries in the table at detail_contracts.rs:421-430: two (`ResourceId`, `ResourceName`).
3. Read the first entry, detail_contracts.rs:422-425: `Status` — also bounded by length alone in the model — is given `choice(SUBSIDIARY_AUTHORIZATION_STATUS_STRING_VALUES)`, a closed value set, and per detail_contracts.rs:137-139 and :165-172 an enumerated contract ignores the length and admits only those three values.
4. Run `smithy_query(query="shape", shape="SubsidiaryAuthorizationSummary")` and count the members the model bounds by length alone: four (`Name`, `Status`, `ResourceId`, `ResourceName`) — not three.
5. Note that the fourth, `Name`, is absent from this table: its contract is `entity_name_contract` (detail_contracts.rs:504-521), which for `SubsidiaryAuthorization` is not in `NAMED_ENTITY_TYPES` and so takes `COMMON = &[DetailSyntax::NonBlankStart]` — a pattern this service applies, contradicting "this service adds none of its own".
6. Run `smithy_query(query="shape", shape="SubsidiaryAuthorizationSummaryStatusString")` and confirm it is a plain `string` with `length 1..64` and no enum, so the three-value set the table applies to `Status` comes from the separate `SubsidiaryAuthorizationStatusString` shape and is a constraint this service adds on top of the summary member's own.
