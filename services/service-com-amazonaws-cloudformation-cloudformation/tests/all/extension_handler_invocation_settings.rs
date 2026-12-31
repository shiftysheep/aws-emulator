// SPDX-License-Identifier: CC0-1.0

//! What a registered extension version carries of the settings that describe an INVOCATION of
//! the extension's handlers: the execution role CloudFormation assumes to invoke them, and the
//! logging configuration the logs of those invocations go to.
//!
//! The rule every case here holds the service to: **a registration records the execution role
//! and the logging configuration the request named only for a kind of extension CloudFormation
//! invokes handlers of; a MODULE declares no handlers at all — it is a package of template
//! fragments CloudFormation splices into a template — so a module's registration keeps the
//! schema and the description it read out of the package and records NEITHER setting, whatever
//! the request spelled, and `DescribeType` reports neither for it.**
//!
//! The rows differ along what the rule generalises over: the extension KINDS the model admits
//! (`smithy_query(query="shape", shape="RegistryType")` reports `HOOK | MODULE | RESOURCE`),
//! whether the registration named those settings at all, and the values it named them with —
//! which are this suite's own, so nothing here can pass on a value another suite fixed.
//!
//! Every call goes through the real request path: the CloudFormation calls as form-encoded
//! bodies answered with the XML envelope, and each package staged with a client's own Amazon S3
//! `PutObject` through the same router.

use crate::extension_registrations::{
    create_package_bucket, describe_type, package_of, register_ok, schema_of, stage, Style,
    EVERY_HANDLER,
};
use crate::harness::{member, router_with_engine, xml_text};
use service_com_amazonaws_cloudformation_cloudformation::state::registry::registry_type;

/// The execution role one registration of this suite names, in the form `ExecutionRoleArn`'s
/// own pattern states (`^arn:.+:iam::[0-9]{12}:role/.+$`).
const EXECUTION_ROLE: &str = "arn:aws:iam::000000000000:role/extension-invocation";

/// The logging configuration one registration of this suite names.
const LOG_ROLE: &str = "arn:aws:iam::000000000000:role/extension-invocation-logs";
const LOG_GROUP: &str = "extension-invocation-log-group";

/// The members a registration that names the invocation settings carries.
fn invocation_settings() -> Vec<(String, String)> {
    vec![
        member("ExecutionRoleArn", EXECUTION_ROLE),
        member("LoggingConfig.LogRoleArn", LOG_ROLE),
        member("LoggingConfig.LogGroupName", LOG_GROUP),
    ]
}

/// One row: the extension a registration names, whether the request carried the invocation
/// settings, and whether the registry must then report them.
struct Row {
    case: &'static str,
    /// The kind the request names.
    type_kind: &'static str,
    type_name: &'static str,
    /// Whether the request carries the execution role and the logging configuration.
    names_them: bool,
    /// Whether `DescribeType` must report them back.
    reports_them: bool,
}

/// The kinds the model admits, each registered with the settings and without them.
///
/// Source for the kinds: `smithy_query(query="shape", shape="RegistryType")` — `HOOK | MODULE |
/// RESOURCE`. The MODULE rows are the ones the rule narrows; the Hook rows are a kind the issue
/// did not cite, and they keep the settings because a Hook IS invoked.
const ROWS: &[Row] = &[
    Row {
        case: "a resource type, whose handlers provision the resource",
        type_kind: registry_type::RESOURCE,
        type_name: "My::Invoked::Resource",
        names_them: true,
        reports_them: true,
    },
    Row {
        case: "a resource type registered without the settings",
        type_kind: registry_type::RESOURCE,
        type_name: "My::Bare::Resource",
        names_them: false,
        reports_them: false,
    },
    Row {
        case: "a Hook, which is invoked on a stack operation",
        type_kind: registry_type::HOOK,
        type_name: "My::Invoked::Hook",
        names_them: true,
        reports_them: true,
    },
    Row {
        case: "a Hook registered without the settings",
        type_kind: registry_type::HOOK,
        type_name: "My::Bare::Hook",
        names_them: false,
        reports_them: false,
    },
    Row {
        case: "a module, which declares no handlers to invoke",
        type_kind: registry_type::MODULE,
        type_name: "My::Spliced::Fragments::MODULE",
        names_them: true,
        reports_them: false,
    },
    Row {
        case: "a module registered without the settings",
        type_kind: registry_type::MODULE,
        type_name: "My::Bare::Fragments::MODULE",
        names_them: false,
        reports_them: false,
    },
];

#[tokio::test]
async fn only_an_extension_with_handlers_keeps_the_settings_its_registration_named() {
    let (router, _engine) = router_with_engine();
    create_package_bucket(&router).await;

    for row in ROWS {
        let schema = schema_of(row.type_name, EVERY_HANDLER);
        let key = format!("{}.zip", row.type_name.replace("::", "-"));
        stage(&router, &key, &package_of(Some(&schema))).await;
        let extra = match row.names_them {
            true => invocation_settings(),
            false => Vec::new(),
        };
        register_ok(
            row.case,
            &router,
            Some(row.type_kind),
            row.type_name,
            &Style::S3Uri.url(&key),
            &extra,
        )
        .await;

        let (status, body) = describe_type(&router, row.type_kind, row.type_name, None).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the registered extension readable, got {status} {body}",
            row.case
        );
        for (member_name, named) in [
            ("ExecutionRoleArn", EXECUTION_ROLE),
            ("LogRoleArn", LOG_ROLE),
            ("LogGroupName", LOG_GROUP),
        ] {
            let expected = (row.names_them && row.reports_them).then(|| named.to_string());
            let reported = xml_text(&body, member_name);
            assert_eq!(
                reported, expected,
                "case {:?}: expected {member_name} to be {expected:?}, got {reported:?} in \
                 {body}",
                row.case
            );
        }
        // What the registration read out of the package is kept whatever the settings did: the
        // schema is the extension itself, not a statement about invoking it.
        let reported_schema = xml_text(&body, "Schema");
        assert_eq!(
            reported_schema.as_deref(),
            Some(schema.as_str()),
            "case {:?}: expected the package's own schema reported, got {reported_schema:?} in \
             {body}",
            row.case
        );
    }
}
