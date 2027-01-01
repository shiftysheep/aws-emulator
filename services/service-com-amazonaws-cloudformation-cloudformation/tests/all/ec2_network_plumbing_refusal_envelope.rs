// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::EC2::CustomerGateway` and an `AWS::EC2::DHCPOptions` AMAZON EC2 refused report
//! on their `CREATE_FAILED` event, end to end over the awsQuery wire.
//!
//! RULE under test: **a resource provider reports a refused call as the exception its own SDK
//! client raised, and WHICH diagnostic that is belongs to the PROVIDER rather than to the
//! service it called: the providers of these two types word the attempt-counting shape —
//! `(Service: <service>, Status Code: <status>, Request ID: <id>) (SDK Attempt Count: <n>)`,
//! comma-separated, with no error code and no proxy among the fields — and the
//! `HandlerErrorCode` the failure is filed under is the class THAT provider maps the error code
//! to, which for a provider that maps none of the owning service's validation refusals is the
//! plugin's own class for a service that failed.**
//!
//! Why it matters: a client parses a rollback reason to recover the underlying service error and
//! branches on the class to decide whether the failure is worth retrying. A reason worded in a
//! shape AWS does not use fails such a parse outright, and a class of the wrong kind sends the
//! branch the wrong way — a caller fault read as a transient service exception, or the reverse.
//!
//! The rows differ along what the rule generalises over: WHICH type of that service failed (the
//! customer gateway, the DHCP options set), which call of it was refused, which property earned
//! the refusal, and the `HandlerErrorCode` class that type's provider files the refusal under —
//! the service-failed class for the provider that maps none of that service's parameter
//! refusals, the invalid-request class for the one that maps them.
//!
//! The LAUNCH TEMPLATE's and the VPC's providers are not among them: those word the
//! semicolon-separated shape with the error code and the proxy, which
//! `ec2_refused_resource_sdk_diagnostic.rs` pins — the shape belongs to the provider, which is
//! what these two rows and those three are together the evidence for.

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, create_stack, failed_resource_reason, quoted_and_class,
    router, REGION,
};

/// The SDK's own name for Amazon EC2, as the exception its SDK raises states it.
const EC2_SERVICE: &str = "Ec2";

/// The HTTP status Amazon EC2 answers a refused request with: `ec2Query` carries every
/// client-side refusal at 400.
const REFUSED_STATUS: u16 = 400;

/// The status a resource its provider could not create records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The two `HandlerErrorCode` classes these rows are filed under — both values of the model's
/// own `HandlerErrorCode` enum.
const GENERAL_SERVICE_EXCEPTION: &str = "GeneralServiceException";
const INVALID_REQUEST: &str = "InvalidRequest";

/// One row: the stack to deploy, the resource Amazon EC2 refuses, what its sentence must carry
/// of the value the declaration stated, and the class the type's provider files it under.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    logical_id: &'static str,
    /// The part of the declaration's own value that service's sentence names, which is what says
    /// the sentence is about the property this row declared.
    carries: &'static str,
    class: &'static str,
}

/// A customer gateway whose declared autonomous-system number is no such number, which that
/// service refuses on the VALUE of the parameter.
const UNREADABLE_ASN_TEMPLATE: &str = r#"{"Resources":{
    "Cgw":{"Type":"AWS::EC2::CustomerGateway","Properties":{
      "Type":"ipsec.1","BgpAsn":0,"IpAddress":"203.0.113.1"}}}}"#;

/// The same type refused on ANOTHER of its properties: an address that is no address at all.
const UNREADABLE_ADDRESS_TEMPLATE: &str = r#"{"Resources":{
    "Cgw":{"Type":"AWS::EC2::CustomerGateway","Properties":{
      "Type":"ipsec.1","BgpAsn":65000,"IpAddress":"not-an-ip-address"}}}}"#;

/// A DHCP options set whose declared NTP server is no address, which that service refuses on the
/// value of the option.
const UNREADABLE_NTP_TEMPLATE: &str = r#"{"Resources":{
    "Options":{"Type":"AWS::EC2::DHCPOptions","Properties":{
      "NtpServers":["not-an-ip-address"]}}}}"#;

const ROWS: &[Row] = &[
    Row {
        case: "a customer gateway whose declared BGP ASN is no autonomous-system number",
        stack: "ec2-cgw-unreadable-asn",
        template: UNREADABLE_ASN_TEMPLATE,
        logical_id: "Cgw",
        carries: "(0)",
        // Its provider maps none of that service's parameter refusals, so the plugin files the
        // exception it was handed under its class for a service that failed.
        class: GENERAL_SERVICE_EXCEPTION,
    },
    Row {
        case: "a customer gateway whose declared address is no address",
        stack: "ec2-cgw-unreadable-address",
        template: UNREADABLE_ADDRESS_TEMPLATE,
        logical_id: "Cgw",
        carries: "not-an-ip-address",
        class: GENERAL_SERVICE_EXCEPTION,
    },
    Row {
        case: "a DHCP options set whose declared NTP server is no address",
        stack: "ec2-dhcp-unreadable-ntp",
        template: UNREADABLE_NTP_TEMPLATE,
        logical_id: "Options",
        carries: "not-an-ip-address",
        // ...where the DHCP options set's provider maps them, and files the refusal under the
        // class the error code itself falls in.
        class: INVALID_REQUEST,
    },
];

#[tokio::test]
async fn a_refused_plumbing_resource_reports_the_attempt_counting_diagnostic() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (status_code, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            status_code, 200,
            "case {case:?}: CreateStack must answer 200, got {status_code} {created}"
        );
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.stack,
            row.logical_id,
            CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        assert!(
            quoted.contains(row.carries),
            "case {case:?}: expected the owning service's own sentence naming {:?}, got \
             {quoted:?}",
            row.carries
        );
        assert_sdk_diagnostic_with_attempts(case, &quoted, EC2_SERVICE, REFUSED_STATUS);
        assert_eq!(
            class, row.class,
            "case {case:?}: expected the {} class, got {class:?}",
            row.class
        );
    }
}
