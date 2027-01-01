// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the WORDING, the LABEL and the FLAGS a `DescribeConnectionType` answers
//! for the members every connection type's configuration carries, beside the per-connector
//! entries the catalog records.
//!
//! The rule under test: every member of a read is published from the catalog's record of it —
//! the connector's own entry where one is recorded for that member, and otherwise the one
//! account the catalog publishes for that member of EVERY type — so no member is answered with
//! prose, a label, a flag or a form composed about it. Concretely: the stored secret is
//! published under the label its kind of connector records, with the form of an ARN of this
//! cloud and the partitions that form admits; the client application the CALLER registered is
//! described by naming the provider it was built with; the tokens of an OAuth2 connection are
//! described as the catalog names them; whether the connector retrieves the resources of its
//! source is published for every type; and a connector whose entry records that a create WRITES
//! the address of the provider's token endpoint publishes it as a value the caller supplies,
//! with that provider's own form.
//!
//! The suites are tables whose rows differ along what the rule generalises over: the kind of
//! connector read (a catalogued SaaS source, a relational engine, a document store, a published
//! REST integration), which member the account is read on, whether the connector's own entry
//! records that member or leaves the shared one, and whether a value is the caller's to write.
//!
//! The members read (`AuthenticationConfiguration$SecretArn`, `$OAuth2Properties`,
//! `Capabilities$SupportsResourceRetrieval`) and the per-property fields (`Description`,
//! `DisplayName`, `Required`, `PropertyType`, `Validations`, `ConditionallyRequired`) are the
//! modelled ones (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration,Capabilities")`).

use fancy_regex::Regex;
use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::CONNECTOR_PROFILES;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{emulator, ok, string_list};

/// Read one connection type's published configuration, which must be answered.
async fn describe(router: &MultiServiceRouter, connection_type: &str) -> Value {
    ok(
        router,
        "DescribeConnectionType",
        &json!({ "ConnectionType": connection_type }),
    )
    .await
}

/// What the catalog states the STORED SECRET must be for a connector it CATALOGUES: the ARN of a
/// secret of the service that holds it, which is what the pattern published beside it admits.
const SECRET_ARN_VALIDATION_DESCRIPTION: &str = "Entry must be in SecretsManager ARN format";

/// What it states for the same property on a connector published BY THE PROTOCOL its connector
/// speaks: the sentence recorded beside that kind's own pattern, which the catalog states of every
/// ARN-valued property of such a document.
const REST_CONNECTOR_SECRET_ARN_VALIDATION_DESCRIPTION: &str = "Entry must be in IAM ARN format";

/// The label the catalog publishes the stored secret under for a connector it CATALOGUES.
const SECRET_ARN_DISPLAY_NAME: &str = "AWS Secret Manager ARN";

/// The label it publishes for the same property on a connector reached by calling the
/// provider's own API with the key that provider issues.
const REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME: &str = "AWS Secret";

/// One row of the stored-secret table: a connection type and the label its kind of connector
/// records for the secret its credentials may be held in.
struct SecretRow {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The label the catalog publishes the secret under for that kind of connector.
    display_name: &'static str,
    /// What the form published beside it requires of the value, which the catalog records per
    /// kind of connector beside the label.
    validation: &'static str,
}

/// One row per kind of connector the catalog serves: three it catalogues itself, reached three
/// different ways, and one it publishes as a REST integration.
const SECRET_ROWS: &[SecretRow] = &[
    SecretRow {
        case: "a SaaS source read over the vendor's API",
        connection_type: "ADOBEANALYTICS",
        display_name: SECRET_ARN_DISPLAY_NAME,
        validation: SECRET_ARN_VALIDATION_DESCRIPTION,
    },
    SecretRow {
        case: "a relational engine reached over JDBC",
        connection_type: "MYSQL",
        display_name: SECRET_ARN_DISPLAY_NAME,
        validation: SECRET_ARN_VALIDATION_DESCRIPTION,
    },
    SecretRow {
        // A document store whose row records no form of the secret: the rows of the two stores
        // reached by one connection string each record one of their own, which their own rows
        // publish over this one.
        case: "a document store reached with its own API token",
        connection_type: "AZURECOSMOS",
        display_name: SECRET_ARN_DISPLAY_NAME,
        validation: SECRET_ARN_VALIDATION_DESCRIPTION,
    },
    SecretRow {
        case: "a connector published as a REST integration",
        connection_type: "TYPEFORM",
        display_name: REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME,
        validation: REST_CONNECTOR_SECRET_ARN_VALIDATION_DESCRIPTION,
    },
];

/// One value an ARN-valued property may be written as, and whether the published form admits
/// it, read on the form a connector the catalog CATALOGUES publishes: the four partitions that
/// form names, a partition it does not name, and two values that are no secret ARN at all.
const SECRET_FORMS: &[(&str, bool)] = &[
    ("arn:aws:secretsmanager:us-east-1:000000000000:secret:glue", true),
    ("arn:aws-cn:secretsmanager:cn-north-1:000000000000:secret:glue", true),
    ("arn:aws-us-gov:secretsmanager:us-gov-west-1:000000000000:secret:glue", true),
    ("arn:aws-eusc:secretsmanager:eusc-de-east-1:000000000000:secret:glue", true),
    ("arn:aws-iso-e:secretsmanager:eu-isoe-west-1:000000000000:secret:glue", false),
    ("arn:aws-nowhere:secretsmanager:us-east-1:000000000000:secret:glue", false),
    ("arn:aws:s3:::glue", false),
    ("glue", false),
];

/// The isolated partition, which the form a connector reached by its OWN key publishes names
/// beside the four.
const ISOLATED_PARTITION_SECRET: &str =
    "arn:aws-iso-e:secretsmanager:eu-isoe-west-1:000000000000:secret:glue";

/// The stored secret is published under the label the catalog records for that kind of
/// connector, at the position it records, with the form of an ARN of this cloud and the
/// partitions that form names.
#[tokio::test]
async fn the_stored_secret_is_published_as_the_catalog_records_it() {
    let router = emulator();

    for row in SECRET_ROWS {
        let case = row.case;
        let secret = &describe(&router, row.connection_type).await["AuthenticationConfiguration"]
            ["SecretArn"];
        assert_eq!(
            secret.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the label {:?}, got {secret}",
            row.display_name
        );
        assert_eq!(
            secret.get("Order").and_then(Value::as_i64),
            Some(3),
            "case {case:?}: expected the secret presented at the position the catalog publishes \
             it at, got {secret}"
        );
        let validation = &secret["Validations"][0];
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
        for (value, admitted) in SECRET_FORMS {
            // The isolated partition is the one the two forms differ by: a connector reached by
            // its own key publishes it, a catalogued one does not.
            let admitted = *admitted
                || (*value == ISOLATED_PARTITION_SECRET
                    && row.display_name == REST_CONNECTOR_SECRET_ARN_DISPLAY_NAME);
            assert_eq!(
                published.is_match(value).unwrap_or(false),
                admitted,
                "case {case:?}: expected the published form to {} {value:?}, got {:?}",
                if admitted { "admit" } else { "reject" },
                patterns[0]
            );
        }
    }
}

/// Every requirement a connector's entry records names a member the configuration of that
/// connection type actually publishes, and the read answers it with the recorded value: a
/// recorded requirement whose member no descriptor matches would be a row the catalog keeps and
/// no read answers.
///
/// Read over EVERY row the catalog records, so a row added later is covered without this suite
/// naming it.
#[tokio::test]
async fn every_recorded_requirement_names_a_member_the_read_publishes() {
    let router = emulator();

    for profile in CONNECTOR_PROFILES {
        if profile.oauth2_requirements.is_empty() {
            continue;
        }
        let case = profile.connection_type;
        let read = describe(&router, case).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        for (member, required) in profile.oauth2_requirements {
            let descriptor = &oauth2[*member];
            assert_eq!(
                descriptor.get("Name").and_then(Value::as_str),
                Some(*member),
                "case {case}: expected the read to publish {member}, which this row records a \
                 requirement for, got {oauth2}"
            );
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(*required),
                "case {case}: expected {member} published with the requirement this row records: \
                 {required}, got {descriptor}"
            );
        }
    }
}

/// Every descriptor a connector's entry RESTATES names a member the shared configuration
/// already publishes an account of, and the read answers that account rather than an empty
/// one: a restating row whose member no shared descriptor matches would publish empty prose.
///
/// Read over EVERY row the catalog records, so a row added later is covered without this suite
/// naming it.
#[tokio::test]
async fn every_restated_member_is_published_with_the_shared_account() {
    let router = emulator();

    for profile in CONNECTOR_PROFILES {
        let restated: Vec<&str> = profile
            .oauth2_properties
            .iter()
            .filter(|spec| spec.description.is_empty())
            .map(|spec| spec.name)
            .collect();
        if restated.is_empty() {
            continue;
        }
        let case = profile.connection_type;
        let read = describe(&router, case).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        for member in restated {
            let published = oauth2[member].get("Description").and_then(Value::as_str);
            assert!(
                published.is_some_and(|account| !account.is_empty()),
                "case {case}: expected {member}, which this row restates, published with the \
                 account the configuration already holds, got {}",
                oauth2[member]
            );
        }
    }
}

/// One row of the client-application table: an OAuth2 connector, the PROVIDER the caller's own
/// connected app is registered with, and the requirements its entry records for that
/// application.
struct ClientApplicationRow {
    /// The type read.
    connection_type: &'static str,
    /// The provider that application was built with, as the catalog names it.
    connector: &'static str,
    /// Whether a create that presents the caller's own application has to name its id.
    client_id_required: bool,
    /// Whether such a create has to present that application's credential.
    client_secret_required: bool,
}

/// One row per requirement the catalog records for the caller's own connected app: connectors
/// leaving the shared requirements, one whose entry records the credential as NOT due, and one
/// whose row names the PROVIDER apart from the product the listing publishes the type under —
/// spanning one-word and several-word published names.
const CLIENT_APPLICATION_ROWS: &[ClientApplicationRow] = &[
    ClientApplicationRow {
        connection_type: "ADOBEANALYTICS",
        connector: "Adobe Analytics",
        client_id_required: true,
        client_secret_required: true,
    },
    // The CRM platform whose provider authorizes a caller through the client application this
    // service registered, so a create names no application id of its own.
    ClientApplicationRow {
        connection_type: "SALESFORCE",
        connector: "Salesforce",
        client_id_required: false,
        client_secret_required: true,
    },
    // The spreadsheet connector of the vendor whose authorization server authorizes a caller
    // that registers no connected app of its own: its rows record the credential of the
    // caller's application as NOT due, the same record every connector of that provider
    // carries.
    ClientApplicationRow {
        connection_type: "GOOGLESHEETS",
        connector: "Google Sheets",
        client_id_required: true,
        client_secret_required: false,
    },
    // The fundraising platform, whose connected app is registered with the VENDOR: the listing
    // publishes the type under the vendor's PRODUCT, and the app is the vendor's own.
    ClientApplicationRow {
        connection_type: "BLACKBAUD",
        connector: "Blackbaud",
        client_id_required: true,
        client_secret_required: true,
    },
    // The ERP suite, whose row names the provider the connected app is registered with as its
    // own catalog spells it and records neither half of that app as due of a create.
    ClientApplicationRow {
        connection_type: "NETSUITEERP",
        connector: "NetSuiteERP",
        client_id_required: false,
        client_secret_required: false,
    },
    // The warehouse whose row RESTATES the credential of the caller's own application, to
    // present it at a position of its own: restating it keeps the one account the
    // configuration publishes, so the two cannot drift apart.
    ClientApplicationRow {
        connection_type: "SNOWFLAKE",
        connector: "Snowflake",
        client_id_required: true,
        client_secret_required: false,
    },
];

/// The client application the CALLER registered with the provider is described by naming THAT
/// provider, and its id is labelled the way the catalog spells it; whether a create that
/// presents the application has to state it is the connector's own record, published beside the
/// case the requirement applies in.
#[tokio::test]
async fn the_callers_own_client_application_is_described_by_naming_the_connector() {
    let router = emulator();

    for row in CLIENT_APPLICATION_ROWS {
        let case = row.connection_type;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        let connector = row.connector;
        for (key, expected) in [
            (
                "UserManagedClientApplicationClientId",
                format!("Enter the clientId of your {connector} connected app."),
            ),
            (
                "UserManagedClientApplicationClientSecret",
                format!("Enter the ClientSecret of your {connector} connected app."),
            ),
            (
                "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
                format!("Enter the ClientSecret of your {connector} connected app."),
            ),
        ] {
            let descriptor = &oauth2[key];
            assert_eq!(
                descriptor.get("Description").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {case}: expected {key} described as {expected:?}, got {descriptor}"
            );
        }
        let client_id = &oauth2["UserManagedClientApplicationClientId"];
        assert_eq!(
            client_id.get("DisplayName").and_then(Value::as_str),
            Some("User Managed Client Application ClientId"),
            "case {case}: expected the label the catalog spells for the client id, got {client_id}"
        );
        for (key, required) in [
            ("UserManagedClientApplicationClientId", row.client_id_required),
            (
                "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
                row.client_secret_required,
            ),
        ] {
            let descriptor = &oauth2[key];
            assert_eq!(
                descriptor.get("Required").and_then(Value::as_bool),
                Some(required),
                "case {case}: expected {key} required of every create that presents the \
                 application: {required}, got {descriptor}"
            );
            assert!(
                descriptor["ConditionallyRequired"][0]["UseAWSManagedClientApplication"]
                    .as_str()
                    .is_some(),
                "case {case}: expected {key} published beside the case it is due in, got \
                 {descriptor}"
            );
        }
    }
}

/// The tokens of an OAuth2 connection are described as the catalog names them: one account for
/// every connector whose entry records none of its own, and the connector's own account where
/// its entry records one.
#[tokio::test]
async fn the_tokens_of_an_oauth2_connection_are_described_as_the_catalog_names_them() {
    let router = emulator();

    // Three connectors reached through three different providers carry the one published
    // account of each token; the fourth records its own account of the access token.
    for (connection_type, access_token) in [
        ("ADOBEANALYTICS", "Access Token"),
        ("SALESFORCE", "Access Token"),
        ("ASANA", "Access Token"),
        ("DOMO", "Access Token."),
    ] {
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        assert_eq!(
            oauth2["ACCESS_TOKEN"].get("Description").and_then(Value::as_str),
            Some(access_token),
            "case {connection_type}: expected the access token described as {access_token:?}, got \
             {}",
            oauth2["ACCESS_TOKEN"]
        );
    }

    for (connection_type, scope_description) in [
        // The analytics platform's own entry records its account of the access, opening on the
        // PHASES the provider's catalog names it by; the other two carry the one account every
        // connector authorized that way publishes.
        (
            "ADOBEANALYTICS",
            "Phases further define the type of protected resources that the connected app can \
             access. You assign scopes to a connected app when you build it, and they're \
             included with the OAuth2 tokens during the authorization flow.",
        ),
        (
            "SALESFORCE",
            "Scopes further define the type of protected resources that the connected app can \
             access. You assign scopes to a connected app when you build it, and they're \
             included with the OAuth2 tokens during the authorization flow.",
        ),
        (
            "ASANA",
            "Scopes further define the type of protected resources that the connected app can \
             access. You assign scopes to a connected app when you build it, and they're \
             included with the OAuth2 tokens during the authorization flow.",
        ),
    ] {
        let read = describe(&router, connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        assert_eq!(
            oauth2["REFRESH_TOKEN"].get("Description").and_then(Value::as_str),
            Some("Refresh Token"),
            "case {connection_type}: expected the refresh token described as the catalog names \
             it, got {}",
            oauth2["REFRESH_TOKEN"]
        );
        let scope = &oauth2["Scope"];
        assert_eq!(
            scope.get("Description").and_then(Value::as_str),
            Some(scope_description),
            "case {connection_type}: expected the scopes described as the catalog states them, \
             got {scope}"
        );
    }
}

/// One row of the token-endpoint table: a connector, and whether its entry records that a
/// create WRITES the address of the provider's token endpoint.
struct TokenEndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// What the catalog publishes the endpoint as.
    description: &'static str,
    /// An address of that provider's endpoint, which the published form must admit, where the
    /// entry records a form at all.
    admitted: Option<&'static str>,
    /// Whether a create of such a connection has to carry the address, which the entry records
    /// of the MEMBER rather than following from who supplies it: a provider that runs one
    /// endpoint for every account still records whether the connection is created with it.
    required: bool,
}

/// One row per shape the catalog records for a token endpoint: two whose entries record that a
/// create writes the address, with their providers' own forms, and one whose entry publishes
/// the address for the caller to read.
const TOKEN_ENDPOINT_ROWS: &[TokenEndpointRow] = &[
    TokenEndpointRow {
        case: "a work-tracking platform whose create writes the address",
        connection_type: "ASANA",
        description: "Asana Production token URL.",
        admitted: Some("https://app.asana.com/-/oauth_token"),
        required: true,
    },
    TokenEndpointRow {
        case: "a fundraising platform whose create writes the address",
        connection_type: "BLACKBAUD",
        description: "Blackbaud's token URL.",
        admitted: Some("https://oauth2.sky.blackbaud.com/token"),
        required: true,
    },
    TokenEndpointRow {
        case: "a platform whose entry publishes the address for the caller to read",
        connection_type: "DOMO",
        description: "The Token URL used to access Domo instance.",
        admitted: None,
        required: true,
    },
];

/// A connector whose entry records that a create WRITES the address of the provider's token
/// endpoint publishes it as a value the caller supplies, due of every create, matched against
/// that provider's own form — and a connector whose entry publishes the address publishes it as
/// one the caller reads, with no form of a value the caller would send.
#[tokio::test]
async fn a_token_endpoint_is_published_as_the_connectors_own_entry_records_it() {
    let router = emulator();

    for row in TOKEN_ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let endpoint = &read["AuthenticationConfiguration"]["OAuth2Properties"]["TokenUrl"];
        assert_eq!(
            endpoint.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected the endpoint described as {:?}, got {endpoint}",
            row.description
        );
        let written_by_the_caller = row.admitted.is_some();
        assert_eq!(
            endpoint.get("PropertyType").and_then(Value::as_str),
            Some(if written_by_the_caller {
                "USER_INPUT"
            } else {
                "READ_ONLY"
            }),
            "case {case:?}: expected who supplies the address to be this entry's, got {endpoint}"
        );
        assert_eq!(
            endpoint.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected a create to carry the address where this entry records it, \
             got {endpoint}"
        );
        let validations = endpoint["Validations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let Some(admitted) = row.admitted else {
            assert!(
                validations.is_empty(),
                "case {case:?}: an address the catalog publishes leaves the caller nothing to \
                 validate, got {endpoint}"
            );
            continue;
        };
        let patterns = string_list(&validations[0], "Patterns");
        let published = Regex::new(&patterns[0]).unwrap_or_else(|error| {
            panic!("case {case:?}: expected a pattern, got {patterns:?} ({error})")
        });
        assert!(
            published.is_match(admitted).unwrap_or(false),
            "case {case:?}: expected the published form to admit {admitted:?}, got {:?}",
            patterns[0]
        );
        assert!(
            !published
                .is_match("https://example.invalid/oauth/token")
                .unwrap_or(true),
            "case {case:?}: expected the published form to reject an address of another host, \
             got {:?}",
            patterns[0]
        );
    }
}
