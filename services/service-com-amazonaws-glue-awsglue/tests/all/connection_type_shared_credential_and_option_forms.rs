// SPDX-License-Identifier: CC0-1.0

//! The SHARED descriptors a `DescribeConnectionType` answers beside a connector's own catalog:
//! the stored secret a create may hold the credentials in, the version of the provider's API an
//! entity is read through, and the entity option itself.
//!
//! The rules under test, each one level above the connectors that showed it:
//!
//! * the stored secret names a secret of the service that HOLDS secrets, so the form the catalog
//!   publishes for it — the pattern and what that pattern requires of the value — is that
//!   service's own ARN wherever the document reports the property, and the ARN form of an IAM
//!   resource belongs to the one property whose value names a role;
//! * the version of the provider's API is the version an entity is READ through, so a connector
//!   that records the versions it reads through publishes them with that data operation, with
//!   what each version is and with the one a job that names none reads through;
//! * the entity a job works on is addressed by the name the source's own API gives it, and such a
//!   name has a FORM, so the option publishes the pattern a client matches the value against.
//!
//! The rows differ along what the rules generalise over: how the connector's source is reached (a
//! vendor's API, a JDBC engine, a document store, a connector published by the protocol it
//! speaks), whether its row records a form, a requirement or a version list of its own, and how
//! many versions it records. Each table carries a connector the recordings these rows come from do
//! not cite, which is what shows a row recording nothing is still answered the shared descriptor.
//!
//! The members read (`AuthenticationConfiguration$SecretArn`, `ConnectionProperties$ROLE_ARN`,
//! `ConnectionOptions`) and the per-property fields (`Required`, `DefaultValue`, `AllowedValues`,
//! `DataOperationScopes`, `Validations`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,AllowedValue,Validation")`).

use fancy_regex::Regex;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_type_vendor_recorded_rows::scopes_of;
use crate::wire::{emulator, ok, string_list};

/// Read one connection type's published catalog, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// What the catalog states the value of the stored secret must be.
const SECRETS_MANAGER_ARN_VALIDATION: &str = "Entry must be in SecretsManager ARN format";

/// What it states the value of the role a connection is reached as must be.
const IAM_ARN_VALIDATION: &str = "Entry must be in IAM ARN format";

/// The kind of check the catalog publishes for a value that has a form
/// (`Validation$ValidationType`).
const REGEX: &str = "REGEX";

/// One connection type whose stored secret the suite reads, and whether a create of it has to
/// name that secret.
struct SecretRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// Whether the catalog records that a create of this connector names the secret.
    required: bool,
    /// What the published form states of the value, which the catalog records per kind of
    /// connector.
    validation: &'static str,
}

/// One row per way a connection's source is reached, because the form of the stored secret
/// follows none of them: three connectors read over a vendor's own API — two whose rows record
/// that a create names the secret and one that records nothing of the secret at all — a
/// relational engine reached over JDBC, a document store, and a connector the catalog publishes
/// by the protocol it speaks.
const SECRET_ROWS: &[SecretRow] = &[
    SecretRow {
        case: "a SaaS source authorized through its provider's authorization server",
        connection_type: "ADOBEANALYTICS",
        required: true,
        validation: SECRETS_MANAGER_ARN_VALIDATION,
    },
    SecretRow {
        case: "a SaaS source read with the token its provider issues",
        connection_type: "CIRCLECI",
        required: true,
        validation: SECRETS_MANAGER_ARN_VALIDATION,
    },
    SecretRow {
        case: "a SaaS source whose row records nothing of the secret",
        connection_type: "FRESHSALES",
        required: false,
        validation: SECRETS_MANAGER_ARN_VALIDATION,
    },
    SecretRow {
        case: "a relational engine reached over JDBC",
        connection_type: "MYSQL",
        required: false,
        validation: SECRETS_MANAGER_ARN_VALIDATION,
    },
    SecretRow {
        // A document store whose row records no form of the secret: the rows of the two stores
        // reached by one connection string each record one of their own, which their own rows
        // publish over this one.
        case: "a document store reached with its own API token",
        connection_type: "AZURECOSMOS",
        required: false,
        validation: SECRETS_MANAGER_ARN_VALIDATION,
    },
    SecretRow {
        // The one kind of connector whose own form states what every ARN-valued property of such
        // a document states ([`IAM_ARN_VALIDATION`]), published beside the pattern that kind
        // records: the value it admits is a secret's own ARN just the same.
        case: "a connector published by the protocol it speaks",
        connection_type: "TYPEFORM",
        required: false,
        validation: IAM_ARN_VALIDATION,
    },
];

/// The stored secret is published with the form its kind of connector records, and the published
/// pattern admits exactly the value that property holds wherever the document reports it: a secret
/// of the service that holds secrets, and no role of the account.
#[tokio::test]
async fn the_stored_secret_states_the_form_of_a_secrets_manager_arn() {
    let router = emulator();

    for row in SECRET_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let secret = &read["AuthenticationConfiguration"]["SecretArn"];
        assert_eq!(
            secret.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected the secret of {} due of every create: {}, got {secret}",
            row.connection_type,
            row.required
        );
        let validation = &secret["Validations"][0];
        assert_eq!(
            validation.get("ValidationType").and_then(Value::as_str),
            Some(REGEX),
            "case {case:?}: the secret's form is published as a pattern, got {validation}"
        );
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(row.validation),
            "case {case:?}: expected the form stated as {:?}, got {validation}",
            row.validation
        );
        let patterns = string_list(validation, "Patterns");
        let published = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a pattern, got {patterns:?} ({error})")
        });
        let secret_arn = "arn:aws:secretsmanager:us-east-1:000000000000:secret:connector-AbCdEf";
        assert!(
            published.is_match(secret_arn).unwrap_or(false),
            "case {case:?}: the published form must admit {secret_arn:?}, got {:?}",
            patterns[0]
        );
        let role_arn = "arn:aws:iam::000000000000:role/service-role/AWSGlueServiceRole";
        assert!(
            !published.is_match(role_arn).unwrap_or(false),
            "case {case:?}: the published form must reject {role_arn:?}, which is no secret, got \
             {:?}",
            patterns[0]
        );
    }
}

/// The ARN form of an IAM resource is published for the one property whose value names a role,
/// and for no other: the two ARN-valued properties of one read state the form of the resource
/// each of them names.
#[tokio::test]
async fn the_role_a_connection_is_reached_as_states_the_iam_arn_form() {
    let router = emulator();

    for connection_type in ["CIRCLECI", "DATADOG", "MONGODB"] {
        let read = describe(&router, connection_type).await;
        let role = &read["ConnectionProperties"]["ROLE_ARN"];
        let validation = &role["Validations"][0];
        assert_eq!(
            validation.get("Description").and_then(Value::as_str),
            Some(IAM_ARN_VALIDATION),
            "case {connection_type}: the role states the form of an IAM resource's ARN, got \
             {validation}"
        );
    }
}

/// One connection type's published API-version option: the versions its catalog records, what
/// each of them is, the version a job that names none reads through, and whether a create has to
/// state one.
struct VersionRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The versions the catalog publishes, each with the account it publishes beside it.
    versions: &'static [(&'static str, &'static str)],
    /// The version a job that states none reads through, where the catalog publishes one.
    default_value: Option<&'static str>,
    /// Whether a job has to state the version.
    required: bool,
    /// The data operations the option applies to.
    scopes: &'static [&'static str],
}

/// One row per shape of recorded version list: a connector recording two versions of its
/// provider's API, one recording a single version, one whose list the recordings this suite was
/// written for do not cite, and one whose row records no version at all — whose option is the one
/// every source read over a vendor's API carries, with neither values nor a data operation of its
/// own.
const VERSION_ROWS: &[VersionRow] = &[
    VersionRow {
        case: "a connector reading through either of two releases of its provider's API",
        connection_type: "DATADOG",
        versions: &[
            ("v1", "The v1 release of the Datadog API."),
            ("v2", "The v2 release of the Datadog API."),
        ],
        default_value: Some("v2"),
        required: true,
        scopes: &[READ],
    },
    VersionRow {
        case: "a connector reading through the one release its provider serves",
        connection_type: "CIRCLECI",
        versions: &[("v2", "The v2 release of the CircleCI API.")],
        default_value: Some("v2"),
        required: true,
        scopes: &[READ],
    },
    VersionRow {
        case: "a connector the recordings these rows come from do not cite",
        connection_type: "BLACKBAUD",
        versions: &[("v1", "The v1 release of the Blackbaud SKY API.")],
        default_value: Some("v1"),
        required: true,
        scopes: &[READ],
    },
    VersionRow {
        case: "a connector whose row records no version of its provider's API",
        connection_type: "DYNATRACE",
        versions: &[],
        default_value: None,
        required: false,
        scopes: &[],
    },
];

/// The data operation the version option applies to where a connector's row records the versions
/// it reads through: the one the entity is READ through.
const READ: &str = "READ";

/// The version of a provider's API is published with the versions the connector reads through,
/// what each of them is, the one a job that names none reads through — and with the operation it
/// applies to, which is the one the entity is read through.
#[tokio::test]
async fn the_version_option_is_published_with_its_versions_and_the_operation_it_applies_to() {
    let router = emulator();

    for row in VERSION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let version = &read["ConnectionOptions"]["API_VERSION"];
        assert_eq!(
            scopes_of(version),
            row.scopes
                .iter()
                .map(|scope| (*scope).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the option to apply to {:?}, got {version}",
            row.scopes
        );
        assert_eq!(
            version.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected the version due of every job: {}, got {version}",
            row.required
        );
        assert_eq!(
            version.get("DefaultValue").and_then(Value::as_str),
            row.default_value,
            "case {case:?}: expected the version a job that names none reads through to be {:?}, \
             got {version}",
            row.default_value
        );
        let published: Vec<(String, String)> = version["AllowedValues"]
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .map(|value| {
                        (
                            value["Value"].as_str().unwrap_or_default().to_string(),
                            value["Description"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let expected: Vec<(String, String)> = row
            .versions
            .iter()
            .map(|(value, description)| ((*value).to_string(), (*description).to_string()))
            .collect();
        assert_eq!(
            published, expected,
            "case {case:?}: expected the versions {expected:?}, each with what it is, got {version}"
        );
    }
}

/// One value an entity name may be written as, and whether the published form admits it.
struct NameRow {
    /// What the row is about.
    case: &'static str,
    /// The value matched against the published pattern.
    value: &'static str,
    /// Whether that pattern admits it.
    admitted: bool,
}

/// One row per shape an entity name takes: a plain name, a name carrying the separators a nested
/// entity is addressed through, and values no entity is addressed by — one opening on a
/// separator and the empty name.
const ENTITY_NAMES: &[NameRow] = &[
    NameRow {
        case: "the name of an entity of the source's own API",
        value: "incidents",
        admitted: true,
    },
    NameRow {
        case: "a name written in the words the product names it by",
        value: "Monitor_Group",
        admitted: true,
    },
    NameRow {
        case: "a nested entity, addressed through the separators its API uses",
        value: "v2/incidents.attributes",
        admitted: true,
    },
    NameRow {
        case: "a name opening on a separator, which addresses no entity",
        value: "/incidents",
        admitted: false,
    },
    NameRow {
        case: "the empty name",
        value: "",
        admitted: false,
    },
];

/// The entity option publishes the form an entity name is written in, for every connector read
/// over a vendor's API — the connectors whose rows name the entity of their own product and the
/// ones whose rows record nothing of it alike.
#[tokio::test]
async fn the_entity_option_states_the_form_an_entity_name_takes() {
    let router = emulator();

    for connection_type in ["DATADOG", "CIRCLECI", "DYNATRACE", "PENDO"] {
        let read = describe(&router, connection_type).await;
        let entity = &read["ConnectionOptions"]["ENTITY_NAME"];
        let validation = &entity["Validations"][0];
        assert_eq!(
            validation.get("ValidationType").and_then(Value::as_str),
            Some(REGEX),
            "case {connection_type}: the entity's form is published as a pattern, got {entity}"
        );
        assert!(
            validation
                .get("Description")
                .and_then(Value::as_str)
                .is_some_and(|stated| !stated.is_empty()),
            "case {connection_type}: the published form states what it requires of the value, got \
             {validation}"
        );
        let patterns = string_list(validation, "Patterns");
        let published = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {connection_type}: expected a pattern, got {patterns:?} ({error})")
        });
        for name in ENTITY_NAMES {
            assert_eq!(
                published.is_match(name.value).unwrap_or(false),
                name.admitted,
                "case {connection_type} / {}: the published form must {} {:?}, got {:?}",
                name.case,
                if name.admitted { "admit" } else { "reject" },
                name.value,
                patterns[0]
            );
        }
    }
}
