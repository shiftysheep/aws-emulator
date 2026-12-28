// SPDX-License-Identifier: CC0-1.0

//! The subnets an enrichment places a private address in: a fact this service RESOLVES
//! rather than holds.
//!
//! A subnet is not a resource of this service — it is Amazon EC2's. An import file
//! enrichment answers, per server row, which subnet the private address that row asks for
//! falls inside, so it has to know which subnets the account HAS in the Region the request
//! was signed for, and Amazon EC2 is the one answer to that: a subnet of the account is one
//! EC2 holds, and nothing outside EC2 mints, derives or stores a subnet id
//! (`service_common::network` states the contract for every service that places a resource in
//! a subnet).
//!
//! EC2 is reached the way any emulated service reaches another, over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so this crate names no other
//! service's crate and nothing leaves the process: the callback IS the transport, so asking
//! EC2 opens no socket and resolves no host name — the endpoint URL below only tells the SDK
//! which service and Region the question is for, and the Region is read as a Region LABEL
//! first, so a caller-supplied value can never re-point that authority. Nothing is cached and
//! nothing is stored here: a subnet created a moment ago is placed in at once, and one that
//! was deleted stops being placed in at once.
//!
//! A hop that could NOT be made at all — an emulator with no EC2 mounted, an answer this
//! emulator could not read — is this service failing to ask rather than EC2 reporting that
//! the account holds no subnet, so it places nothing: every row then carries the remark that
//! no subnet covers its address, which is also what a real account with no matching subnet
//! gets, and no subnet id is reported for a subnet nothing confirmed.

use std::net::IpAddr;

/// One subnet of the account, as EC2 reported it: its id and the blocks it covers.
///
/// Both read off EC2's own answer, never built from the request or the Region.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountSubnet {
    /// The `subnetId` EC2 minted.
    pub subnet_id: String,
    /// The CIDR blocks the subnet covers: its IPv4 block and every associated IPv6 block.
    pub cidr_blocks: Vec<String>,
}

/// Every subnet Amazon EC2 holds for this account in `region`, in the order it reported them.
///
/// Empty for a hop that could not be made (see the module docs) — which is why this answers a
/// list rather than an outcome: a caller that got no subnets places nothing, exactly as it
/// does for an account that holds no subnet covering an address.
///
/// Call it with NO state guard held — it awaits.
pub async fn account_subnets(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
) -> Vec<AccountSubnet> {
    // The Region reaches the endpoint URL's authority, so a value that is not a Region LABEL
    // is no address to ask at and nothing is asked of EC2 for it.
    let Some(label) = ::service_common::arn::region_label(region) else {
        return Vec::new();
    };
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .http_client(ctx.callback().http_client())
        .credentials_provider(ctx.callback().aws_credentials_provider())
        .region(::aws_sdk_ec2::config::Region::new(label.to_string()))
        .endpoint_url(format!("https://ec2.{label}.amazonaws.com"))
        // The transport is in-process, so there is nothing to retry, time out or watch for a
        // stalled stream, and the identity the callback hands over is used directly.
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    let answer = ::aws_sdk_ec2::Client::from_conf(config)
        .describe_subnets()
        .send()
        .await;
    let output = match answer {
        Ok(output) => output,
        Err(error) => {
            // At `warn`: a deployment where this hop fails is one where no address is placed
            // in a subnet at all, which is worth seeing, and it IS why none was.
            ::tracing::warn!(
                %region,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the account's subnets could not be resolved against EC2"
            );
            return Vec::new();
        }
    };
    output
        .subnets()
        .iter()
        .filter_map(|subnet| {
            let subnet_id = subnet.subnet_id()?.to_string();
            let mut cidr_blocks: Vec<String> =
                subnet.cidr_block().map(str::to_string).into_iter().collect();
            cidr_blocks.extend(
                subnet
                    .ipv6_cidr_block_association_set()
                    .iter()
                    .filter_map(|association| association.ipv6_cidr_block())
                    .map(str::to_string),
            );
            Some(AccountSubnet {
                subnet_id,
                cidr_blocks,
            })
        })
        .collect()
}

/// The id of the first subnet of `subnets` whose blocks cover `address`, or `None` when no
/// subnet does — including for text that is no IP address at all.
///
/// First in the order EC2 reported them, so two subnets whose blocks overlap resolve the same
/// way for every row of one file.
pub fn subnet_covering<'a>(subnets: &'a [AccountSubnet], address: &str) -> Option<&'a str> {
    let address: IpAddr = address.trim().parse().ok()?;
    subnets
        .iter()
        .find(|subnet| {
            subnet
                .cidr_blocks
                .iter()
                .any(|block| block_covers(block, address))
        })
        .map(|subnet| subnet.subnet_id.as_str())
}

/// Whether the CIDR block `block` covers `address`.
///
/// The block is read by the maintained reader of that notation (`ipnet`, which this workspace
/// already depends on) rather than by a second hand-written one, so `false` is the answer for
/// text that is no CIDR block, for a prefix length wider than the address, and for a v4
/// address against a v6 block or the other way round.
fn block_covers(block: &str, address: IpAddr) -> bool {
    block
        .trim()
        .parse::<::ipnet::IpNet>()
        .is_ok_and(|block| block.contains(&address))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The subnets the rows below are placed against: one IPv4 block per subnet, plus one
    /// subnet that also carries an IPv6 block, in the form EC2 reports them.
    fn subnets() -> Vec<AccountSubnet> {
        vec![
            AccountSubnet {
                subnet_id: "subnet-0000000000000000a".to_string(),
                cidr_blocks: vec!["172.31.0.0/20".to_string()],
            },
            AccountSubnet {
                subnet_id: "subnet-0000000000000000b".to_string(),
                cidr_blocks: vec![
                    "10.0.128.0/26".to_string(),
                    "2600:1f14:abcd:1200::/64".to_string(),
                ],
            },
        ]
    }

    /// RULE: an address is placed in the subnet whose block covers it, and in none when no
    /// block does — whatever the prefix length, and whichever kind of address it is.
    ///
    /// The rows span what the placement generalises over: an address inside a block, the
    /// block's own first and last address, one just outside each end, a prefix length that is
    /// not a whole number of octets, an IPv6 address, and the forms that are no address.
    #[test]
    fn an_address_is_placed_in_the_subnet_whose_block_covers_it() {
        let subnets = subnets();
        let cases: &[(&str, &str, Option<&str>)] = &[
            ("inside the first block", "172.31.4.9", Some("subnet-0000000000000000a")),
            ("the first block's own first address", "172.31.0.0", Some("subnet-0000000000000000a")),
            ("the first block's last address", "172.31.15.255", Some("subnet-0000000000000000a")),
            ("one past the first block", "172.31.16.0", None),
            ("one below the first block", "172.30.255.255", None),
            ("inside a block of 26 bits", "10.0.128.40", Some("subnet-0000000000000000b")),
            ("the last address of that block", "10.0.128.63", Some("subnet-0000000000000000b")),
            ("one past that block", "10.0.128.64", None),
            ("an address no block covers", "192.168.4.9", None),
            (
                "an IPv6 address inside the associated block",
                "2600:1f14:abcd:1200::7",
                Some("subnet-0000000000000000b"),
            ),
            ("an IPv6 address outside it", "2600:1f14:abcd:1300::7", None),
            ("a padded address", "  172.31.4.9  ", Some("subnet-0000000000000000a")),
            ("text that is no address", "web-1", None),
            ("an octet past what an octet holds", "172.31.4.256", None),
            ("an address with a prefix length", "172.31.4.9/32", None),
            ("empty", "", None),
        ];
        for (case, address, expected) in cases {
            let actual = subnet_covering(&subnets, address);
            assert_eq!(
                actual, *expected,
                "case {case:?} ({address:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a block that is no CIDR block covers nothing, so a subnet EC2 reported an
    /// unreadable block for places no address.
    #[test]
    fn a_block_that_is_no_cidr_block_covers_nothing() {
        let address: IpAddr = "10.0.0.1".parse().expect("the address reads");
        for (case, block) in [
            ("no prefix length", "10.0.0.0"),
            ("a prefix length that is no number", "10.0.0.0/twenty"),
            ("a prefix length wider than the address", "10.0.0.0/33"),
            ("a network that is no address", "ten.0.0.0/8"),
            ("empty", ""),
        ] {
            assert!(
                !block_covers(block, address),
                "case {case:?} ({block:?}): expected {address} to be covered by nothing"
            );
        }
        assert!(
            block_covers("10.0.0.0/8", address),
            "case \"a block that is one\": expected {address} to be covered by 10.0.0.0/8"
        );
    }

    /// RULE: a subnet with no block at all covers nothing, and the first subnet that covers
    /// an address is the one it is placed in.
    #[test]
    fn the_first_covering_subnet_is_the_one_placed_in() {
        let overlapping = vec![
            AccountSubnet {
                subnet_id: "subnet-0000000000000000c".to_string(),
                cidr_blocks: Vec::new(),
            },
            AccountSubnet {
                subnet_id: "subnet-0000000000000000d".to_string(),
                cidr_blocks: vec!["10.0.0.0/8".to_string()],
            },
            AccountSubnet {
                subnet_id: "subnet-0000000000000000e".to_string(),
                cidr_blocks: vec!["10.0.0.0/16".to_string()],
            },
        ];
        let actual = subnet_covering(&overlapping, "10.0.0.5");
        assert_eq!(
            actual,
            Some("subnet-0000000000000000d"),
            "case \"two blocks covering one address\": expected the first reported, got \
             {actual:?}"
        );
        assert_eq!(
            subnet_covering(&overlapping, "11.0.0.5"),
            None,
            "case \"an address no block covers\": expected no subnet"
        );
    }
}
