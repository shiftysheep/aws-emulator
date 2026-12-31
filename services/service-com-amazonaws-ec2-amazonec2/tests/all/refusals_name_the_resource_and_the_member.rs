// SPDX-License-Identifier: CC0-1.0

//! What a refusal of this service SAYS — its error code and its sentence — for the classes
//! where the code or the wording is the whole answer, driven over the wire the service speaks:
//! `ec2Query`, an `application/x-www-form-urlencoded` POST carrying `Action=<Operation>`,
//! answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! 1. A request naming an ADDRESS POOL the account holds no pool for is refused with that
//!    pool KIND's own not-found code and sentence, naming the pool id the request sent —
//!    never with a complaint about the parameter — while a pool the account DOES hold is not
//!    reported absent, and `amazon`, the name of Amazon's own pool, is served out of it.
//! 2. An `AllocateAddress` that asks to RECOVER an address the account cannot have is refused
//!    as the address a recovery cannot be made from — `InvalidAddress.NotFound`, "does not
//!    exist or is not available" — whether the account still holds that address or never held
//!    it, because neither is an address a recovery can reclaim; the address the account
//!    RELEASED is the one a recovery does get back.
//! 3. A second association of a subnet or a gateway that already has one is the association
//!    CONFLICT, whose sentence names the route table the REQUEST asked to associate with.
//! 4. Naming an Availability Zone BOTH by its name and by its id is one refusal with one
//!    sentence, whichever operation carries the pair.
//! 5. An Amazon-side ASN outside the two private ranges is refused with the value and the
//!    member and NOTHING after them, whichever operation takes the ASN.
//! 6. A key pair name carrying characters beyond ASCII is refused naming the member alone,
//!    whatever characters the name carried and whichever operation took the name.
//!
//! Each table row is a distinct input along what the rule generalises over — which pool kind
//! and which id form, whether the address is held or unknown, which endpoint the association
//! binds and which table the request named, which operation carries the zone pair or the ASN,
//! each published ASN bound and one value past it, and which non-ASCII characters a name
//! carries — so no one row is the specification.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The `Type` a virtual private gateway is created with: the only value
/// `CreateVpnGatewayRequest$Type` takes (`GatewayType`, whose one member is `ipsec.1`).
const VPN_GATEWAY_TYPE: &str = "ipsec.1";

/// The emulator the tests drive, as [`super::ec2_query::emulator`] builds it.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One `action` call that has to be refused with `code` and `message`.
async fn refused(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    code: &str,
    message: &str,
) {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    let actual_code = error_code(&body);
    assert_eq!(
        actual_code, code,
        "case {case:?}: expected the code {code:?}, got {actual_code:?} with body {body}"
    );
    let actual_message = error_message(&body);
    assert_eq!(
        actual_message, message,
        "case {case:?}: expected the message {message:?}, got {actual_message:?}"
    );
}

/// The text of `element` in `body`, or a panic naming the case.
fn required(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

// ---------------------------------------------------------------------------
// RULE 1: an address pool the account does not hold
// ---------------------------------------------------------------------------

/// A pool id no pool of the account answers to is refused with that pool kind's not-found
/// code and sentence — the answer a client branches on to create or locate the pool.
#[tokio::test]
async fn an_absent_address_pool_is_refused_as_that_pool_kind_not_found() {
    let router = emulator();
    // (case, the member that names the pool, the pool id, the code, the sentence)
    let rows: Vec<(&str, &str, &str, &str, String)> = vec![
        (
            "a public IPv4 pool id of the long form",
            "PublicIpv4Pool",
            "ipv4pool-ec2-0a1b2c3d4e5f60718",
            "InvalidPublicIpv4Pool.NotFound",
            "The pool ID 'ipv4pool-ec2-0a1b2c3d4e5f60718' does not exist.".to_string(),
        ),
        (
            // The DIGIT COUNT is not what decides the class: a readable id of another length
            // is reported absent too, and names itself in the same sentence.
            "a public IPv4 pool id of the short form",
            "PublicIpv4Pool",
            "ipv4pool-ec2-12ab34cd",
            "InvalidPublicIpv4Pool.NotFound",
            "The pool ID 'ipv4pool-ec2-12ab34cd' does not exist.".to_string(),
        ),
        (
            "a customer-owned pool id no pool answers to",
            "CustomerOwnedIpv4Pool",
            "ipv4pool-coip-0a1b2c3d4e5f60718",
            "InvalidPoolID.NotFound",
            "The pool ID 'ipv4pool-coip-0a1b2c3d4e5f60718' does not exist.".to_string(),
        ),
        (
            "an IPAM pool id no pool answers to",
            "IpamPoolId",
            "ipam-pool-0a1b2c3d4e5f60718",
            "InvalidIpamPoolId.NotFound",
            "The ipam-pool ID 'ipam-pool-0a1b2c3d4e5f60718' does not exist".to_string(),
        ),
    ];

    for (case, member, pool_id, code, message) in rows {
        refused(
            case,
            &router,
            "AllocateAddress",
            &[param(member, pool_id)],
            code,
            &message,
        )
        .await;
    }
}

/// The same refusal is the LOOKUP's answer and not the member's: a public IPv4 pool the
/// account really holds is not reported absent, so the code tells a caller whether the pool
/// has to be created.
#[tokio::test]
async fn a_pool_the_account_holds_is_not_reported_absent() {
    let case = "a pool this account created";
    let router = emulator();
    let created = ok(case, &router, "CreatePublicIpv4Pool", &[]).await;
    let pool_id = required(case, &created, "poolId");

    let (status, body) = call(
        &router,
        "AllocateAddress",
        &[param("PublicIpv4Pool", &pool_id)],
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_ne!(
        code, "InvalidPublicIpv4Pool.NotFound",
        "case {case:?}: a pool the account holds must not be reported absent, got {body}"
    );

    // And the absent pool beside it still is, in the same emulator: one answer per pool, read
    // off the store rather than off the member.
    let absent = "ipv4pool-ec2-0f0e0d0c0b0a09080";
    refused(
        "a pool beside the one this account created",
        &router,
        "AllocateAddress",
        &[param("PublicIpv4Pool", absent)],
        "InvalidPublicIpv4Pool.NotFound",
        &format!("The pool ID '{absent}' does not exist."),
    )
    .await;
}

/// `amazon` is no pool of the account but the name of Amazon's OWN pool — the value every
/// address allocated out of it is reported under — so naming it asks for what a request naming
/// no pool asks for, and is served rather than reported absent.
#[tokio::test]
async fn naming_amazons_own_pool_allocates_out_of_it() {
    let case = "Amazon's own pool, named";
    let router = emulator();
    let allocated = ok(
        case,
        &router,
        "AllocateAddress",
        &[param("PublicIpv4Pool", ec2::state::AMAZON_ADDRESS_POOL)],
    )
    .await;
    assert_eq!(
        element(&allocated, "publicIpv4Pool").as_deref(),
        Some(ec2::state::AMAZON_ADDRESS_POOL),
        "case {case:?}: the address must report Amazon's pool, got {allocated}"
    );
    let address = required(case, &allocated, "publicIp");

    // What the pool reports is what a later caller may name: the describe reports the same
    // pool for the same address.
    let described = ok(case, &router, "DescribeAddresses", &[]).await;
    assert_eq!(
        element(&described, "publicIp").as_deref(),
        Some(address.as_str()),
        "case {case:?}: the describe must report the allocated address, got {described}"
    );
    assert_eq!(
        element(&described, "publicIpv4Pool").as_deref(),
        Some(ec2::state::AMAZON_ADDRESS_POOL),
        "case {case:?}: the describe must report Amazon's pool, got {described}"
    );
}

// ---------------------------------------------------------------------------
// RULE 2: an address a recovery cannot reclaim
// ---------------------------------------------------------------------------

/// Every address a recovery cannot be made from is refused the same way, whether the account
/// still holds it or never did.
#[tokio::test]
async fn recovering_an_address_the_account_cannot_have_is_refused_as_not_found() {
    let router = emulator();
    let case = "the address this account still holds";
    let allocated = ok(case, &router, "AllocateAddress", &[]).await;
    let held = required(case, &allocated, "publicIp");

    // Rows differing along WHERE the address stands: one the account holds this moment, one
    // it never held, one outside Amazon's own public block, and one inside it that no
    // allocation carries.
    let rows: Vec<(&str, String)> = vec![
        ("an address this account still holds", held.clone()),
        (
            "an address this account never held",
            "203.0.113.5".to_string(),
        ),
        (
            "an address of a block Amazon does not allocate from",
            "198.51.100.17".to_string(),
        ),
        (
            "an address of Amazon's block that no allocation carries",
            "3.255.255.254".to_string(),
        ),
    ];

    for (case, address) in rows {
        refused(
            case,
            &router,
            "AllocateAddress",
            &[param("Address", &address)],
            "InvalidAddress.NotFound",
            &format!("The Elastic IP address '{address}' does not exist or is not available."),
        )
        .await;
    }

    // The refused recoveries wrote nothing: the one address the account holds is still the
    // only one it holds.
    let described = ok(case, &router, "DescribeAddresses", &[]).await;
    let reported = super::ec2_query::elements(&described, "publicIp");
    assert_eq!(
        reported,
        vec![held],
        "case {case:?}: a refused recovery must leave the addresses exactly as they were"
    );
}

/// The other half of the same rule: the address the account RELEASED is the one a recovery
/// gets back — so the refusal above is the answer for an address a recovery cannot be made
/// from, not for every recovery.
#[tokio::test]
async fn an_address_this_account_released_is_recovered_by_naming_it() {
    let router = emulator();
    let case = "an address released and recovered";
    let allocated = ok(case, &router, "AllocateAddress", &[]).await;
    let address = required(case, &allocated, "publicIp");
    let first_allocation = required(case, &allocated, "allocationId");
    ok(
        case,
        &router,
        "ReleaseAddress",
        &[param("AllocationId", &first_allocation)],
    )
    .await;

    let recovered = ok(
        case,
        &router,
        "AllocateAddress",
        &[param("Address", &address)],
    )
    .await;
    assert_eq!(
        element(&recovered, "publicIp").as_deref(),
        Some(address.as_str()),
        "case {case:?}: the recovery must answer the address it was asked for, got {recovered}"
    );
    let second_allocation = required(case, &recovered, "allocationId");
    assert_ne!(
        second_allocation, first_allocation,
        "case {case:?}: the recovery is a new allocation of the same address, got \
         {second_allocation}"
    );

    // The recovered address is the account's again, which `DescribeAddresses` reports.
    let described = ok(
        case,
        &router,
        "DescribeAddresses",
        &[param("AllocationId.1", &second_allocation)],
    )
    .await;
    assert_eq!(
        element(&described, "publicIp").as_deref(),
        Some(address.as_str()),
        "case {case:?}: the describe must report the recovered address, got {described}"
    );

    // And it is no longer recoverable, because the account holds it.
    refused(
        "an address recovered a moment ago",
        &router,
        "AllocateAddress",
        &[param("Address", &address)],
        "InvalidAddress.NotFound",
        &format!("The Elastic IP address '{address}' does not exist or is not available."),
    )
    .await;
}

// ---------------------------------------------------------------------------
// RULE 3: the association conflict names the table the request asked for
// ---------------------------------------------------------------------------

/// A second association — of a subnet or of a gateway — is refused as the conflict it is, and
/// the sentence names the route table the REQUEST asked to associate with, which is not the
/// table already holding the association.
#[tokio::test]
async fn a_second_association_names_the_route_table_the_request_asked_for() {
    let case = "two tables of one VPC";
    let router = emulator();
    let vpc = required(
        case,
        &ok(case, &router, "CreateVpc", &[param("CidrBlock", "10.0.0.0/16")]).await,
        "vpcId",
    );
    let subnet = required(
        case,
        &ok(
            case,
            &router,
            "CreateSubnet",
            &[param("VpcId", &vpc), param("CidrBlock", "10.0.1.0/24")],
        )
        .await,
        "subnetId",
    );
    let holding_table = required(
        case,
        &ok(case, &router, "CreateRouteTable", &[param("VpcId", &vpc)]).await,
        "routeTableId",
    );
    let other_table = required(
        case,
        &ok(case, &router, "CreateRouteTable", &[param("VpcId", &vpc)]).await,
        "routeTableId",
    );
    let gateway = required(
        case,
        &ok(case, &router, "CreateInternetGateway", &[]).await,
        "internetGatewayId",
    );
    ok(
        case,
        &router,
        "AttachInternetGateway",
        &[param("InternetGatewayId", &gateway), param("VpcId", &vpc)],
    )
    .await;

    // The associations that HOLD, one of each kind the operation serves.
    for endpoint in [param("SubnetId", &subnet), param("GatewayId", &gateway)] {
        ok(
            case,
            &router,
            "AssociateRouteTable",
            &[param("RouteTableId", &holding_table), endpoint],
        )
        .await;
    }

    // Rows differing along which endpoint the second association binds and WHICH table it
    // names. A SUBNET naming the table that already holds it asks for the association that is
    // already in force, which is answered as it stands rather than refused, so the rows here
    // are the ones that really do CONFLICT: another table for the subnet, and either table for
    // a gateway, whose association is provisioned afresh by every call.
    for (case, endpoint, tables) in [
        (
            "a subnet already explicitly associated",
            param("SubnetId", &subnet),
            vec![("naming another table of the same VPC", &other_table)],
        ),
        (
            "a gateway already associated",
            param("GatewayId", &gateway),
            vec![
                ("naming the table that already holds it", &holding_table),
                ("naming another table of the same VPC", &other_table),
            ],
        ),
    ] {
        for (which, table) in tables {
            refused(
                &format!("{case}, {which}"),
                &router,
                "AssociateRouteTable",
                &[param("RouteTableId", table), endpoint.clone()],
                "Resource.AlreadyAssociated",
                &format!(
                    "the specified association for route table {table} conflicts with an \
                     existing association"
                ),
            )
            .await;
        }
    }

    // And the association a subnet already holds with THAT table is answered as it stands: the
    // same association id, rather than a refusal or a second record.
    let again = ok(
        "a subnet naming the table that already holds it",
        &router,
        "AssociateRouteTable",
        &[
            param("RouteTableId", &holding_table),
            param("SubnetId", &subnet),
        ],
    )
    .await;
    assert!(
        element(&again, "associationId").is_some(),
        "the association that already holds must be answered, got {again}"
    );
}

// ---------------------------------------------------------------------------
// RULE 4: one zone named two ways
// ---------------------------------------------------------------------------

/// Naming an Availability Zone by its name AND by its id is one refusal with one sentence,
/// whichever operation carries the pair.
#[tokio::test]
async fn naming_an_availability_zone_twice_is_one_refusal() {
    let router = emulator();
    // The Region's own first zone, read through the crate's one naming rule for them rather
    // than written out here, so a row cannot name a zone this Region does not have.
    let zones = ec2::state::availability_zones_in_region(REGION);
    let zone = zones.first().expect("the Region must publish a zone");
    let zone_name = zone.zone_name.clone();
    let zone_id = zone.zone_id.clone();

    // Rows differing along which operation carries the pair — a volume, a Dedicated Host and
    // a capacity reservation each place what they create in one zone.
    let rows: Vec<(&str, &str, Vec<Param>)> = vec![
        ("a volume", "CreateVolume", vec![param("Size", "1")]),
        (
            "a Dedicated Host",
            "AllocateHosts",
            vec![
                param("InstanceType", "m5.large"),
                param("Quantity", "1"),
                param("AutoPlacement", "on"),
            ],
        ),
        (
            "a capacity reservation",
            "CreateCapacityReservation",
            vec![
                param("InstanceType", "m5.large"),
                param("InstancePlatform", "Linux/UNIX"),
                param("InstanceCount", "1"),
            ],
        ),
    ];

    for (case, action, extra) in rows {
        let mut params = extra;
        params.push(param("AvailabilityZone", &zone_name));
        params.push(param("AvailabilityZoneId", &zone_id));
        refused(
            case,
            &router,
            action,
            &params,
            "InvalidParameterCombination",
            "AvailabilityZone and AvailabilityZoneId can't be used together. Specify only one \
             of these parameters.",
            )
        .await;
    }
}

// ---------------------------------------------------------------------------
// RULE 5: an ASN outside the private ranges
// ---------------------------------------------------------------------------

/// An Amazon-side ASN outside the two published private ranges is refused with the value and
/// the member and nothing after them; one inside either range is accepted.
#[tokio::test]
async fn an_amazon_side_asn_outside_the_private_ranges_names_the_value_and_the_member() {
    let router = emulator();
    // The published bounds, read off the crate's own ranges
    // ("the range is 64512 to 65534 for 16-bit ASNs and 4200000000 to 4294967294 for 32-bit
    // ASNs", `TransitGatewayRequestOptions$AmazonSideAsn` and
    // `CreateVpnGatewayRequest$AmazonSideAsn`), so a row cannot drift from them.
    let sixteen_bit = ec2::state::AMAZON_SIDE_ASN_16_BIT;
    let thirty_two_bit = ec2::state::AMAZON_SIDE_ASN_32_BIT;
    // (case, the ASN, whether it is inside a published range)
    let rows: Vec<(&str, i64, bool)> = vec![
        ("at the 16-bit range's first ASN", *sixteen_bit.start(), true),
        ("at the 16-bit range's last ASN", *sixteen_bit.end(), true),
        ("one below the 16-bit range", sixteen_bit.start() - 1, false),
        ("one above the 16-bit range", sixteen_bit.end() + 1, false),
        (
            "at the 32-bit range's first ASN",
            *thirty_two_bit.start(),
            true,
        ),
        ("at the 32-bit range's last ASN", *thirty_two_bit.end(), true),
        (
            "one below the 32-bit range",
            thirty_two_bit.start() - 1,
            false,
        ),
        ("one above the 32-bit range", thirty_two_bit.end() + 1, false),
        ("the gap between the two ranges", 100_000, false),
    ];

    // Both operations that let a caller choose an Amazon-side ASN, each with the member path
    // its own request carries it under.
    let operations: [(&str, &str, Vec<Param>); 2] = [
        (
            "CreateVpnGateway",
            "AmazonSideAsn",
            vec![param("Type", VPN_GATEWAY_TYPE)],
        ),
        ("CreateTransitGateway", "Options.AmazonSideAsn", Vec::new()),
    ];

    for (action, member, extra) in operations {
        for (case, asn, inside) in &rows {
            let case = format!("{action}: {case}");
            let mut params = extra.clone();
            params.push(param(member, &asn.to_string()));
            if *inside {
                ok(&case, &router, action, &params).await;
            } else {
                refused(
                    &case,
                    &router,
                    action,
                    &params,
                    "InvalidParameterValue",
                    &format!("Value ({asn}) for parameter amazonSideAsn is invalid."),
                )
                .await;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 6: a key pair name beyond ASCII
// ---------------------------------------------------------------------------

/// A key pair name carrying characters beyond ASCII is refused in one fixed sentence that
/// names the member and states no part of the name.
#[tokio::test]
async fn a_key_pair_name_beyond_ascii_names_the_member_alone() {
    let router = emulator();
    // Readable material, so an import row is refused for the NAME rather than for the blob.
    let material = ::aws_smithy_types::base64::encode("not a public key at all");
    // Rows differing along which characters the name carries and where they sit in it.
    let names = [
        ("a Latin-1 letter at the end", "deployment-clé"),
        ("a Latin-1 letter in the middle", "clé-de-déploiement"),
        ("characters of another script", "ключ-развёртывания"),
        ("a name that is one non-ASCII character", "é"),
    ];

    for (case, key_name) in names {
        for (action, params) in [
            ("CreateKeyPair", vec![param("KeyName", key_name)]),
            (
                "ImportKeyPair",
                vec![
                    param("KeyName", key_name),
                    param("PublicKeyMaterial", &material),
                ],
            ),
        ] {
            refused(
                &format!("{action}: {case}"),
                &router,
                action,
                &params,
                "InvalidParameterValue",
                "Value for parameter KeyName is invalid. Character sets beyond ASCII are not \
                 supported.",
            )
            .await;
        }
    }

    // The same name in ASCII is a name: the refusal is about the characters, not about the
    // member being read at all.
    let created = ok(
        "an ASCII name beside the refused ones",
        &router,
        "CreateKeyPair",
        &[param("KeyName", "deployment-cle")],
    )
    .await;
    assert_eq!(
        element(&created, "keyName").as_deref(),
        Some("deployment-cle"),
        "the ASCII name must be created, got {created}"
    );
}
