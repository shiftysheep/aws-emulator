// SPDX-License-Identifier: CC0-1.0

//! What a `ResourceIdentifier` that resolves to no resource of this endpoint earns, over the
//! forms such a value can take.

use super::*;
use smithy_server_runtime::OperationError;

/// What a row expects of the refusal its value earns — the status, the wire code and the
/// sentence a client reads, written out here rather than read off the code under test.
#[derive(Debug, Clone, Copy)]
enum Expected {
    /// The LOOKUP MISS: the value parsed as an Amazon RDS resource ARN, so the resource it
    /// addressed is what is missing. Carries the resource identifier the sentence must name.
    NotFound(&'static str),
    /// The UNUSABLE VALUE: no Amazon RDS resource ARN at all, so no lookup could be made from
    /// it. The sentence echoes the value whole.
    InvalidResourceName,
}

/// The rows span what the rule generalises over: the ARN resource types that carry a pending
/// maintenance action and the ones that carry none, the fields around that type (partition,
/// Region, account), the length and the shape of the identifier it carries, and the forms that
/// are no Amazon RDS resource ARN at all.
fn rows() -> Vec<(&'static str, String, Expected)> {
    vec![
        (
            "a DB instance ARN of this Region and account",
            "arn:aws:rds:us-west-2:000000000000:db:orders-1".to_string(),
            Expected::NotFound("orders-1"),
        ),
        (
            "a DB cluster ARN",
            "arn:aws:rds:us-west-2:000000000000:cluster:orders-cluster".to_string(),
            Expected::NotFound("orders-cluster"),
        ),
        (
            "a DB instance ARN of another Region and account",
            "arn:aws:rds:eu-west-1:210987654321:db:orders-1".to_string(),
            Expected::NotFound("orders-1"),
        ),
        (
            "a DB cluster ARN of the China partition",
            "arn:aws-cn:rds:cn-north-1:000000000000:cluster:orders-cluster".to_string(),
            Expected::NotFound("orders-cluster"),
        ),
        (
            "a DB instance ARN of a GovCloud partition",
            "arn:aws-us-gov:rds:us-gov-west-1:000000000000:db:orders-gov".to_string(),
            Expected::NotFound("orders-gov"),
        ),
        (
            "a DB snapshot ARN, a resource type that carries no maintenance action",
            "arn:aws:rds:us-west-2:000000000000:snapshot:orders-snap".to_string(),
            Expected::NotFound("orders-snap"),
        ),
        (
            "a DB proxy ARN, which carries none either",
            "arn:aws:rds:us-west-2:000000000000:db-proxy:orders-proxy".to_string(),
            Expected::NotFound("orders-proxy"),
        ),
        (
            "a one-character identifier",
            "arn:aws:rds:us-west-2:000000000000:db:o".to_string(),
            Expected::NotFound("o"),
        ),
        (
            "an identifier as long as DBInstanceIdentifier admits",
            format!("arn:aws:rds:us-west-2:000000000000:db:o{}", "0".repeat(62)),
            // "1 to 63 letters, numbers, or hyphens"
            // (`smithy_query(query="doc",shape="CreateDBInstanceMessage",
            // member="DBInstanceIdentifier")`).
            Expected::NotFound(
                "o00000000000000000000000000000000000000000000000000000000000000",
            ),
        ),
        (
            "another vendor's cluster ARN",
            "arn:aws:redshift:us-west-2:000000000000:cluster:orders-cluster".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "another vendor's ARN",
            "arn:aws:ec2:us-west-2:000000000000:instance:i-0a1b2c3d4e5f60718".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "a DB instance ARN carrying no identifier",
            "arn:aws:rds:us-west-2:000000000000:db:".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "a DB cluster ARN carrying no identifier",
            "arn:aws:rds:us-west-2:000000000000:cluster:".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "a resource field carrying no resource type at all",
            "arn:aws:rds:us-west-2:000000000000:cluster".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "an ARN whose account field is no account id",
            "arn:aws:rds:us-west-2:not-an-account:db:orders-1".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "a bare DB instance identifier",
            "orders-1".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            // Surrounding whitespace is not part of the ARN a lookup is made from, so a padded
            // ARN addresses the resource it names …
            "a DB instance ARN padded with whitespace",
            "  arn:aws:rds:us-west-2:000000000000:db:orders-1 ".to_string(),
            Expected::NotFound("orders-1"),
        ),
        (
            // … while a padded value that is no ARN is echoed whole, as the caller spelled it.
            "a bare identifier padded with whitespace",
            "  orders-1 ".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "a bare DB cluster name",
            "orders-cluster".to_string(),
            Expected::InvalidResourceName,
        ),
        (
            "no value at all",
            String::new(),
            Expected::InvalidResourceName,
        ),
    ]
}

/// RULE: a `ResourceIdentifier` that resolves to nothing is answered by whether it ADDRESSES a
/// resource at all — an Amazon RDS resource ARN that names no record of this store is the
/// modelled `ResourceNotFoundFault` (HTTP 404, wire code `ResourceNotFoundFault`) reporting
/// `Resource not found: ` and the identifier the ARN carried, while a value that is no such ARN
/// is `InvalidParameterValue` (HTTP 400) echoing the value whole.
///
/// The status and the code are what a client branches on, so they are read off the error channel
/// the handler returns exactly as the framework's error tail reads them: the awsQuery code where
/// the model declares one, the shape name otherwise.
#[test]
fn each_unresolved_value_earns_the_refusal_its_form_addresses() {
    for (case, value, expected) in rows() {
        let error = unresolved(&value);
        let (status, code, message) = match expected {
            Expected::NotFound(identifier) => {
                (404, "ResourceNotFoundFault", format!("Resource not found: {identifier}"))
            }
            Expected::InvalidResourceName => (
                400,
                "InvalidParameterValue",
                format!("Invalid resource name: {value}"),
            ),
        };
        assert_eq!(
            error.http_status(),
            status,
            "case {case:?}: expected HTTP {status} for {value:?}, got {}",
            error.http_status()
        );
        let rendered = error
            .query_error_code()
            .unwrap_or_else(|| error.shape_name());
        assert_eq!(
            rendered, code,
            "case {case:?}: expected the wire code {code:?} for {value:?}, got {rendered:?}"
        );
        let carried = format!("{error:?}");
        assert!(
            carried.contains(message.as_str()),
            "case {case:?}: expected the refusal to carry {message:?}, got {carried:?}"
        );
        // A lookup miss reports the RESOURCE, by the identifier the ARN carried, and never the
        // whole value; an unusable value is the other way round.
        let shrunk_or_echoed = match expected {
            Expected::NotFound(_) => format!("Resource not found: {value}"),
            Expected::InvalidResourceName => "Resource not found: ".to_string(),
        };
        assert!(
            !carried.contains(shrunk_or_echoed.as_str()),
            "case {case:?}: expected the refusal not to carry {shrunk_or_echoed:?}, got \
             {carried:?}"
        );
    }
}

/// RULE, stated over the sentence alone: the fixed text of a lookup miss is `Resource not
/// found: ` and its variable part is the resource identifier, so nothing of one recorded run is
/// baked into it.
#[test]
fn the_not_found_sentence_names_the_identifier_it_is_given() {
    for identifier in [
        "orders-1",
        "orders-cluster",
        "o",
        "UPPER-Case-Name",
        "name.with.dots",
    ] {
        let message = resource_not_found_message(identifier);
        assert_eq!(
            message,
            format!("Resource not found: {identifier}"),
            "case {identifier:?}: expected the fixed text and the identifier, got {message:?}"
        );
    }
}
