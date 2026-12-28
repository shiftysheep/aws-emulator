Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.partnercentralbenefits#PartnerCentralBenefitsService
Issue-Commit: d705df4944a79ee95e3c9ca4f682f587f914427a

# The catalog-outranks-identifier table calls its five rows "the operations that resolve an application inside the catalog the request names", while the crate states there are eight

_Filed: 2026-12-28T07:44:53Z_
_Operation: AmendBenefitApplication | Class: error-response_

> _Note: this issue was identified against the code base at commit `d705df4944a79ee95e3c9ca4f682f587f914427a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/unknown_catalog_lookup.rs` pins the rule that a `Catalog` naming no stored catalog is answered 404 before any resource inside it is resolved, and its second test crosses that rule with both forms the modelled `BenefitApplicationIdentifier` admits, against an application that really exists as well as one that never did. The constant driving that cross is documented as the whole class it generalises over: "The application-identified operations whose identifier member is `Identifier`, and the two whose member is `BenefitApplicationIdentifier` — the operations that resolve an application inside the catalog the request names."

That claim is wrong on both halves. `AmendBenefitApplication`, `CancelBenefitApplication` and `UpdateBenefitApplication` each bind the identifier member `Identifier` and each resolve an application inside the catalog the request names (`require_application_mut(&input.catalog, &input.identifier)`), and none of the three is in the list. The sibling suite of this same crate states the correct size of that class: "all eight operations that resolve an application — the reporting one (`GetBenefitApplication`) and the seven writing ones", naming the three this table omits.

The consequence is that the three write paths where a `ClientToken` replay check sits BETWEEN the catalog resolution and the application lookup — the only three operations of this service where anything at all runs between those two steps — are the three the ordering table never drives with an identifier that resolves. Nothing pins that a cancel/update/amend naming an unknown catalog and the ARN of a stored application is answered by the catalog lookup rather than by the token-mismatch `ConflictException` the fingerprint comparison would otherwise reach.

## Evidence

The over-claiming census — services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/tests/all/unknown_catalog_lookup.rs:51-60:
    /// The application-identified operations whose identifier member is `Identifier`, and the
    /// two whose member is `BenefitApplicationIdentifier` — the operations that resolve an
    /// application inside the catalog the request names.
    const APPLICATION_IDENTIFIED_OPERATIONS: &[&str] = &[
        "GetBenefitApplication",
        "SubmitBenefitApplication",
        "RecallBenefitApplication",
        "AssociateBenefitApplicationResource",
        "DisassociateBenefitApplicationResource",
    ];

The same crate's own count of that class — tests/all/application_refusal_one_construction.rs:13-17:
    //! The table spans the class rather than one call: all eight operations that resolve an
    //! application — the reporting one (`GetBenefitApplication`) and the seven writing ones
    //! (`SubmitBenefitApplication`, `UpdateBenefitApplication`, `CancelBenefitApplication`,
    //! `AmendBenefitApplication`, `RecallBenefitApplication`,
    //! `AssociateBenefitApplicationResource`, `DisassociateBenefitApplicationResource`) —
and tests/all/application_refusal_one_construction.rs:67:
    /// These are exactly the eight operations that resolve an application, so the table is the
    /// whole class the single construction serves.

The three omitted operations do bind `Identifier` and do resolve an application in the named catalog:
* src/ops/amend_benefit_application.rs:932-934:
        let application = store
            .require_application_mut(&input.catalog, &input.identifier)
            .map_err(AmendBenefitApplicationErrorModeled::ResourceNotFoundException)?;
* src/ops/cancel_benefit_application.rs:236-238 and src/ops/update_benefit_application.rs:389-391 are the same two lines with their own error enums.

And they are the three with a step between the catalog resolution and that lookup — src/ops/update_benefit_application.rs:373 (identically amend:922, cancel:226):
        match store.replayed_application_write(Self::NAME, &input.client_token, &fingerprint) {
whose fingerprint is built from `store.application_identity(&input.catalog, &input.identifier)` (update_benefit_application.rs:320-322), i.e. from the very catalog/identifier pair the omitted rows would vary.

The test that the census governs — tests/all/unknown_catalog_lookup.rs:214-219:
        for (identifier_case, identifier) in identifiers {
            for operation in APPLICATION_IDENTIFIED_OPERATIONS {
                let body = application_body(operation, unknown, &identifier);
                assert_catalog_not_found(&harness, identifier_case, operation, &body).await;
            }
        }

Coverage note: the first test of the same file (`every_operation_that_binds_a_catalog_reports_the_catalog_it_could_not_find`, :161-175) does span all fourteen catalog-bound operations, but only with the shared well-formed bodies, whose identifiers are `UNKNOWN_APPLICATION` — so the "identifier that really resolves" and the ARN spelling are exercised for five operations only.

## Steps to Reproduce

1. Open services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/tests/all/unknown_catalog_lookup.rs:51 and read the doc on `APPLICATION_IDENTIFIED_OPERATIONS`, which claims the five names below it are "the operations that resolve an application inside the catalog the request names".
2. Open tests/all/application_refusal_one_construction.rs:13 and :67 in the same crate and read "all eight operations that resolve an application" / "exactly the eight operations that resolve an application", which names `UpdateBenefitApplication`, `CancelBenefitApplication` and `AmendBenefitApplication` among them.
3. Confirm the three omitted operations bind `Identifier` and resolve the application in the request's catalog: `rg 'require_application_mut\(&input.catalog, &input.identifier\)' services/service-com-amazonaws-partnercentralbenefits-partnercentralbenefitsservice/src/ops` returns amend_benefit_application.rs:933, cancel_benefit_application.rs:237, update_benefit_application.rs:390, recall_benefit_application.rs:270 and submit_benefit_application.rs:186.
4. Confirm the three are exactly the operations with a step between the catalog resolution and the application lookup: update_benefit_application.rs:373, amend_benefit_application.rs:922 and cancel_benefit_application.rs:226 each call `replayed_application_write` there, over a fingerprint built from `application_identity(&input.catalog, &input.identifier)` (update_benefit_application.rs:320).
5. Run `tests/all/unknown_catalog_lookup.rs::a_catalog_that_does_not_exist_outranks_the_identifier_it_was_given` and observe it drives five operations over four identifier spellings — never the cancel, the update or the amend.
