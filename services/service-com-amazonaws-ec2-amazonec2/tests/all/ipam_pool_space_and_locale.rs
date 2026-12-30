// SPDX-License-Identifier: CC0-1.0

//! What an IPAM POOL's own space and LOCALE decide, driven over `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rules under test are:
//!
//! 1. a pool nothing has been PROVISIONED to holds no space at all, so every request for a
//!    range out of it is refused for the POOL — `The pool <ipam-pool-id> does not have any pool
//!    cidrs provisioned.` — however the request named the space it wanted, and the same request
//!    is served once a CIDR has been provisioned;
//! 2. "The Region you use should be the IPAM pool locale. The locale is the Amazon Web Services
//!    Region where this IPAM pool is available for allocations"
//!    (`GetIpamPoolAllocations`): the allocations of a pool localed to another Region are not
//!    read at this Region's endpoint, which answers about the pool the way it answers about an
//!    id it holds no pool for, while the locale's own endpoint serves them.
//!
//! The rows of rule 1 are the two ways a request names the space it wants — a CIDR of its own
//! and a netmask length — and the two sizes a pool's own default netmask length serves.

use ec2::state::{ADDRESS_FAMILY_IPV4, INVALID_PARAMETER_VALUE, UNSUPPORTED_OPERATION};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for unless a row says otherwise, which is therefore the
/// IPAM's home Region and one of the Regions it operates in.
const REGION: &str = "us-east-1";

/// Another Region of the same partition, given to the IPAM as an operating Region so a pool may
/// name it as its locale.
const OTHER_REGION: &str = "us-west-2";

/// The range provisioned to the pools below, and the size of the pool's own space.
const POOL_CIDR: &str = "10.90.0.0/16";

/// One call of `action` signed for `region`, asserted to have been served.
async fn ok(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    params: &[Param],
) -> String {
    let (status, body) = call(router, region, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {action} to answer HTTP 200, got {status} with body {body}"
    );
    body
}

/// One IPAM pool of a fresh account, created in the private default scope with `locale` as its
/// locale, as its id.
async fn pool(case: &str, router: &MultiServiceRouter, locale: Option<&str>) -> String {
    let body = ok(
        case,
        router,
        REGION,
        "CreateIpam",
        &[param("OperatingRegion.1.RegionName", OTHER_REGION)],
    )
    .await;
    let scope_id = element(&body, "privateDefaultScopeId")
        .unwrap_or_else(|| panic!("case {case:?}: the IPAM reports a private scope, got {body}"));
    let mut params = vec![
        param("IpamScopeId", &scope_id),
        param("AddressFamily", ADDRESS_FAMILY_IPV4),
    ];
    if let Some(locale) = locale {
        params.push(param("Locale", locale));
    }
    let body = ok(case, router, REGION, "CreateIpamPool", &params).await;
    element(&body, "ipamPoolId")
        .unwrap_or_else(|| panic!("case {case:?}: the created pool reports an id, got {body}"))
}

/// One `AllocateIpamPoolCidr` call asking for space out of `pool_id` the way `asked` names it.
async fn allocate(
    router: &MultiServiceRouter,
    pool_id: &str,
    asked: &[Param],
) -> (u16, String) {
    let mut params = vec![param("IpamPoolId", pool_id)];
    params.extend_from_slice(asked);
    call(router, REGION, "AllocateIpamPoolCidr", &params).await
}

/// One row: what makes it different, what the request asks the pool for, and the range the pool
/// must hand out for it once it has space.
type AllocationRow = (&'static str, &'static [(&'static str, &'static str)], &'static str);

/// RULE 1: a pool with no provisioned CIDR serves no allocation, and says so about the POOL;
/// once a CIDR is provisioned the same request is served out of it.
///
/// The rows are the two ways a request names the space it wants, and the two sizes the pool's
/// space can serve.
#[tokio::test]
async fn a_pool_with_no_provisioned_cidr_allocates_nothing() {
    // (case, what the request asks for, the size the pool must hand out once it has space)
    let cases: [AllocationRow; 3] = [
        (
            "a netmask length",
            &[("NetmaskLength", "24")],
            "10.90.0.0/24",
        ),
        (
            "a smaller netmask length",
            &[("NetmaskLength", "28")],
            "10.90.0.0/28",
        ),
        (
            "a CIDR of its own",
            &[("Cidr", "10.90.3.0/24")],
            "10.90.3.0/24",
        ),
    ];

    for (case, asked, expected_cidr) in cases {
        let (router, _engine) = super::ec2_query::emulator();
        let pool_id = pool(case, &router, Some(REGION)).await;
        let asked: Vec<Param> = asked
            .iter()
            .map(|(name, value)| param(name, value))
            .collect();

        let (status, body) = allocate(&router, &pool_id, &asked).await;
        assert_eq!(
            status, 400,
            "case {case:?}: an empty pool serves nothing, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("The pool {pool_id} does not have any pool cidrs provisioned."),
            "case {case:?}: expected EC2's sentence for a pool with no space, got {body}"
        );

        // The same request, once the pool HAS space: the range comes out of what was
        // provisioned, so the refusal above was about the pool rather than about the ask.
        ok(
            case,
            &router,
            REGION,
            "ProvisionIpamPoolCidr",
            &[param("IpamPoolId", &pool_id), param("Cidr", POOL_CIDR)],
        )
        .await;
        let (status, body) = allocate(&router, &pool_id, &asked).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a provisioned pool serves the request, got {status} with body {body}"
        );
        assert_eq!(
            element(&body, "cidr").as_deref(),
            Some(expected_cidr),
            "case {case:?}: expected {expected_cidr} out of the pool's own space, got {body}"
        );
    }
}

/// RULE 2: the allocations of a pool localed to another Region are not read here, and the
/// locale's own endpoint reads them.
#[tokio::test]
async fn the_allocations_of_a_pool_are_read_in_its_locale() {
    let case = "a pool localed to another operating Region";
    let (router, _engine) = super::ec2_query::emulator();
    let pool_id = pool(case, &router, Some(OTHER_REGION)).await;
    ok(
        case,
        &router,
        OTHER_REGION,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", POOL_CIDR)],
    )
    .await;

    // Read at the Region the pool is NOT available in: the pool allocates nowhere near this
    // endpoint, so it has no allocations to report here at all.
    let (status, body) = call(
        &router,
        REGION,
        "GetIpamPoolAllocations",
        &[param("IpamPoolId", &pool_id)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 away from the locale, got {status} with body {body}"
    );
    assert_eq!(
        (error_code(&body), error_message(&body)),
        (
            UNSUPPORTED_OPERATION.to_string(),
            format!(
                "The operation GetIpamPoolAllocations is not supported for pool {pool_id} in \
                 {REGION} region."
            )
        ),
        "case {case:?}: expected EC2's refusal for a pool this Region does not hold, got {body}"
    );

    // Read at the locale itself: the pool is available there, so its allocations are reported —
    // the empty set until one is made, and the range the pool handed out afterwards.
    let body = ok(
        case,
        &router,
        OTHER_REGION,
        "GetIpamPoolAllocations",
        &[param("IpamPoolId", &pool_id)],
    )
    .await;
    assert!(
        elements(&body, "cidr").is_empty(),
        "case {case:?}: a pool nothing is allocated out of reports none, got {body}"
    );
    let body = ok(
        case,
        &router,
        OTHER_REGION,
        "AllocateIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("NetmaskLength", "24")],
    )
    .await;
    let allocated =
        element(&body, "cidr").unwrap_or_else(|| panic!("case {case:?}: no range in {body}"));
    let body = ok(
        case,
        &router,
        OTHER_REGION,
        "GetIpamPoolAllocations",
        &[param("IpamPoolId", &pool_id)],
    )
    .await;
    assert!(
        elements(&body, "cidr").contains(&allocated),
        "case {case:?}: the locale reports the range the pool handed out, got {body}"
    );
}
