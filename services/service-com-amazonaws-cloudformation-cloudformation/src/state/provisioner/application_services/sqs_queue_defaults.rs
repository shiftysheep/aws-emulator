// SPDX-License-Identifier: CC0-1.0

//! What a property an update of an `AWS::SQS::Queue` NO LONGER declares is put back to.
//!
//! ## The rule this module implements
//!
//! CloudFormation deploys the declaration it is given, whole: a property a new revision stops
//! declaring is one the resource must stop carrying, so the owning service is asked to put that
//! property back to the value a resource created WITHOUT it would have. For a queue every
//! property but its name and its tags is one of the queue's own attributes
//! ([`super::queue_attributes`]), and that value is therefore the attribute's own documented
//! default — the value `CreateQueue` materialises for a request that names none.
//!
//! The defaults are not restated here: they are read off the attribute catalogue the OWNING
//! service keeps, which is the same catalogue its `CreateQueue` materialises a default from and
//! its `SetQueueAttributes` validates a value against
//! (`service_com_amazonaws_sqs_amazonsqs::state::SETTABLE_ATTRIBUTES`, whose rows carry each
//! attribute's documented default and the form it accepts). So this module and Amazon SQS cannot
//! disagree about what a queue created without a property carries, exactly as the IAM path
//! default is read from the crate that owns it ([`super::DEFAULT_IAM_PATH`]).
//!
//! Two kinds of attribute have no documented default and are still reset, because the owning
//! service publishes a value that REMOVES them: an attribute "whose form admits text of any
//! length" — the policy documents and the key id — is removed "by setting it to an empty
//! string", which is the value [`super::NO_POLICY`] already names for the one a policy resource
//! writes.
//!
//! What is left is an attribute whose documentation gives no default and whose form admits no
//! empty value (a published value set, a boolean, a number): there is no value to ask Amazon SQS
//! for, so such a property is the one case the update still reports as a reset this emulator
//! does not make ([`super::update_queue`]) rather than guessing one.
//!
//! ## Bounds
//!
//! One lookup in that fixed catalogue per dropped property, so the work is the declaration's own
//! property count.

use super::*;

/// The value Amazon SQS puts the attribute `name` back to for a queue that does not declare it:
/// its documented default, or the empty value that removes an attribute whose form admits text
/// of any length; `None` for an attribute no call of that service can be asked to reset.
///
/// A CREATE-ONLY attribute is `None` as well ("You can provide this attribute only during queue
/// creation"): a declaration that stops stating one asks for a different queue, which
/// CloudFormation REPLACES rather than resetting anything
/// ([`crate::state::template::replacement_properties`]), so no update ever reaches it. An
/// attribute Amazon SQS does not publish at all is `None` too — the owning service's own
/// validation is what judges a property the type does not have.
pub(super) fn restored_default(name: &str) -> Option<&'static str> {
    use ::service_com_amazonaws_sqs_amazonsqs::state::{settable_attribute, AttributeKind};

    let spec = settable_attribute(name)?;
    if spec.create_only {
        return None;
    }
    if let Some(documented) = spec.default {
        return Some(documented);
    }
    match spec.kind {
        AttributeKind::Json | AttributeKind::Text => Some(NO_POLICY),
        _ => None,
    }
}

/// The value a queue that Amazon SQS reports NO value for the attribute `name` carries, for the
/// attributes whose absence is a value at all; `None` for every other attribute.
///
/// The same fact [`restored_default`] reads from the other side. An attribute "whose form admits
/// text of any length" is removed by "setting it to an empty string", which that service stores
/// as the attribute's ABSENCE — so a queue its read reports no such attribute for is a queue
/// carrying the empty value, and that is what a reader of the queue's configuration reports for
/// it ([`super::describe_queue`], so a declared policy or dead-letter configuration REMOVED
/// outside the stack is a difference rather than a property nothing says anything about).
///
/// Every other attribute's absence says nothing of the kind: a number, a boolean or a published
/// value set has no empty value, and `CreateQueue` materialises the documented default for the
/// ones that have one, so a read that reports none of them is a read that models the attribute
/// differently rather than a queue that lacks it.
pub(super) fn absent_attribute_value(name: &str) -> Option<&'static str> {
    use ::service_com_amazonaws_sqs_amazonsqs::state::{settable_attribute, AttributeKind};

    let spec = settable_attribute(name)?;
    matches!(spec.kind, AttributeKind::Json | AttributeKind::Text).then_some(NO_POLICY)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a property an update stops declaring goes back to the attribute's own documented
    /// default, or to the empty value that removes an attribute whose form admits text of any
    /// length; an attribute with neither is not reset at all.
    ///
    /// The rows span what the rule generalises over: the attribute FORMS (a number, a boolean,
    /// a published value set, a JSON document, opaque text), an attribute whose default this
    /// emulator's SQS materialises at create and one it does not, the create-only designator,
    /// and a name Amazon SQS publishes no attribute for. The expected values are the ones that
    /// service's own catalogue carries, which is where `CreateQueue` reads them from.
    #[test]
    fn a_dropped_attribute_goes_back_to_the_value_a_queue_without_it_carries() {
        // (case, the attribute, the value an update puts it back to)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the visibility timeout, whose documented default is 30 seconds",
                "VisibilityTimeout",
                Some("30"),
            ),
            (
                "the delay, whose documented default is no delay",
                "DelaySeconds",
                Some("0"),
            ),
            (
                "the retention period, whose documented default is four days",
                "MessageRetentionPeriod",
                Some("345600"),
            ),
            (
                "the maximum message size, whose documented default is one mebibyte",
                "MaximumMessageSize",
                Some("1048576"),
            ),
            (
                "the receive wait, whose documented default is no wait",
                "ReceiveMessageWaitTimeSeconds",
                Some("0"),
            ),
            (
                "content-based deduplication, a boolean with a documented default",
                "ContentBasedDeduplication",
                Some("false"),
            ),
            (
                "the dead-letter configuration, a JSON document removed by the empty value",
                "RedrivePolicy",
                Some(""),
            ),
            (
                "the redrive permission, the other JSON document",
                "RedriveAllowPolicy",
                Some(""),
            ),
            (
                "the access policy, the document a policy resource writes",
                "Policy",
                Some(""),
            ),
            (
                "the KMS key id, opaque text removed by the empty value",
                "KmsMasterKeyId",
                Some(""),
            ),
            (
                "the data key reuse period, a number that service stores no default for",
                "KmsDataKeyReusePeriodSeconds",
                None,
            ),
            (
                "the deduplication scope, a published value set defaulting to the queue level",
                "DeduplicationScope",
                Some("queue"),
            ),
            (
                "the throughput limit, the other published value set, defaulting per queue",
                "FifoThroughputLimit",
                Some("perQueue"),
            ),
            (
                "the FIFO designator, which only a create may supply",
                "FifoQueue",
                None,
            ),
            (
                "a name Amazon SQS publishes no attribute for",
                "QueueName",
                None,
            ),
        ];
        for (case, attribute, expected) in rows {
            let restored = restored_default(attribute);
            assert_eq!(
                restored, *expected,
                "case {case:?}: expected {attribute} to be reset to {expected:?}, got \
                 {restored:?}"
            );
        }
    }

    /// RULE: the attributes whose ABSENCE from a queue's reported configuration is a value are
    /// exactly the ones whose form admits text of any length — the ones a caller removes by
    /// setting them to the empty string — and that value is the empty one.
    ///
    /// The rows span the same forms as the table above: both policy documents, the opaque text
    /// attribute, a number, a boolean, a published value set, the create-only designator and a
    /// name that is no attribute at all.
    #[test]
    fn only_an_attribute_removed_by_the_empty_value_reads_as_absent() {
        // (case, the attribute, the value its absence stands for)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the dead-letter configuration, a JSON document",
                "RedrivePolicy",
                Some(""),
            ),
            (
                "the redrive permission, the other JSON document",
                "RedriveAllowPolicy",
                Some(""),
            ),
            ("the access policy", "Policy", Some("")),
            ("the KMS key id, opaque text", "KmsMasterKeyId", Some("")),
            ("the visibility timeout, a number", "VisibilityTimeout", None),
            (
                "content-based deduplication, a boolean",
                "ContentBasedDeduplication",
                None,
            ),
            (
                "the deduplication scope, a published value set",
                "DeduplicationScope",
                None,
            ),
            ("the FIFO designator", "FifoQueue", None),
            ("a name that is no attribute", "QueueName", None),
        ];
        for (case, attribute, expected) in rows {
            let absent = absent_attribute_value(attribute);
            assert_eq!(
                absent, *expected,
                "case {case:?}: expected the absence of {attribute} to stand for {expected:?}, \
                 got {absent:?}"
            );
        }
    }
}
