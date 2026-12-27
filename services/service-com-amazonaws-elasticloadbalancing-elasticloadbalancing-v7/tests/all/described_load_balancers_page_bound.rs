// SPDX-License-Identifier: CC0-1.0

//! How many load balancers one `DescribeLoadBalancers` request may NAME, against the page it
//! asked for.
//!
//! RULE: `PageSize` is "the maximum number of results to return with this call", so it bounds
//! the whole answer: a request that names more load balancers than one page holds asks for an
//! answer larger than the page it set itself and is refused — HTTP 400, error code
//! `ValidationError`, with the fixed text "The number of input loadbalancers is too big.
//! Maximum allowed size is the specified page length " and the page length the request
//! carried. A request whose page DOES cover the names it carries is answered in one page with
//! no `NextMarker`.
//!
//! The rows span what the rule generalises over: how many names the request carries against
//! the page size (one past it, far past it, exactly it, and under it), a request that carries
//! names and no `PageSize` at all (the documented default of 400, which no named set can
//! exceed), the smallest page a request may ask for, and a request that names NO load
//! balancer, where the page bounds the answer rather than the request and the walk is paged
//! instead of refused.

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{call, error_message_bytes, kid_text, members, param, parse};

/// The region every call below is signed for.
const REGION: &str = "us-west-2";

/// The load balancers every row describes, created once.
const NAMES: &[&str] = &["pg-alpha", "pg-beta", "pg-gamma"];

/// Create one load balancer with a single HTTP listener.
async fn create_load_balancer(router: &MultiServiceRouter, name: &str) {
    let created = call(
        router,
        REGION,
        "CreateLoadBalancer",
        &[
            param("LoadBalancerName", name),
            param("Listeners.member.1.Protocol", "HTTP"),
            param("Listeners.member.1.LoadBalancerPort", "80"),
            param("Listeners.member.1.InstancePort", "8080"),
            param("AvailabilityZones.member.1", &format!("{REGION}a")),
        ],
    )
    .await;
    assert_eq!(
        created.status, 200,
        "case {name:?}: CreateLoadBalancer must answer 200, got {}",
        created.body
    );
}

/// Ask `DescribeLoadBalancers` about `names`, stating `page_size` only where the row carries
/// one.
async fn describe(
    router: &MultiServiceRouter,
    names: &[&str],
    page_size: Option<i32>,
) -> super::wire::Wire {
    let mut params: Vec<(String, String)> = names
        .iter()
        .enumerate()
        .map(|(index, name)| param(&format!("LoadBalancerNames.member.{}", index + 1), name))
        .collect();
    if let Some(page_size) = page_size {
        params.push(param("PageSize", &page_size.to_string()));
    }
    call(router, REGION, "DescribeLoadBalancers", &params).await
}

/// RULE: naming more load balancers than the requested page holds is refused over the page
/// length, and a page that covers the named set answers it whole.
#[tokio::test]
async fn naming_more_load_balancers_than_the_page_holds_is_refused() {
    let router = super::wire::emulator();
    for name in NAMES {
        create_load_balancer(&router, name).await;
    }

    // (what the row exercises, the names it carries, the PageSize it states, refused)
    let rows: &[(&str, &[&str], Option<i32>, bool)] = &[
        ("three names in a page of two", NAMES, Some(2), true),
        ("three names in a page of one", NAMES, Some(1), true),
        ("two names in a page of one", &["pg-alpha", "pg-beta"], Some(1), true),
        ("three names in a page of three", NAMES, Some(3), false),
        ("three names in a page of four", NAMES, Some(4), false),
        (
            "three names and no page size at all, which is the documented default of 400",
            NAMES,
            None,
            false,
        ),
        ("one name in the smallest page", &["pg-beta"], Some(1), false),
        (
            "three names in the largest page the member allows",
            NAMES,
            Some(400),
            false,
        ),
    ];

    for (case, names, page_size, refused) in rows {
        let answer = describe(&router, names, *page_size).await;
        if *refused {
            let stated = page_size.expect("a refused row states a page size");
            assert_eq!(
                (answer.status, answer.error_code().as_str()),
                (400, "ValidationError"),
                "case {case:?}: expected 400 ValidationError, got {} with {}",
                answer.status,
                answer.body
            );
            assert_eq!(
                error_message_bytes(&answer),
                format!(
                    "The number of input loadbalancers is too big. Maximum allowed size is \
                     the specified page length {stated}"
                ),
                "case {case:?}: expected the service's own sentence, got {}",
                answer.body
            );
            continue;
        }
        assert_eq!(
            answer.status, 200,
            "case {case:?}: a page that covers the named set must be answered, got {} with {}",
            answer.status, answer.body
        );
        let doc = parse(&answer.body);
        let result = answer.result(&doc);
        let described: Vec<String> = members(result, "LoadBalancerDescriptions")
            .into_iter()
            .filter_map(|description| kid_text(description, "LoadBalancerName"))
            .collect();
        let mut expected: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        expected.sort();
        assert_eq!(
            described, expected,
            "case {case:?}: the named load balancers must be described in one page, got {}",
            answer.body
        );
        assert_eq!(
            kid_text(result, "NextMarker"),
            None,
            "case {case:?}: a page that covers the named set carries no NextMarker, got {}",
            answer.body
        );
    }

    // A request that names NO load balancer is bounded by the page rather than refused by it:
    // the page it asked for is answered and the rest is carried in the marker.
    let paged = describe(&router, &[], Some(1)).await;
    assert_eq!(
        paged.status, 200,
        "case a page of one over every load balancer: expected 200, got {}",
        paged.body
    );
    let doc = parse(&paged.body);
    let result = paged.result(&doc);
    assert_eq!(
        members(result, "LoadBalancerDescriptions").len(),
        1,
        "case a page of one over every load balancer: one description per page, got {}",
        paged.body
    );
    assert_eq!(
        kid_text(result, "NextMarker").as_deref(),
        Some("pg-beta"),
        "case a page of one over every load balancer: the marker must name where the next \
         page starts, got {}",
        paged.body
    );
}
