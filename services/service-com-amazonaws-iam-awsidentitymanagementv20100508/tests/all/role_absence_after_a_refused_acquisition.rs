// SPDX-License-Identifier: CC0-1.0

//! What the account holds after `AcquireRole` refused the RENDER, end to end over the
//! awsQuery wire.
//!
//! The rules asserted here:
//!
//! 1. How many of `ReplacementValueEntry$Values`' values a parameter takes is the
//!    parameter's own `Type`: the types that are not list types (`String`, `Number`, `Arn`
//!    of `parameterTypeType`) each take exactly ONE value, so a request supplying several
//!    for one of them is a request the template cannot be rendered with — "an invalid or
//!    out-of-range value was supplied for an input parameter"
//!    (`InvalidInputException`): HTTP 400, sender-classified, awsQuery `Code`
//!    `InvalidInput`, worded `Failed to render template: Parameter <parameterName> expects
//!    single value, got <count>` with the parameter's name and the number of values the
//!    request supplied for it as its only variable parts.
//! 2. A refused acquisition creates nothing, so the account holds NO role under the name
//!    that acquisition would have rendered: `GetRole` naming it is refused with the
//!    modelled `NoSuchEntityException` (HTTP 404, sender-classified, awsQuery `Code`
//!    `NoSuchEntity`), worded `The role with name <RoleName> cannot be found.` with the
//!    name taken from the REQUEST, and `ListRoles` does not report it either. A client
//!    that probes for the residue of a failed acquire must see none, so its cleanup and
//!    retry logic runs.
//!
//! The complement in the second suite keeps the 404 about the refusal rather than about
//! acquisitions in general: the very same request, with ONE value for that parameter,
//! creates the role and `GetRole` then reports it under that name.
//!
//! Each suite is a TABLE whose rows differ along what the rules generalise over: which
//! template is acquired (three published ones and the account's own recorded fixture),
//! which of the template's single-valued parameters the request over-supplies (the name
//! the role is rendered under, the account the trust policy is narrowed to, a bucket an
//! embedded policy names, the service principal a trust policy names, and a parameter
//! substituted into the name, the path, the description and the tags), and how many values
//! it supplies for it.
//!
//! The awsQuery harness (`call`, `element`, `elements`, `error_code`,
//! `router_with_engine`) is the one `tests/all/user_lifecycle.rs` owns; `acquire` (the
//! `ReplacementValues` map encoding), `seed` (a template written straight into the
//! account's own store) and `template` (the fixture template version) are the ones
//! `tests/all/role_template_acquisition.rs` owns. The refusal wording is written out here
//! rather than read from the implementation's constants, so a reworded constant fails here
//! instead of agreeing with itself.

use smithy_server_runtime::MultiServiceRouter;

use crate::published_role_template_acquisition::POWER_USER_TEMPLATE_ARN;
use crate::role_template_acquisition::{
    DEFAULT_MINOR_VERSION, TEMPLATE_ARN, acquire, seed, template,
};
use crate::user_lifecycle::{call, element, elements, error_code, router_with_engine};

/// The ARN the Amazon RDS snapshot-export role template is published under, as
/// `PublishedRoleTemplate::arn` builds one:
/// `arn:aws:iam::aws:role-template/<managing service>/<name>:<major version>`.
///
/// SOURCE: `state::PUBLISHED_ROLE_TEMPLATES`, the entry whose parameters are `RoleName`,
/// `accountId` and `bucketName`.
const RDS_EXPORT_TEMPLATE_ARN: &str =
    "arn:aws:iam::aws:role-template/rds.amazonaws.com/AmazonRDSExportToS3RoleTemplate:1";

/// The ARN the AWS Secrets Manager rotation role template is published under.
const ROTATION_TEMPLATE_ARN: &str =
    "arn:aws:iam::aws:role-template/secretsmanager.amazonaws.com/AWSSecretsManagerRotationRoleTemplate:1";

/// An account whose resources a published template's trust policy is narrowed to — a value
/// the REQUEST supplies, not this account's own id.
const SOURCE_ACCOUNT: &str = "111122223333";

/// How many values a row supplies for the single-valued parameter it over-supplies: the
/// smallest over-supply, a middle count, and the published maximum of
/// `replacementValueListType` (`ReplacementValueEntry$Values`, len 1..20).
const SUPPLIED_COUNTS: &[usize] = &[2, 3, 20];

/// One row: a template, the replacement values it renders a role from (one value each),
/// the parameter the row supplies several values for, and the name the template renders
/// from those values.
struct Row {
    case: &'static str,
    /// Whether the account must RECORD the template first — a published one needs nothing
    /// recorded, the fixture template is the account's own.
    seeded: bool,
    template_arn: &'static str,
    values: &'static [(&'static str, &'static [&'static str])],
    over_supplied: &'static str,
    role_name: &'static str,
}

/// The rows, spanning the templates and the parameter positions the rule holds over.
const ROWS: &[Row] = &[
    Row {
        case: "the RDS export template's bucket name",
        seeded: false,
        template_arn: RDS_EXPORT_TEMPLATE_ARN,
        values: &[
            ("RoleName", &["rds-export-role"]),
            ("accountId", &[SOURCE_ACCOUNT]),
            ("bucketName", &["snapshot-exports"]),
        ],
        over_supplied: "bucketName",
        role_name: "rds-export-role",
    },
    Row {
        case: "the RDS export template's role name",
        seeded: false,
        template_arn: RDS_EXPORT_TEMPLATE_ARN,
        values: &[
            ("RoleName", &["rds-export-role"]),
            ("accountId", &[SOURCE_ACCOUNT]),
            ("bucketName", &["snapshot-exports"]),
        ],
        over_supplied: "RoleName",
        role_name: "rds-export-role",
    },
    Row {
        case: "the RDS export template's account",
        seeded: false,
        template_arn: RDS_EXPORT_TEMPLATE_ARN,
        values: &[
            ("RoleName", &["rds-export-role"]),
            ("accountId", &[SOURCE_ACCOUNT]),
            ("bucketName", &["snapshot-exports"]),
        ],
        over_supplied: "accountId",
        role_name: "rds-export-role",
    },
    Row {
        case: "the power-user template's trusted service principal",
        seeded: false,
        template_arn: POWER_USER_TEMPLATE_ARN,
        values: &[
            ("AWSServiceName", &["lambda.amazonaws.com"]),
            ("RoleName", &["power_user.role-1"]),
        ],
        over_supplied: "AWSServiceName",
        role_name: "power_user.role-1",
    },
    Row {
        case: "the rotation template's Region",
        seeded: false,
        template_arn: ROTATION_TEMPLATE_ARN,
        values: &[
            ("RoleName", &["secret-rotation-role"]),
            ("accountId", &[SOURCE_ACCOUNT]),
            ("region", &["us-east-1"]),
        ],
        over_supplied: "region",
        role_name: "secret-rotation-role",
    },
    Row {
        case: "the account's own template, in the name, path, description and tags at once",
        seeded: true,
        template_arn: TEMPLATE_ARN,
        values: &[("Team", &["Alpha"]), ("Regions", &["us-east-1"])],
        over_supplied: "Team",
        role_name: "Partner-Alpha-Deploy",
    },
];

/// The whole refusal a render handed several values for a single-valued parameter answers
/// with, as AWS words it: the fixed text `Failed to render template: Parameter `,
/// ` expects single value, got ` and the parameter's name and the supplied count as its
/// variable parts.
fn single_value_message(parameter_name: &str, supplied: usize) -> String {
    format!(
        "Failed to render template: Parameter {parameter_name} expects single value, got \
         {supplied}"
    )
}

/// The whole refusal a read of a role the account does not hold answers with, as AWS words
/// it: the fixed text `The role with name ` and ` cannot be found.` around the name the
/// REQUEST supplied.
fn absent_role_message(requested: &str) -> String {
    format!("The role with name {requested} cannot be found.")
}

/// The replacement values of `row`, with `row.over_supplied` carrying `supplied` copies of
/// its value — the repeated `ReplacementValues.entry.<n>.value.Values.member.<m>` a client
/// over-supplies a parameter with.
fn over_supplied_values<'a>(
    row: &'a Row,
    repeated: &'a [&'a str],
) -> Vec<(&'a str, &'a [&'a str])> {
    row.values
        .iter()
        .map(|(name, values)| {
            if *name == row.over_supplied {
                (*name, repeated)
            } else {
                (*name, *values)
            }
        })
        .collect()
}

/// Assert `GetRole` reports no role under `requested`: the modelled `NoSuchEntity`
/// envelope, naming the role exactly as the request spelled it.
async fn assert_get_role_is_not_found(router: &MultiServiceRouter, case: &str, requested: &str) {
    let (status, body) = call(router, "GetRole", &[("RoleName", requested)]).await;
    assert_eq!(
        status, 404,
        "case {case:?}: expected GetRole 404 for a role no served call created, got \
         {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "NoSuchEntity",
        "case {case:?}: expected the modelled awsQuery code NoSuchEntity, got {:?}: {body}",
        error_code(&body)
    );
    assert_eq!(
        element(&body, "Type"),
        "Sender",
        "case {case:?}: expected the refusal classified Sender, got {:?}: {body}",
        element(&body, "Type")
    );
    let expected = absent_role_message(requested);
    assert_eq!(
        element(&body, "Message"),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        element(&body, "Message")
    );
}

/// The role names the account reports through `ListRoles`, read over the wire rather than
/// out of the store.
async fn listed_roles(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let (status, body) = call(router, "ListRoles", &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListRoles must answer 200, got {status}: {body}"
    );
    elements(&body, "RoleName")
}

/// RULES 1 and 2: several values for a parameter the template defines as a single value
/// fails the render, and the refused acquisition creates nothing — so the name it would
/// have rendered resolves nowhere, however many values the request over-supplied.
#[tokio::test]
async fn an_over_supplied_replacement_value_is_refused_and_creates_no_role() {
    for row in ROWS {
        for supplied in SUPPLIED_COUNTS {
            let case = format!("{} with {supplied} values", row.case);
            // A router of its own per case, so one case's state never explains another's.
            let (router, engine) = router_with_engine();
            if row.seeded {
                seed(&engine, row.template_arn, &template(DEFAULT_MINOR_VERSION));
            }
            let single = row
                .values
                .iter()
                .find(|(name, _)| *name == row.over_supplied)
                .map(|(_, values)| values[0])
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the row must supply the parameter it over-supplies")
                });
            let repeated: Vec<&str> = (0..*supplied).map(|_| single).collect();
            let values = over_supplied_values(row, &repeated);

            let (status, body) = acquire(&router, None, row.template_arn, None, &values).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status}: {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidInput",
                "case {case:?}: expected the modelled awsQuery code InvalidInput, got {:?}: {body}",
                error_code(&body)
            );
            assert_eq!(
                element(&body, "Type"),
                "Sender",
                "case {case:?}: expected the refusal classified Sender, got {:?}: {body}",
                element(&body, "Type")
            );
            let expected = single_value_message(row.over_supplied, *supplied);
            assert_eq!(
                element(&body, "Message"),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                element(&body, "Message")
            );

            // The refused acquisition left no residue: the name it would have rendered is
            // held by nothing, however a later read spells it, and the account reports no
            // role at all.
            for requested in [
                row.role_name.to_string(),
                row.role_name.to_ascii_uppercase(),
                row.role_name.to_ascii_lowercase(),
            ] {
                assert_get_role_is_not_found(
                    &router,
                    &format!("{case} read as {requested:?}"),
                    &requested,
                )
                .await;
            }
            // The listing reports the roles the account holds — the service-linked roles
            // it starts with — and none under the refused rendering's name, whatever case
            // it is spelled in ("user names and role names are not distinguished by
            // case").
            let listing = listed_roles(&router, &case).await;
            assert!(
                !listing
                    .iter()
                    .any(|held| held.eq_ignore_ascii_case(row.role_name)),
                "case {case:?}: a refused acquisition creates no role under \
                 {:?}, got {listing:?}",
                row.role_name
            );
        }
    }
}

/// The complement of RULE 2: the SAME acquisition, with one value for that parameter,
/// creates the role the template describes — so the refusal above is about the
/// over-supplied value rather than about the acquisition, and `GetRole` reports the role
/// under the rendered name.
#[tokio::test]
async fn the_same_acquisition_with_one_value_creates_the_role_the_read_reports() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        if row.seeded {
            seed(&engine, row.template_arn, &template(DEFAULT_MINOR_VERSION));
        }

        let values: Vec<(&str, &[&str])> = row
            .values
            .iter()
            .map(|(name, values)| (*name, *values))
            .collect();
        let (status, body) = acquire(&router, None, row.template_arn, None, &values).await;
        assert_eq!(
            status, 200,
            "case {case:?}: one value per single-valued parameter renders, got {status}: {body}"
        );
        assert_eq!(
            element(&body, "RoleName"),
            row.role_name,
            "case {case:?}: expected the rendered name {:?}, got {:?}",
            row.role_name,
            element(&body, "RoleName")
        );

        let (status, read) = call(&router, "GetRole", &[("RoleName", row.role_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the created role must read back, got {status}: {read}"
        );
        assert_eq!(
            element(&read, "RoleName"),
            row.role_name,
            "case {case:?}: expected GetRole to report {:?}, got {:?}",
            row.role_name,
            element(&read, "RoleName")
        );
        let listing = listed_roles(&router, case).await;
        assert!(
            listing.iter().any(|held| held == row.role_name),
            "case {case:?}: expected the created role in the listing, got {listing:?}"
        );
    }
}
