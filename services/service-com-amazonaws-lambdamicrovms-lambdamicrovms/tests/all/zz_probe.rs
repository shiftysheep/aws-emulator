// SPDX-License-Identifier: CC0-1.0

//! The `imageVersion` label rule as the predicate every call addressed at a version takes
//! states it, driven directly rather than over the wire.
//!
//! RULE: a MicroVM image version NAMES a generation as a decimal count, so a label is an
//! ADDRESS exactly when every dot-separated component written as a decimal run carries a
//! number this service can hold; a run past that count names a generation this API can
//! never address. The wire half of the rule — which status, shape and sentence each side of
//! that bound is answered with — is `version_label_constraints`'; this suite pins the bound
//! itself over a set of labels, so the two cannot drift.

use service_com_amazonaws_lambdamicrovms_lambdamicrovms::state::{
    is_holdable_image_version, FIRST_IMAGE_VERSION,
};

/// The widest `imageVersion` label the member's own `@length` maximum admits
/// (`NonBlankString`, `@length(1..2048)`), so a row AT that width is one the request
/// boundary still hands to a handler.
const MAX_LABEL_LENGTH: usize = 2048;

/// RULE: the bound is the generation NUMBER a component carries, not the width it is
/// written at — leading zeros carry no value, and a component that is no decimal run
/// carries no number to be out of range.
#[test]
fn a_label_is_an_address_exactly_when_its_decimal_runs_are_generations_it_can_hold() {
    let widest = u64::MAX.to_string();
    let past = format!("{widest}0");
    // Rows span the class the rule generalises over: the generation this service mints, a
    // one-component label, the widest generation in either half, a run of zeros at the
    // width the member admits, a label whose components are no decimal runs at all — and
    // the same numbers one place past the count, at either position.
    let rows: Vec<(&str, String, bool)> = vec![
        ("the generation this service mints", FIRST_IMAGE_VERSION.to_string(), true),
        ("a bare generation counter", "12".to_string(), true),
        ("the widest generation", widest.clone(), true),
        ("the widest generation as the major", format!("{widest}.0"), true),
        ("the widest generation as the minor", format!("1.{widest}"), true),
        (
            "a run of zeros at the width the member admits",
            "0".repeat(MAX_LABEL_LENGTH),
            true,
        ),
        (
            "a minor whose leading zeros run to the width the member admits",
            format!("1.{}9", "0".repeat(MAX_LABEL_LENGTH - 3)),
            true,
        ),
        ("a word that is no version at all", "latest".to_string(), true),
        ("a major that is not decimal", "v1.0".to_string(), true),
        ("a signed major", "-1.0".to_string(), true),
        ("a major with an empty minor", "1.".to_string(), true),
        ("one place past the widest generation", past.clone(), false),
        ("a major past the widest generation", format!("{past}.0"), false),
        ("a minor past the widest generation", format!("1.{past}"), false),
        (
            "a run of digits at the width the member admits",
            "1".repeat(MAX_LABEL_LENGTH),
            false,
        ),
    ];

    for (case, label, holdable) in rows {
        let actual = is_holdable_image_version(&label);
        assert_eq!(
            actual,
            holdable,
            "case {case:?}: expected holdable={holdable}, got {actual} for a label of {} \
             characters",
            label.chars().count()
        );
    }
}
