// SPDX-License-Identifier: CC0-1.0

//! Why this service would refuse a LOG GROUP IDENTIFIER — a value naming a log group by its
//! name or by its ARN — submitted at the member a read names the groups it reports on by.
//!
//! Published for a CALLER acting on an account's behalf: another emulated service's resource
//! handler reaches a log group by making a call of this service's own, so what that caller
//! reports for an identifier this service would not take is this service's own refusal of the
//! call, rather than a domain or a wording restated elsewhere. The sibling of
//! [`crate::state::log_group_name_member_refusal`], for the OTHER shape a reference to a group
//! can arrive as: a member carrying a NAME targets `LogGroupName`, while a member carrying a
//! name-OR-ARN targets `LogGroupIdentifier`, whose domain is wider — every character an ARN is
//! built from, and 2048 of them.
//!
//! The members that carry one are COLLECTIONS (`logGroupIdentifiers`), and this service states
//! a constraint its ELEMENTS broke once at the collection member, with the element shape's
//! WHOLE declared set nested inside it ([`crate::service`]'s reading of that set off the
//! model). So the refusal here is worded through exactly that path: an identifier outside the
//! shape reads the same whether the framework's validating walk refused it or a caller asked
//! this module first.

/// The characters `LogGroupIdentifier`'s `@pattern` admits
/// (`smithy_query(query="shape",shape="LogGroupIdentifier")`, `^[\w#+=/:,.@-]*$`): the word
/// characters an identifier is built from, plus the punctuation an ARN and a path-shaped log
/// group name carry. The wildcard a group's own `Arn` scopes its events with (`:*`) is NOT one
/// of them, which is what makes that ARN a value no member of this shape takes.
fn is_identifier_char(character: char) -> bool {
    character.is_ascii_alphanumeric()
        || matches!(
            character,
            '_' | '#' | '+' | '=' | '/' | ':' | ',' | '.' | '@' | '-'
        )
}

/// The `@length` bounds the model declares on `LogGroupIdentifier` (1..2048): the fewest and
/// the most characters such an identifier may carry.
const IDENTIFIER_LENGTH: (usize, usize) = (1, 2048);

/// Whether `value` is an identifier the `LogGroupIdentifier` shape admits: inside the bounds
/// it declares and built from the characters its class admits.
pub fn is_log_group_identifier(value: &str) -> bool {
    let characters = value.chars().count();
    characters >= IDENTIFIER_LENGTH.0
        && characters <= IDENTIFIER_LENGTH.1
        && value.chars().all(is_identifier_char)
}

/// Why this service would refuse `value` submitted as one element of the collection member
/// `collection` of `operation` — a member whose elements are log group identifiers — or `None`
/// for a value that member's element shape admits.
///
/// The message is the whole refusal such a request is answered with: this service's clause at
/// the COLLECTION member, carrying the element shape's whole declared set, inside the envelope
/// every validation refusal of this service is worded in. `None` for an operation or a member
/// this service's model declares no element constraint set for, which is a reading this module
/// states nothing by.
pub fn log_group_identifier_member_refusal(
    operation: &str,
    collection: &str,
    value: &str,
) -> Option<String> {
    if is_log_group_identifier(value) {
        return None;
    }
    crate::service::element_set_message(operation, collection)
}

#[cfg(test)]
mod tests {
    use super::{is_log_group_identifier, log_group_identifier_member_refusal};

    /// The member of the group listing that takes a name or an ARN, and the operation that
    /// declares it — the pair a caller reaching a group through that read submits one on.
    const COLLECTION: &str = "logGroupIdentifiers";
    const OPERATION: &str = "DescribeLogGroups";

    /// The set `LogGroupIdentifier` declares is the set this reading admits, and a value
    /// outside it is refused with the clause stating that whole set.
    ///
    /// Source: the shape itself (`@length` 1..2048, `@pattern ^[\w#+=/:,.@-]*$`) — the rows are
    /// values inside and outside each of its three constraints.
    #[test]
    fn an_identifier_outside_the_shape_is_refused_with_the_element_set() {
        let expected = format!(
            "1 validation error detected: Value at '{COLLECTION}' failed to satisfy constraint: \
             Member must satisfy constraint: [Member must have length less than or equal to \
             2048, Member must have length greater than or equal to 1, Member must satisfy \
             regular expression pattern: {}]",
            r"[\w#+=/:,.@-]*"
        );
        // Admitted: a bare name, a path-shaped name, an ARN naming a group, and one of exactly
        // the most characters the shape admits.
        for admitted in [
            "orders-v1".to_string(),
            "/aws/lambda/orders.v1#a".to_string(),
            "arn:aws:logs:us-west-2:000000000000:log-group:orders-v1".to_string(),
            "a".repeat(2048),
        ] {
            assert!(
                is_log_group_identifier(&admitted),
                "case {admitted:?}: expected the shape to admit it"
            );
            let refused = log_group_identifier_member_refusal(OPERATION, COLLECTION, &admitted);
            assert_eq!(
                refused, None,
                "case {admitted:?}: expected no refusal, got {refused:?}"
            );
        }
        // Refused with that very set: the group ARN that scopes its events with a wildcard, a
        // value carrying a space, the empty value, and one character past the maximum.
        for outside in [
            "arn:aws:logs:us-west-2:000000000000:log-group:orders-v1:*".to_string(),
            "orders v1".to_string(),
            String::new(),
            "a".repeat(2049),
        ] {
            let refused = log_group_identifier_member_refusal(OPERATION, COLLECTION, &outside);
            assert_eq!(
                refused.as_deref(),
                Some(expected.as_str()),
                "case {outside:?}: expected {expected:?}, got {refused:?}"
            );
        }
    }
}
