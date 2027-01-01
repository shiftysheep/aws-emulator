// SPDX-License-Identifier: CC0-1.0

//! The unit tests of [`super`]: the tables this service records a wording, a clause form or a
//! member order in, read back side by side so a difference between two of them is visible.

use super::{
    checks_its_own_members, clause_forms, holds_table_name_to_its_form,
    masks_other_members_with_the_selector, masks_the_name_form,
    reads_body_with_its_own_reader, reads_the_selector_before_value_sets, served_clause_form,
    stated_enum_order,
    states_absent_member_as_clause, states_refusals_unaggregated,
    states_sentence_in_the_envelope,
    states_service_checked_clause_bare, states_the_selector_ceiling,
    states_unusable_table_name_clause, CheckedEnumClause, ClauseForm,
    ATTRIBUTES_TO_GET_MEMBER,
    BARE_CLAUSE_OPERATIONS,
    BODY_READER_OPERATIONS, CLAUSE_FORMS, ENVELOPED_SENTENCE_OPERATIONS,
    FORM_MASKED_BY_AN_ABSENCE,
    PUBLISHED_ENUM_ORDERS, SELECTOR_CEILING_OPERATIONS, SELECTOR_MASKS_OTHER_MEMBERS,
    SELECTOR_READ_BEFORE_VALUE_SETS,
    SELF_CHECKED_MEMBER_OPERATIONS, SERVICE_CHECKED_ENUMS,
    TABLE_NAME_FORM_OPERATIONS, UNAGGREGATED_REFUSAL_OPERATIONS,
    UNUSABLE_TABLE_NAME_CLAUSE_OPERATIONS, VALIDATOR_NULL_CLAUSE_OPERATIONS,
};

/// The admissible sets as the walk hands them over.
fn owned(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_string()).collect()
}

#[test]
fn a_published_order_is_matched_on_membership_not_position() {
    for published in PUBLISHED_ENUM_ORDERS {
        // Whatever order the model declared the same values in — here the
        // published order reversed, and the published order itself — the set is
        // stated in the one this service publishes.
        let mut reversed = owned(published);
        reversed.reverse();
        for declared in [owned(published), reversed] {
            let stated = stated_enum_order(&declared);
            assert_eq!(
                stated,
                owned(published),
                "case {declared:?}: expected the published order {published:?}, got {stated:?}"
            );
        }
    }
}

#[test]
fn a_set_with_no_published_order_keeps_the_order_it_arrived_in() {
    // `ReturnConsumedCapacity`, whose recorded refusals state the model's own
    // declaration order, plus a subset of a published set (same values, one missing),
    // which is a different set and not that enum.
    for declared in [
        owned(&["INDEXES", "TOTAL", "NONE"]),
        owned(&["OLD_IMAGE", "KEYS_ONLY", "NEW_IMAGE"]),
        owned(&["SPECIFIC_ATTRIBUTES", "COUNT", "ALL_ATTRIBUTES"]),
    ] {
        let stated = stated_enum_order(&declared);
        assert_eq!(
            stated, declared,
            "case {declared:?}: expected the order it arrived in, got {stated:?}"
        );
    }
}

#[test]
fn every_published_order_states_each_value_once() {
    for published in PUBLISHED_ENUM_ORDERS {
        let mut sorted = published.to_vec();
        sorted.sort_unstable();
        let before = sorted.len();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            before,
            "case {published:?}: expected each value stated once, got {sorted:?}"
        );
    }
}

#[test]
fn form_masked_by_an_absence_is_sorted() {    let mut sorted = FORM_MASKED_BY_AN_ABSENCE.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        FORM_MASKED_BY_AN_ABSENCE,
        sorted.as_slice(),
        "case the masked-form list: expected it sorted for `binary_search`, got \
             {FORM_MASKED_BY_AN_ABSENCE:?}"
    );
    for operation in FORM_MASKED_BY_AN_ABSENCE {
        assert!(
            masks_the_name_form(operation),
            "case {operation:?}: expected the absence stated alone"
        );
    }
    for operation in ["GetItem", "CreateTable", "Scan"] {
        assert!(
            !masks_the_name_form(operation),
            "case {operation:?}: expected the name form stated beside the absence"
        );
    }
}

#[test]
fn selector_read_before_value_sets_is_sorted() {
    let mut sorted = SELECTOR_READ_BEFORE_VALUE_SETS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        SELECTOR_READ_BEFORE_VALUE_SETS,
        sorted.as_slice(),
        "case the selector-first list: expected it sorted for `binary_search`, got \
         {SELECTOR_READ_BEFORE_VALUE_SETS:?}"
    );
    for operation in SELECTOR_READ_BEFORE_VALUE_SETS {
        assert!(
            reads_the_selector_before_value_sets(operation),
            "case {operation:?}: expected the selector read before the value sets"
        );
    }
    // The operations that count a value-set finding beside the name form's clauses instead: the
    // keyed read and the two single-item writes the recordings state that way.
    for operation in ["GetItem", "PutItem", "DeleteItem", "Scan"] {
        assert!(
            !reads_the_selector_before_value_sets(operation),
            "case {operation:?}: expected the value set counted beside the name's clause"
        );
    }
}

/// The set the returned-values member's own check states in the clause that names the member
/// path and the rejected value is the order this service PUBLISHES for that enum: one order, two
/// readers, so a correction to the published row cannot leave this one behind.
#[test]
fn the_returned_values_check_states_the_published_order_in_the_value_echoing_form() {
    let (_, sets, _) = SERVICE_CHECKED_ENUMS
        .iter()
        .find(|(member, _, _)| *member == "returnValues")
        .expect("the returned-values member is one this service checks itself");
    let stated = sets.stated_in(CheckedEnumClause::PathAndValue);
    assert_eq!(
        stated_enum_order(&owned(stated)),
        owned(stated),
        "case the returned-values set: expected the order this service publishes for that enum, \
         got {stated:?}"
    );
    // And the requirement-alone form states the same values, read out in an order of its own and
    // with the ONE spelling this service's own sentence words differently from the spelling the
    // member declares (`crate::service`'s row for the member records which).
    let mut alone = sets.stated_in(CheckedEnumClause::RequirementAlone).to_vec();
    let mut echoed: Vec<&str> = stated
        .iter()
        .map(|value| {
            if *value == "UPDATED_NEW" {
                "UPDATE_NEW"
            } else {
                *value
            }
        })
        .collect();
    alone.sort_unstable();
    echoed.sort_unstable();
    assert_eq!(
        alone, echoed,
        "case the returned-values set: expected both forms to state the same values, got \
         {alone:?} beside {echoed:?}"
    );
}

#[test]
fn bare_clause_operations_are_sorted() {
    let mut sorted = BARE_CLAUSE_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        BARE_CLAUSE_OPERATIONS,
        sorted.as_slice(),
        "case the bare-clause list: expected it sorted for `binary_search`, got \
             {BARE_CLAUSE_OPERATIONS:?}"
    );
    for operation in BARE_CLAUSE_OPERATIONS {
        assert!(
            states_service_checked_clause_bare(operation),
            "case {operation:?}: expected the bare form, got the envelope"
        );
    }
    for operation in ["PutItem", "UpdateItem", "DeleteItem", "GetItem", "CreateTable"] {
        assert!(
            !states_service_checked_clause_bare(operation),
            "case {operation:?}: expected the envelope, got the bare form"
        );
    }
}

#[test]
fn enveloped_sentence_operations_are_sorted() {
    let mut sorted = ENVELOPED_SENTENCE_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        ENVELOPED_SENTENCE_OPERATIONS,
        sorted.as_slice(),
        "case the enveloped-sentence list: expected it sorted for `binary_search`, got \
             {ENVELOPED_SENTENCE_OPERATIONS:?}"
    );
    for operation in ENVELOPED_SENTENCE_OPERATIONS {
        assert!(
            states_sentence_in_the_envelope(operation),
            "case {operation:?}: expected the envelope, got the sentence alone"
        );
    }
    for operation in ["GetItem", "BatchGetItem", "Scan", "TransactWriteItems"] {
        assert!(
            !states_sentence_in_the_envelope(operation),
            "case {operation:?}: expected the sentence alone, got the envelope"
        );
    }
}

#[test]
fn validator_null_clause_operations_are_sorted() {
    let mut sorted = VALIDATOR_NULL_CLAUSE_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        VALIDATOR_NULL_CLAUSE_OPERATIONS,
        sorted.as_slice(),
        "case the null-clause list: expected it sorted for `binary_search`, got \
             {VALIDATOR_NULL_CLAUSE_OPERATIONS:?}"
    );
    for operation in VALIDATOR_NULL_CLAUSE_OPERATIONS {
        assert!(
            states_absent_member_as_clause(operation),
            "case {operation:?}: expected the walk's clause, got the service's sentence"
        );
    }
    // The operations observed to state the reader's own parameter-required sentence
    // for the same absence, which is what tells the two groups apart.
    for operation in [
        "CreateTable",
        "DescribeKinesisStreamingDestination",
        "GetItem",
        "UpdateItem",
    ] {
        assert!(
            !states_absent_member_as_clause(operation),
            "case {operation:?}: expected the service's sentence, got the walk's clause"
        );
    }
}

#[test]
fn self_checked_member_operations_are_sorted() {
    let mut sorted = SELF_CHECKED_MEMBER_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        SELF_CHECKED_MEMBER_OPERATIONS,
        sorted.as_slice(),
        "case the self-checked list: expected it sorted for `binary_search`, got \
             {SELF_CHECKED_MEMBER_OPERATIONS:?}"
    );
    for operation in SELF_CHECKED_MEMBER_OPERATIONS {
        assert!(
            checks_its_own_members(operation),
            "case {operation:?}: expected the service's own sentence, got the walk's clause"
        );
    }
    // The surface that shares the ARN member and not the vocabulary, and the operation
    // that carries the same `Tags` list as an OPTIONAL member.
    for operation in [
        "PutResourcePolicy",
        "GetResourcePolicy",
        "DeleteResourcePolicy",
        "CreateTable",
    ] {
        assert!(
            !checks_its_own_members(operation),
            "case {operation:?}: expected the walk's clause, got the service's sentence"
        );
    }
}

#[test]
fn body_reader_operations_are_sorted() {
    let mut sorted = BODY_READER_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        BODY_READER_OPERATIONS,
        sorted.as_slice(),
        "case the body-reader list: expected it sorted for `binary_search`, got \
             {BODY_READER_OPERATIONS:?}"
    );
    for operation in BODY_READER_OPERATIONS {
        assert!(
            reads_body_with_its_own_reader(operation),
            "case {operation:?}: expected the reader's own sentence, got another reading"
        );
    }
    // The operations whose absent member is stated by this service's parameter check or
    // by the validating walk instead, which is what tells the groups apart.
    for operation in ["CreateTable", "DescribeTable", "GetItem", "Query", "UpdateTable"] {
        assert!(
            !reads_body_with_its_own_reader(operation),
            "case {operation:?}: expected another reading, got the reader's own sentence"
        );
    }
}

#[test]
fn selector_masking_operations_are_sorted() {
    let mut sorted = SELECTOR_MASKS_OTHER_MEMBERS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        SELECTOR_MASKS_OTHER_MEMBERS,
        sorted.as_slice(),
        "case the selector-masking list: expected it sorted for `binary_search`, got \
             {SELECTOR_MASKS_OTHER_MEMBERS:?}"
    );
    for operation in SELECTOR_MASKS_OTHER_MEMBERS {
        assert!(
            masks_other_members_with_the_selector(operation),
            "case {operation:?}: expected the selector's clause alone, got every member's"
        );
        assert!(
            clause_forms(operation).selector_masks_other_members,
            "case {operation:?}: expected the served form to carry the precedence"
        );
    }
    // The operations that count every violated member's clause in one envelope, the
    // table-naming member's among them.
    for operation in [
        "CreateBackup",
        "CreateTable",
        "DescribeKinesisStreamingDestination",
        "GetItem",
        "UpdateTable",
    ] {
        assert!(
            !masks_other_members_with_the_selector(operation),
            "case {operation:?}: expected every member's clause, got the selector's alone"
        );
    }
}

#[test]
fn table_name_form_operations_are_sorted() {
    let mut sorted = TABLE_NAME_FORM_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        TABLE_NAME_FORM_OPERATIONS,
        sorted.as_slice(),
        "case the table-name-form list: expected it sorted for `binary_search`, got \
             {TABLE_NAME_FORM_OPERATIONS:?}"
    );
    for operation in TABLE_NAME_FORM_OPERATIONS {
        assert!(
            holds_table_name_to_its_form(operation),
            "case {operation:?}: expected the table-name form, got the walk's clause"
        );
    }
    // The operations that RESOLVE a table the account already holds, whose member
    // accepts that table's ARN as well as its name.
    for operation in ["DescribeTable", "GetItem", "PutItem", "UpdateTable", "DeleteTable"] {
        assert!(
            !holds_table_name_to_its_form(operation),
            "case {operation:?}: expected the walk's clause, got the table-name form"
        );
    }
}

#[test]
fn unusable_table_name_clause_operations_are_sorted() {
    let mut sorted = UNUSABLE_TABLE_NAME_CLAUSE_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        UNUSABLE_TABLE_NAME_CLAUSE_OPERATIONS,
        sorted.as_slice(),
        "case the selector-check list: expected it sorted for `binary_search`, got \
             {UNUSABLE_TABLE_NAME_CLAUSE_OPERATIONS:?}"
    );
    for operation in UNUSABLE_TABLE_NAME_CLAUSE_OPERATIONS {
        assert!(
            states_unusable_table_name_clause(operation),
            "case {operation:?}: expected this service's own selector check, got the \
                 validator's clauses"
        );
    }
    // The operations whose refusal of the same value is the request validator's own, so
    // it states every rule of the table-name form the value broke.
    for operation in [
        "CreateBackup",
        "CreateTable",
        "DescribeContinuousBackups",
        "UpdateTable",
        "UpdateTimeToLive",
    ] {
        assert!(
            !states_unusable_table_name_clause(operation),
            "case {operation:?}: expected the validator's clauses, got this service's own \
                 selector check"
        );
    }
}

#[test]
fn selector_ceiling_operations_are_sorted() {
    let mut sorted = SELECTOR_CEILING_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        SELECTOR_CEILING_OPERATIONS,
        sorted.as_slice(),
        "case the selector-ceiling list: expected it sorted for `binary_search`, got \
             {SELECTOR_CEILING_OPERATIONS:?}"
    );
    for operation in SELECTOR_CEILING_OPERATIONS {
        assert!(
            states_the_selector_ceiling(operation)
                && clause_forms(operation).states_the_selector_ceiling,
            "case {operation:?}: expected the selector check to answer the member's \
                 declared maximum, got the walk's clause"
        );
        assert!(
            states_unusable_table_name_clause(operation),
            "case {operation:?}: an operation that answers the ceiling with the selector \
                 check answers its floor with it too"
        );
    }
    // The operations of the selector group whose refusal of a value past that maximum is
    // the walk's own clause, with the submitted value quoted.
    for operation in ["DeleteTable", "DescribeTable", "Query", "Scan"] {
        assert!(
            !states_the_selector_ceiling(operation)
                && !clause_forms(operation).states_the_selector_ceiling,
            "case {operation:?}: expected the walk's clause for the member's declared \
                 maximum, got the selector check"
        );
    }
}

#[test]
fn unaggregated_refusal_operations_are_sorted() {
    let mut sorted = UNAGGREGATED_REFUSAL_OPERATIONS.to_vec();
    sorted.sort_unstable();
    assert_eq!(
        UNAGGREGATED_REFUSAL_OPERATIONS,
        sorted.as_slice(),
        "case the unaggregated-refusal list: expected it sorted for `binary_search`, got \
             {UNAGGREGATED_REFUSAL_OPERATIONS:?}"
    );
    for operation in UNAGGREGATED_REFUSAL_OPERATIONS {
        assert!(
            states_refusals_unaggregated(operation)
                && clause_forms(operation).states_refusals_unaggregated,
            "case {operation:?}: expected the clause stated bare, got the counting envelope"
        );
    }
    // The operations that count the clause of a refusal about one member in the envelope,
    // the reads that narrow their result by an index among them.
    for operation in ["CreateTable", "GetItem", "ImportTable", "Query", "Scan"] {
        assert!(
            !states_refusals_unaggregated(operation)
                && !clause_forms(operation).states_refusals_unaggregated,
            "case {operation:?}: expected the counting envelope, got the clause bare"
        );
    }
}

#[test]
fn the_clause_form_table_names_each_operation_once() {
    let mut named: Vec<&str> = CLAUSE_FORMS
        .iter()
        .map(|(operation, _, _)| *operation)
        .collect();
    let before = named.len();
    named.sort_unstable();
    named.dedup();
    assert_eq!(
        named.len(),
        before,
        "case the clause-form table: expected each operation named once, got {named:?}"
    );
}

#[test]
fn the_served_operation_chooses_the_clause_form() {
    for (operation, expected, members) in CLAUSE_FORMS {
        // A member the row does not name states the operation's own form.
        let unnamed = "aMemberNoRowNames";
        assert!(
            !members.iter().any(|(member, _)| *member == unnamed),
            "case {operation:?}: the probe member must be one no row names"
        );
        let form = clause_forms(operation).of(unnamed, true);
        assert_eq!(
            form, *expected,
            "case {operation:?}: expected {expected:?}, got {form:?}"
        );
        // And each member it DOES name states the form recorded beside it.
        for (member, recorded) in members.iter() {
            let form = clause_forms(operation).of(member, true);
            assert_eq!(
                form, *recorded,
                "case {operation:?} member {member:?}: expected {recorded:?}, got {form:?}"
            );
        }
    }
    // Every operation the table does not name states the request validator's own form.
    for operation in [
        "ListBackups",
        "ListExports",
        "UpdateTimeToLive",
        "CreateTable",
        "DescribeTable",
    ] {
        let form = clause_forms(operation).of("limit", true);
        assert_eq!(
            form,
            ClauseForm::PathAndValue,
            "case {operation:?}: expected the request-validator form, got {form:?}"
        );
    }
}

#[test]
fn each_member_states_the_form_its_operation_gives_it() {
    // The form is read off the served OPERATION and the member it is about: the KEYED
    // read states the page size in the item-request form, and the table walk its two
    // parallel-scan bounds, while the WALK's page size — the same member name under the
    // same kind of bound — and a control-plane listing's are both stated in the request
    // validator's.
    for (operation, member, expected) in [
        ("Scan", "limit", ClauseForm::PathAndValue),
        ("Scan", "totalSegments", ClauseForm::WireMemberOnly),
        ("Scan", "segment", ClauseForm::WireMemberOnly),
        ("Query", "limit", ClauseForm::WireMemberOnly),
        (
            "BatchWriteItem",
            "requestItems",
            ClauseForm::ValidatorMemberOnly,
        ),
        ("ListBackups", "limit", ClauseForm::PathAndValue),
    ] {
        let form = clause_forms(operation).of(member, true);
        assert_eq!(
            form, expected,
            "case {operation:?} member {member:?}: expected {expected:?}, got {form:?}"
        );
    }
    // The list of attribute names a read narrows its result to states the API-cased
    // member with no value where its clause is the whole refusal, and the request
    // validator's own form where the refusal counts several members
    // ([`MEMBERS_STATED_ALONE`]).
    for (alone, expected) in [(true, ClauseForm::WireMemberOnly), (false, ClauseForm::PathAndValue)] {
        let form = clause_forms("GetItem").of(ATTRIBUTES_TO_GET_MEMBER, alone);
        assert_eq!(
            form, expected,
            "case \"the projected name list, alone {alone}\": expected {expected:?}, got \
                 {form:?}"
        );
    }
    // And a refusal raised outside any operation's run states the validator's form,
    // which is the general one.
    let outside = served_clause_form().of("limit", true);
    assert_eq!(
        outside,
        ClauseForm::PathAndValue,
        "case \"outside an operation's run\": expected the request-validator form, got \
             {outside:?}"
    );
}
