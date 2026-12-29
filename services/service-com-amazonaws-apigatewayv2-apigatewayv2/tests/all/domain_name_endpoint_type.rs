// SPDX-License-Identifier: CC0-1.0

//! Which `EndpointType` a custom domain name of THIS api type may be served through.
//!
//! The rule these cases assert, one level above the recorded case (a create naming the
//! edge-optimized type):
//!
//! > **A custom domain name of this api type is served through a `REGIONAL` endpoint alone**,
//! > so every `DomainNameConfigurations` entry resolves to that type: an entry naming it, and
//! > one naming no type at all, are stored and reported back, while an entry naming any other
//! > value of the modelled `EndpointType` catalog asks for an endpoint this api type has no
//! > implementation of. Such a request is refused 400 `BadRequestException` in the value's own
//! > sentence — `<type> endpoint type is not supported for APIGatewayV2 domainName` — by every
//! > writer of the resource, and NOTHING is written: a refused create leaves the name
//! > resolving to no domain name at all, and a refused patch leaves the stored record exactly
//! > as it was.
//!
//! The rows span what the rule generalises over: every value of the modelled catalog
//! (`crate::ops::types::ENDPOINT_TYPE_VALUES`, read here rather than written out), which
//! POSITION in the list the entry sits at (only, first, last), how much else the entry names
//! (nothing, a certificate, a security policy, an address family), the Region the request is
//! signed for, and both writers of the resource.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_apigatewayv2_apigatewayv2::ops::types::ENDPOINT_TYPE_VALUES;
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    unsupported_endpoint_type_message, SUPPORTED_ENDPOINT_TYPE,
};

use crate::api_lifecycle::{as_str, call, call_in_region, emulator, error_code};

/// The error this service refuses a request its own input is wrong in with.
const BAD_REQUEST: &str = "BadRequestException";

/// Every value of the modelled catalog this api type does NOT serve a domain name through.
fn unsupported_types() -> Vec<&'static str> {
    ENDPOINT_TYPE_VALUES
        .iter()
        .copied()
        .filter(|endpoint_type| *endpoint_type != SUPPORTED_ENDPOINT_TYPE)
        .collect()
}

/// Create one domain name and answer `(status, body)`.
async fn create(
    emulator: &MultiServiceRouter,
    domain: &str,
    configurations: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "POST",
        "/v2/domainnames",
        Some(json!({
            "domainName": domain,
            "domainNameConfigurations": configurations
        })),
    )
    .await
}

/// Read one domain name back and answer `(status, body)`.
async fn read(emulator: &MultiServiceRouter, domain: &str) -> (u16, Value) {
    call(emulator, "GET", &format!("/v2/domainnames/{domain}"), None).await
}

/// The `endpointType` of each reported configuration, in order.
fn endpoint_types(body: &Value) -> Vec<String> {
    body.get("domainNameConfigurations")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .map(|entry| as_str(entry, "endpointType"))
                .collect()
        })
        .unwrap_or_default()
}

/// Assert `body` is the refusal an entry naming `endpoint_type` earns.
fn assert_refused(case: &str, endpoint_type: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: an entry naming {endpoint_type:?} must be refused 400, got {status} \
         {body}"
    );
    assert_eq!(
        error_code(body),
        BAD_REQUEST,
        "case {case:?}: expected {BAD_REQUEST}, got {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some(unsupported_endpoint_type_message(endpoint_type).as_str()),
        "case {case:?}: expected the endpoint type's own sentence, got {body}"
    );
}

/// RULE: an entry naming the one served endpoint type, and one naming none at all, resolve to
/// that type and are reported back by the create and by a later read.
#[tokio::test]
async fn an_entry_resolving_to_the_served_endpoint_type_is_stored_and_reported_back() {
    let emulator = emulator();

    // The rows differ along what the entry names besides its type, and how many entries the
    // list carries.
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "one entry naming the served type",
            json!([{ "endpointType": SUPPORTED_ENDPOINT_TYPE }]),
            vec![SUPPORTED_ENDPOINT_TYPE],
        ),
        (
            "one entry naming no type at all",
            json!([{}]),
            vec![SUPPORTED_ENDPOINT_TYPE],
        ),
        (
            "one entry naming the served type beside every other member",
            json!([{
                "endpointType": SUPPORTED_ENDPOINT_TYPE,
                "certificateArn": "arn:aws:acm:eu-west-1:123456789012:certificate/served",
                "certificateName": "served",
                "securityPolicy": "TLS_1_2",
                "ipAddressType": "dualstack"
            }]),
            vec![SUPPORTED_ENDPOINT_TYPE],
        ),
        (
            "three entries, one of them naming the type explicitly",
            json!([
                {},
                { "endpointType": SUPPORTED_ENDPOINT_TYPE },
                { "securityPolicy": "TLS_1_2" }
            ]),
            vec![
                SUPPORTED_ENDPOINT_TYPE,
                SUPPORTED_ENDPOINT_TYPE,
                SUPPORTED_ENDPOINT_TYPE,
            ],
        ),
    ];

    for (row, (case, configurations, expected)) in rows.into_iter().enumerate() {
        let domain = format!("served-{row}.example.com");
        let (status, created) = create(&emulator, &domain, &configurations).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateDomainName, got {status} {created}"
        );
        assert_eq!(
            endpoint_types(&created),
            expected,
            "case {case:?}: expected the configurations to describe {expected:?}, got {created}"
        );

        // The round trip: the store is what answers a later reader.
        let (status, fetched) = read(&emulator, &domain).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetDomainName, got {status} {fetched}"
        );
        assert_eq!(
            endpoint_types(&fetched),
            expected,
            "case {case:?}: GetDomainName must report the created endpoints, got {fetched}"
        );
    }
}

/// RULE: a create whose configurations name an endpoint type this api type does not serve is
/// refused in that value's own sentence, wherever the entry sits in the list and whatever
/// Region it is sent for — and the name it asked for resolves to nothing afterwards.
#[tokio::test]
async fn a_create_naming_an_unsupported_endpoint_type_is_refused_and_creates_nothing() {
    let emulator = emulator();
    let unsupported = unsupported_types();
    assert!(
        !unsupported.is_empty(),
        "the modelled EndpointType catalog must carry a value this api type does not serve, \
         got {ENDPOINT_TYPE_VALUES:?}"
    );

    for endpoint_type in unsupported {
        // The rows differ along the entry's POSITION in the list and what else it names.
        let rows: Vec<(&str, Value)> = vec![
            ("the only entry", json!([{ "endpointType": endpoint_type }])),
            (
                "the first of two entries",
                json!([{ "endpointType": endpoint_type }, {}]),
            ),
            (
                "the last of three entries",
                json!([
                    {},
                    { "endpointType": SUPPORTED_ENDPOINT_TYPE },
                    { "endpointType": endpoint_type }
                ]),
            ),
            (
                "an entry naming it beside every other member",
                json!([{
                    "endpointType": endpoint_type,
                    "certificateArn": "arn:aws:acm:eu-west-1:123456789012:certificate/refused",
                    "securityPolicy": "TLS_1_2",
                    "ipAddressType": "dualstack"
                }]),
            ),
        ];
        for (row, (position, configurations)) in rows.into_iter().enumerate() {
            let case = format!("{endpoint_type} as {position}");
            let domain = format!("unsupported-{}-{row}.example.com", endpoint_type.to_lowercase());
            let (status, refused) = create(&emulator, &domain, &configurations).await;
            assert_refused(&case, endpoint_type, status, &refused);

            // Nothing was created: the name the refused request asked for resolves to no
            // domain name at all.
            let (status, read_back) = read(&emulator, &domain).await;
            assert_eq!(
                status, 404,
                "case {case:?}: the refused create stored nothing, so GetDomainName must \
                 answer 404, got {status} {read_back}"
            );
        }

        // The refusal is the request's, not the Region's: it holds wherever the create is
        // signed for.
        for region in ["us-west-2", "ap-southeast-2"] {
            let case = format!("{endpoint_type} in {region}");
            let (status, refused) = call_in_region(
                &emulator,
                region,
                "POST",
                "/v2/domainnames",
                Some(json!({
                    "domainName": format!("unsupported-{region}.example.com"),
                    "domainNameConfigurations": [{ "endpointType": endpoint_type }]
                })),
            )
            .await;
            assert_refused(&case, endpoint_type, status, &refused);
        }
    }
}

/// RULE: the same requirement holds for the other writer of the resource — a patch naming an
/// unsupported endpoint type is refused and leaves the stored record exactly as it was.
#[tokio::test]
async fn a_patch_naming_an_unsupported_endpoint_type_is_refused_and_changes_nothing() {
    let emulator = emulator();

    for endpoint_type in unsupported_types() {
        let domain = format!("patched-{}.example.com", endpoint_type.to_lowercase());
        let (status, created) = create(
            &emulator,
            &domain,
            &json!([{ "endpointType": SUPPORTED_ENDPOINT_TYPE }]),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {endpoint_type:?}: expected 201 from CreateDomainName, got {status} {created}"
        );
        let (status, before) = read(&emulator, &domain).await;
        assert_eq!(
            status, 200,
            "case {endpoint_type:?}: expected 200 from GetDomainName, got {status} {before}"
        );

        let (status, refused) = call(
            &emulator,
            "PATCH",
            &format!("/v2/domainnames/{domain}"),
            Some(json!({
                "domainNameConfigurations": [{ "endpointType": endpoint_type }]
            })),
        )
        .await;
        assert_refused(
            &format!("a patch naming {endpoint_type}"),
            endpoint_type,
            status,
            &refused,
        );

        let (status, after) = read(&emulator, &domain).await;
        assert_eq!(
            status, 200,
            "case {endpoint_type:?}: expected 200 from GetDomainName after the refusal, got \
             {status} {after}"
        );
        assert_eq!(
            after, before,
            "case {endpoint_type:?}: the refused patch must change nothing; expected {before}, \
             got {after}"
        );
    }
}
