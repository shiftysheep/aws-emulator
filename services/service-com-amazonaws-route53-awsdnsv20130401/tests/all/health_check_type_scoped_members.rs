// SPDX-License-Identifier: CC0-1.0

//! The `HealthCheckConfig` members a health check's `Type` HAS, and what a
//! configuration carrying one it does not have is refused with.
//!
//! The rule under test: `HealthCheckConfig` is one shape for every kind of health
//! check, and each of its members describes a behaviour only some types have —
//! `ResourcePath` is "the path ... that you want Amazon Route 53 to request",
//! `SearchString` applies "if the value of Type is HTTP_STR_MATCH or
//! HTTPS_STR_MATCH", `ChildHealthChecks` is "(CALCULATED Health Checks Only)",
//! `AlarmIdentifier` identifies the alarm an alarm-reading check follows,
//! `RoutingControlArn` the routing control a RECOVERY_CONTROL check follows, and
//! `EnableSNI` asks for the domain name in the `client_hello` of a TLS
//! negotiation (`smithy_query(query="shape",shape="HealthCheckConfig")`). A
//! configuration carrying a member its `Type` has no behaviour for is therefore
//! refused `InvalidInput` (HTTP 400) with the sentence for that rule, and the
//! refusal is judged BEFORE the caller-reference conflict, so a configuration that
//! does not hold together is never reported as a duplicate health check.
//!
//! The rule belongs to the CONFIGURATION rather than to the operation, so the
//! update that would leave such a configuration behind is refused in the same
//! words — asserted here through both operations.
//!
//! The rows span the members the rule covers and the types each one is foreign
//! to, beside the controls that bound it: the same member on a type that DOES
//! have it is accepted and read back.
//!
//! The harness (`router`, `call`, `Reply`) comes from the suite that owns it.

use smithy_server_runtime::MultiServiceRouter;

use crate::hosted_zone_records::{call, router, Reply};
use crate::refusal_message_rules::message_of;

/// `CreateHealthCheck` for one configuration.
async fn create_health_check(
    router: &MultiServiceRouter,
    caller_reference: &str,
    config: &str,
) -> Reply {
    call(
        router,
        "POST",
        "/2013-04-01/healthcheck",
        &format!(
            "<CreateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             <CallerReference>{caller_reference}</CallerReference>\
             <HealthCheckConfig>{config}</HealthCheckConfig></CreateHealthCheckRequest>"
        ),
    )
    .await
}

/// `UpdateHealthCheck` for one health check, carrying `elements`.
async fn update_health_check(
    router: &MultiServiceRouter,
    health_check_id: &str,
    elements: &str,
) -> Reply {
    call(
        router,
        "POST",
        &format!("/2013-04-01/healthcheck/{health_check_id}"),
        &format!(
            "<UpdateHealthCheckRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
             {elements}</UpdateHealthCheckRequest>"
        ),
    )
    .await
}

/// The health check id a create reports.
fn health_check_id(reply: &Reply, case: &str) -> String {
    reply
        .first("HealthCheck/Id")
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the created check must carry HealthCheck/Id; body {}",
                reply.body
            )
        })
        .to_string()
}

/// One configuration carrying a member its `Type` has no behaviour for, and the
/// sentence it is refused with.
struct ForeignMemberRow {
    case: &'static str,
    /// The `HealthCheckConfig` children the request carries.
    config: &'static str,
    /// The whole `Error/Message` the refusal carries.
    message: &'static str,
}

/// Every row the refusal table drives: each member the rule covers, on a type that
/// has no behaviour for it.
const FOREIGN_MEMBERS: &[ForeignMemberRow] = &[
    ForeignMemberRow {
        case: "a TCP check carrying a ResourcePath",
        config: "<Type>TCP</Type><IPAddress>192.0.2.10</IPAddress><Port>22</Port>\
                 <ResourcePath>/healthz</ResourcePath>",
        message: "TCP health checks must not have a resource path specified.",
    },
    ForeignMemberRow {
        case: "an HTTP check carrying a SearchString",
        config: "<Type>HTTP</Type><IPAddress>192.0.2.11</IPAddress><Port>80</Port>\
                 <SearchString>SERVING</SearchString>",
        message: "HTTP health checks must not have a search string specified.",
    },
    ForeignMemberRow {
        case: "an HTTPS check carrying a SearchString",
        config: "<Type>HTTPS</Type><IPAddress>192.0.2.12</IPAddress><Port>443</Port>\
                 <SearchString>SERVING</SearchString>",
        message: "HTTPS health checks must not have a search string specified.",
    },
    ForeignMemberRow {
        case: "an HTTP check carrying a HealthThreshold",
        config: "<Type>HTTP</Type><IPAddress>192.0.2.13</IPAddress><Port>80</Port>\
                 <HealthThreshold>1</HealthThreshold>",
        message: "Invalid parameter : Only calculated health checks can have a health threshold \
                  specified.",
    },
    ForeignMemberRow {
        case: "a TCP check carrying ChildHealthChecks",
        config: "<Type>TCP</Type><IPAddress>192.0.2.14</IPAddress><Port>22</Port>\
                 <ChildHealthChecks><ChildHealthCheck>abcdef01-2345-6789-abcd-ef0123456789\
                 </ChildHealthCheck></ChildHealthChecks>",
        message: "Invalid parameter : Only calculated health checks can have child health checks \
                  specified.",
    },
    ForeignMemberRow {
        case: "an HTTP check carrying an AlarmIdentifier",
        config: "<Type>HTTP</Type><IPAddress>192.0.2.15</IPAddress><Port>80</Port>\
                 <AlarmIdentifier><Region>us-east-1</Region><Name>unhealthy</Name>\
                 </AlarmIdentifier>",
        message: "Invalid parameter : Basic health checks must not have an metric region \
                  specified.",
    },
    ForeignMemberRow {
        case: "an HTTP check carrying an InsufficientDataHealthStatus",
        config: "<Type>HTTP</Type><IPAddress>192.0.2.16</IPAddress><Port>80</Port>\
                 <InsufficientDataHealthStatus>Healthy</InsufficientDataHealthStatus>",
        message: "Invalid parameter : Basic health checks must not have an insufficient data \
                  health state specified.",
    },
    ForeignMemberRow {
        // The same member on the other family of check that has no insufficient-data
        // behaviour: Route 53 words the member by the family the sentence is about, so a
        // check whose health is derived from other checks is told about a health STATUS
        // where one its own checkers observe is told about a health STATE.
        case: "a CALCULATED check carrying an InsufficientDataHealthStatus",
        config: "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold>\
                 <InsufficientDataHealthStatus>LastKnownStatus</InsufficientDataHealthStatus>",
        message: "Invalid parameter : Calculated health checks must not have an insufficient \
                  data health status specified.",
    },
    ForeignMemberRow {
        case: "an HTTP check asking for SNI",
        config: "<Type>HTTP</Type><IPAddress>192.0.2.17</IPAddress><Port>80</Port>\
                 <EnableSNI>true</EnableSNI>",
        message: "Invalid parameter : Health checks with HTTP type must not enable SNI support.",
    },
    ForeignMemberRow {
        case: "a TCP check asking for SNI",
        config: "<Type>TCP</Type><IPAddress>192.0.2.18</IPAddress><Port>22</Port>\
                 <EnableSNI>true</EnableSNI>",
        message: "Invalid parameter : Health checks with TCP type must not enable SNI support.",
    },
    ForeignMemberRow {
        case: "a CALCULATED check carrying a Port",
        config: "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold><Port>80</Port>",
        message: "Invalid parameter : Calculated health checks must not have a port specified.",
    },
    ForeignMemberRow {
        case: "a CALCULATED check carrying an IPAddress",
        config: "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold>\
                 <IPAddress>192.0.2.19</IPAddress>",
        message: "Calculated health checks must not have an IP address specified.",
    },
    ForeignMemberRow {
        case: "a CLOUDWATCH_METRIC check carrying a FullyQualifiedDomainName",
        config: "<Type>CLOUDWATCH_METRIC</Type>\
                 <AlarmIdentifier><Region>us-east-1</Region><Name>unhealthy</Name>\
                 </AlarmIdentifier>\
                 <FullyQualifiedDomainName>metric.example.com</FullyQualifiedDomainName>",
        message: "CloudWatch metric health checks must not have a fully qualified domain name \
                  specified.",
    },
    ForeignMemberRow {
        case: "a CALCULATED check carrying a RoutingControlArn",
        config: "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold>\
                 <RoutingControlArn>arn:aws:route53-recovery-control::111122223333:controlpanel/\
                 0123456789abcdef/routingcontrol/abcdef0123456789</RoutingControlArn>",
        message: "Invalid parameter : Only recovery control health checks can have a routing \
                  control ARN specified.",
    },
    ForeignMemberRow {
        case: "a RECOVERY_CONTROL check carrying a ResourcePath",
        config: "<Type>RECOVERY_CONTROL</Type>\
                 <RoutingControlArn>arn:aws:route53-recovery-control::111122223333:controlpanel/\
                 0123456789abcdef/routingcontrol/abcdef0123456789</RoutingControlArn>\
                 <ResourcePath>/healthz</ResourcePath>",
        message: "Recovery control health checks must not have a resource path specified.",
    },
];

#[tokio::test]
async fn a_member_foreign_to_the_type_is_refused_in_route_53s_own_words() {
    let router = router();

    for (index, row) in FOREIGN_MEMBERS.iter().enumerate() {
        let case = row.case;
        let reply =
            create_health_check(&router, &format!("foreign-member-{index}"), row.config).await;
        assert_eq!(
            reply.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_code(),
            "InvalidInput",
            "case {case:?}: expected the code \"InvalidInput\", got {:?}; body {}",
            reply.error_code(),
            reply.body
        );
        let got = message_of(&reply, case);
        assert_eq!(
            got, row.message,
            "case {case:?}: expected the message {:?}, got {got:?}",
            row.message
        );
    }

    // No refused configuration was stored: the account holds no health check at
    // all after the whole table.
    let listed = call(&router, "GET", "/2013-04-01/healthcheck", "").await;
    assert!(
        listed.all("HealthCheck/Id").is_empty(),
        "a refused configuration must create no health check; body {}",
        listed.body
    );
}

#[tokio::test]
async fn the_member_is_judged_before_the_caller_reference_conflict() {
    let router = router();
    // One caller reference, already naming a health check of the account.
    let held = create_health_check(
        &router,
        "foreign-before-conflict",
        "<Type>TCP</Type><IPAddress>192.0.2.20</IPAddress><Port>22</Port>",
    )
    .await;
    assert_eq!(
        held.status, 201,
        "expected 201 from the first CreateHealthCheck, got {} with body {}",
        held.status, held.body
    );
    let id = health_check_id(&held, "the held health check");

    // The SAME reference again, with a configuration that does not hold together:
    // the configuration is what the refusal is about, so it is the 400 of the
    // caller's own request rather than the 409 of a duplicate.
    let reply = create_health_check(
        &router,
        "foreign-before-conflict",
        "<Type>TCP</Type><IPAddress>192.0.2.20</IPAddress><Port>22</Port>\
         <ResourcePath>/healthz</ResourcePath>",
    )
    .await;
    assert_eq!(
        (reply.status, reply.error_code()),
        (400, "InvalidInput"),
        "a configuration foreign to its type is the caller's fixable 400, not a duplicate 409; \
         body {}",
        reply.body
    );
    let got = message_of(&reply, "the reused caller reference");
    assert_eq!(
        got, "TCP health checks must not have a resource path specified.",
        "the refusal must name the rule that was broken, got {got:?}"
    );

    // The health check the reference already named is untouched, and a repeat of
    // the ORIGINAL request still reports it rather than a refusal.
    let repeated = create_health_check(
        &router,
        "foreign-before-conflict",
        "<Type>TCP</Type><IPAddress>192.0.2.20</IPAddress><Port>22</Port>",
    )
    .await;
    assert_eq!(
        (repeated.status, health_check_id(&repeated, "the repeat")),
        (201, id),
        "the repeated create must report the health check the reference names; body {}",
        repeated.body
    );
}

#[tokio::test]
async fn an_update_that_would_leave_a_foreign_member_is_refused_in_the_same_words() {
    let router = router();
    let created = create_health_check(
        &router,
        "foreign-member-update",
        "<Type>TCP</Type><IPAddress>192.0.2.21</IPAddress><Port>22</Port>",
    )
    .await;
    assert_eq!(
        created.status, 201,
        "expected 201 from CreateHealthCheck, got {} with body {}",
        created.status, created.body
    );
    let id = health_check_id(&created, "the updated health check");

    // Each element an update can add to this check that its type has no behaviour
    // for, refused with the sentence the create states.
    let rows = [
        (
            "a resource path on a TCP check",
            "<ResourcePath>/healthz</ResourcePath>",
            "TCP health checks must not have a resource path specified.",
        ),
        (
            "a search string on a TCP check",
            "<SearchString>SERVING</SearchString>",
            "TCP health checks must not have a search string specified.",
        ),
        (
            "SNI on a TCP check",
            "<EnableSNI>true</EnableSNI>",
            "Invalid parameter : Health checks with TCP type must not enable SNI support.",
        ),
    ];
    for (case, elements, message) in rows {
        let reply = update_health_check(&router, &id, elements).await;
        assert_eq!(
            (reply.status, reply.error_code()),
            (400, "InvalidInput"),
            "case {case:?}: expected 400 InvalidInput, got body {}",
            reply.body
        );
        let got = message_of(&reply, case);
        assert_eq!(
            got, message,
            "case {case:?}: expected the message {message:?}, got {got:?}"
        );
    }

    // The refused updates left the health check as it was: the configuration still
    // carries no resource path and the version never moved.
    let read = call(
        &router,
        "GET",
        &format!("/2013-04-01/healthcheck/{id}"),
        "",
    )
    .await;
    assert_eq!(
        (
            read.first("HealthCheckConfig/ResourcePath"),
            read.first("HealthCheckVersion")
        ),
        (None, Some("1")),
        "a refused update must leave the health check untouched; body {}",
        read.body
    );
}

#[tokio::test]
async fn the_same_member_is_served_on_a_type_that_has_it() {
    let router = router();

    // The controls: every member the table refuses above, on a type whose
    // behaviour it describes, is accepted and read back off the created check.
    let rows = [
        (
            "a resource path on an HTTP check",
            "<Type>HTTP</Type><IPAddress>192.0.2.30</IPAddress><Port>80</Port>\
             <ResourcePath>/healthz</ResourcePath>",
            "HealthCheckConfig/ResourcePath",
            "/healthz",
        ),
        (
            "a search string on a string-match check",
            "<Type>HTTP_STR_MATCH</Type><IPAddress>192.0.2.31</IPAddress><Port>80</Port>\
             <SearchString>SERVING</SearchString>",
            "HealthCheckConfig/SearchString",
            "SERVING",
        ),
        (
            "a health threshold on a calculated check",
            "<Type>CALCULATED</Type><HealthThreshold>0</HealthThreshold>",
            "HealthCheckConfig/HealthThreshold",
            "0",
        ),
        (
            "an alarm on an alarm-reading check",
            "<Type>CLOUDWATCH_METRIC</Type>\
             <AlarmIdentifier><Region>us-east-1</Region><Name>unhealthy</Name></AlarmIdentifier>",
            "AlarmIdentifier/Name",
            "unhealthy",
        ),
        (
            "SNI on a TLS check",
            "<Type>HTTPS</Type>\
             <FullyQualifiedDomainName>sni.example.com</FullyQualifiedDomainName>\
             <Port>443</Port><EnableSNI>true</EnableSNI>",
            "HealthCheckConfig/EnableSNI",
            "true",
        ),
        (
            "a routing control on a recovery-control check",
            "<Type>RECOVERY_CONTROL</Type>\
             <RoutingControlArn>arn:aws:route53-recovery-control::111122223333:controlpanel/\
             0123456789abcdef/routingcontrol/abcdef0123456789</RoutingControlArn>",
            "HealthCheckConfig/Type",
            "RECOVERY_CONTROL",
        ),
    ];
    for (index, (case, config, path, expected)) in rows.into_iter().enumerate() {
        let reply = create_health_check(&router, &format!("own-member-{index}"), config).await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: expected 201 from CreateHealthCheck, got {} with body {}",
            reply.status, reply.body
        );
        let id = health_check_id(&reply, case);
        let read = call(
            &router,
            "GET",
            &format!("/2013-04-01/healthcheck/{id}"),
            "",
        )
        .await;
        assert_eq!(
            read.first(path),
            Some(expected),
            "case {case:?}: the stored check must report {path} {expected:?}; body {}",
            read.body
        );
    }
}
