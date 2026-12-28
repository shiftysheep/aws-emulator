// SPDX-License-Identifier: CC0-1.0

//! The TEXT a load balancer name outside its documented form is refused with, over the wire.
//!
//! The rule under test: **a `Name` beginning with the one reserved prefix is refused
//! `ValidationError` with the sentence Elastic Load Balancing words that clause in — "The load
//! balancer name '<name>' cannot begin with 'internal-'" — whose only variable part is the
//! name taken from the request.** The prefix is the one the service itself puts on the DNS
//! name of an internal Application Load Balancer, which is why
//! `CreateLoadBalancerInput$Name` reserves it ("must not begin with \"internal-\"",
//! `smithy_query(query="doc",shape="CreateLoadBalancerInput",member="Name")`).
//!
//! The rows span what the sentence generalises over: the name that follows the prefix (a
//! plain one, one of digits, one carrying hyphens, a name at the documented length bound) —
//! the message quotes the request's own value, so every row is a different value with the
//! same fixed text around it. Which values are ACCEPTED, and the other clauses of the member,
//! are tabled in `all/load_balancer_input_rules.rs`; this suite is about the wording of the
//! one clause and about the store being left untouched by it.
//!
//! The wire harness comes from `provisioning_loop` and the message reader from
//! `target_group_attributes_and_modification`; nothing here restates them.

use crate::provisioning_loop::{action, call, emulator, members, p};
use crate::target_group_attributes_and_modification::unescaped;

/// The awsQuery error code Elastic Load Balancing answers a value it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// RULE: every name beginning with the reserved prefix is refused in the same words, with the
/// requested name quoted in them, and nothing is stored for it.
#[tokio::test]
async fn a_reserved_prefix_is_refused_in_the_words_the_service_uses() {
    let (router, _engine) = emulator();

    // (the case, the requested name)
    //
    // Each row carries the reserved prefix and differs in what follows it, which is the only
    // variable part of the sentence: a plain name, digits, hyphens inside the name, and a
    // name at the documented maximum length. Every row satisfies the member's other clauses,
    // which are read ahead of this one (`src/state.rs`'s `check_load_balancer_name_as`).
    let rows: [(&str, &str); 4] = [
        ("a plain name behind the prefix", "internal-app"),
        ("digits behind the prefix", "internal-20261217"),
        ("hyphens behind the prefix", "internal-a-b-c"),
        (
            // 32 characters, the maximum the member documents.
            "a name of the documented maximum length",
            "internal-abcdefghij0123456789012",
        ),
    ];

    for (case, name) in rows {
        let mut form = action("CreateLoadBalancer");
        form.push(p("Name", name));
        form.push(p("Subnets.member.1", "subnet-aaaa0001"));
        form.push(p("Subnets.member.2", "subnet-aaaa0002"));
        let reply = call(&router, &form).await;
        let message = unescaped(&reply.text("Message").unwrap_or_default());
        assert_eq!(
            (reply.status, reply.error_code().as_str(), message.as_str()),
            (
                400,
                VALIDATION_ERROR,
                format!("The load balancer name '{name}' cannot begin with 'internal-'").as_str()
            ),
            "case {case:?}: expected the refusal Elastic Load Balancing words this clause in, \
             got {} body {}",
            reply.status,
            reply.body
        );

        // A refused create stores nothing, so the name is still free.
        let mut read = action("DescribeLoadBalancers");
        read.push(p("Names.member.1", name));
        let described = call(&router, &read).await;
        assert!(
            described.status != 200 || members(&described.body, "LoadBalancers").is_empty(),
            "case {case:?}: a refused create must store no load balancer, got {}",
            described.body
        );
    }
}
