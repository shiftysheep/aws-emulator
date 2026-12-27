// SPDX-License-Identifier: CC0-1.0

//! The blocks `Fn::Cidr` produces at each published bound of its own two numeric parameters,
//! end to end over the awsQuery wire.
//!
//! RULE: "Fn::Cidr returns an array of CIDR address blocks" — exactly `count` of them, carved
//! out of `ipBlock` in order, each with `cidrBits` subnet bits, which for a block of that
//! family is a prefix of the address size less those bits ("specifying a value of 8 for this
//! parameter will create a CIDR with a mask of /24"). Its own documentation fixes what each
//! parameter may be: "count: the number of CIDRs to generate. Valid range is between 1 and 256"
//! and "cidrBits: the number of subnet bits for the CIDR … Valid range is between 1 and 128".
//!
//! Why a client cares: a networking template computes every subnet's block with this call, so a
//! deployment that carved a different number of blocks, or blocks of a different size, hands
//! Amazon EC2 subnets the template did not ask for.
//!
//! The rows span what the rule generalises over: each published BOUND of each range (a count of
//! 1 and of 256, and 1 and 128 subnet bits), both address families, a count in between, and a
//! block whose own prefix is the widest and the narrowest the family has. Each row reads the
//! WHOLE list and its first and last element, so what is asserted is how many blocks the call
//! produced and which they are, rather than that it produced something.
//!
//! The IPv6 rows assert each block's SIZE rather than its text: how an IPv6 address is written
//! out is a separate rule, pinned by the suites that own it.
//!
//! Nothing here waits out a span: each stack is polled to its terminal status.

use serde_json::json;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::stack_lifecycle::{create_stack, output_value, router, settled_stack, xml_text};

/// One row: the call a template states, and what it must resolve to.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The three arguments the call states, in the order the function takes them.
    block: &'static str,
    count: usize,
    cidr_bits: u32,
    /// The prefix every block the call produces carries, which is the address size of the
    /// block's family less its subnet bits.
    prefix: u32,
    /// The first and the last block the call must produce, where the row asserts their text.
    first: Option<&'static str>,
    last: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "one block, the low bound of the count's range",
        stack: "cidr-one-block",
        block: "10.0.0.0/16",
        count: 1,
        cidr_bits: 8,
        prefix: 24,
        first: Some("10.0.0.0/24"),
        last: Some("10.0.0.0/24"),
    },
    Row {
        case: "256 blocks, the high bound of the count's range",
        stack: "cidr-256-blocks",
        block: "10.0.0.0/16",
        count: 256,
        cidr_bits: 8,
        prefix: 24,
        first: Some("10.0.0.0/24"),
        last: Some("10.0.255.0/24"),
    },
    Row {
        case: "three blocks, a count between the bounds",
        stack: "cidr-three-blocks",
        block: "192.168.0.0/16",
        count: 3,
        cidr_bits: 4,
        prefix: 28,
        first: Some("192.168.0.0/28"),
        last: Some("192.168.0.32/28"),
    },
    Row {
        case: "one subnet bit, the low bound of that range",
        stack: "cidr-one-subnet-bit",
        block: "10.1.0.0/16",
        count: 2,
        cidr_bits: 1,
        prefix: 31,
        first: Some("10.1.0.0/31"),
        last: Some("10.1.0.2/31"),
    },
    Row {
        case: "the whole IPv4 block, carved into itself",
        stack: "cidr-whole-ipv4-block",
        block: "10.2.0.0/16",
        count: 1,
        cidr_bits: 16,
        prefix: 16,
        first: Some("10.2.0.0/16"),
        last: Some("10.2.0.0/16"),
    },
    Row {
        case: "two IPv6 blocks of a /32",
        stack: "cidr-two-ipv6-blocks",
        block: "2001:db8::/32",
        count: 2,
        cidr_bits: 64,
        prefix: 64,
        first: None,
        last: None,
    },
    Row {
        case: "128 subnet bits, the high bound of that range, over the whole IPv6 space",
        stack: "cidr-ipv6-high-bound",
        block: "::/0",
        count: 1,
        cidr_bits: 128,
        prefix: 0,
        first: None,
        last: None,
    },
];

/// The template one row deploys: the call's whole list and its first and last element, read as
/// the stack's own outputs — which is where a networking template reads the blocks it computed.
fn template(row: &Row) -> String {
    let call = json!({"Fn::Cidr": [row.block, row.count, row.cidr_bits]});
    json!({
        "Resources": {
            "Topic": {
                "Type": "AWS::SNS::Topic",
                "Properties": {"DisplayName": {"Fn::Select": [0, call.clone()]}},
            },
        },
        "Outputs": {
            "Blocks": {"Value": {"Fn::Join": [",", call.clone()]}},
            "First": {"Value": {"Fn::Select": [0, call.clone()]}},
            "Last": {"Value": {"Fn::Select": [row.count - 1, call]}},
        },
    })
    .to_string()
}

#[tokio::test]
async fn a_cidr_call_carves_the_blocks_its_parameters_ask_for() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (code, body) = create_stack(&router, row.stack, &template(row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the create to complete, got {settled}"
        );

        // The WHOLE list the call produced, read off the output that joined it.
        let joined = output_value(&settled, "Blocks").unwrap_or_default();
        let blocks: Vec<&str> = joined.split(',').filter(|part| !part.is_empty()).collect();
        assert_eq!(
            blocks.len(),
            row.count,
            "case {case:?}: expected {} block(s), got {blocks:?}",
            row.count
        );
        // ...each of the size the subnet bits ask for.
        let expected_suffix = format!("/{}", row.prefix);
        assert!(
            blocks.iter().all(|block| block.ends_with(&expected_suffix)),
            "case {case:?}: expected every block to carry {expected_suffix:?}, got {blocks:?}"
        );
        // ...and the elements an expression reads by index are that list's own first and last.
        assert_eq!(
            output_value(&settled, "First").as_deref(),
            blocks.first().copied(),
            "case {case:?}: expected the first element of {blocks:?}, got {settled}"
        );
        assert_eq!(
            output_value(&settled, "Last").as_deref(),
            blocks.last().copied(),
            "case {case:?}: expected the last element of {blocks:?}, got {settled}"
        );
        if let Some(first) = row.first {
            assert_eq!(
                blocks.first().copied(),
                Some(first),
                "case {case:?}: expected the block at the start of the range, got {blocks:?}"
            );
        }
        if let Some(last) = row.last {
            assert_eq!(
                blocks.last().copied(),
                Some(last),
                "case {case:?}: expected the block at the end of the range, got {blocks:?}"
            );
        }
    }
}
