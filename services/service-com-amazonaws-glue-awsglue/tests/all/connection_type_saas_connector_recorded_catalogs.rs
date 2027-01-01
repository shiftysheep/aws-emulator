// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the catalog a `DescribeConnectionType` answers for a SaaS connector
//! reached through its provider's own authorization server.
//!
//! The rule under test: a read of one connection type answers THAT connector's own recorded
//! catalog — what its provider calls each mechanism a connection may be created with and each
//! credential its own connector defines, what it publishes each endpoint of its authorization
//! exchange to be and the form the address of that endpoint takes, the access its token is
//! asked for, what its authorization server prompts the user for, the grant its flow obtains
//! that token by (which every conditional requirement of its credentials names), whether the
//! caller's own connected app has to be named at all, and the releases of its API a job reads
//! and writes through — rather than one template every connector authorized the same way is
//! answered from. So two connectors authorized the same way answer differently wherever their
//! own catalogs differ, and none of them is answered with another's wording, form, scope,
//! grant or requirement.
//!
//! The rows of each table differ along what the rule generalises over: which connector is read
//! and through which provider, who supplies each endpoint's address (the service publishing it,
//! the caller writing the tenant's or account's own), whether the catalog records a form for
//! that address, which grant the provider authorizes by, and how many releases of the provider's
//! API the row records.
//!
//! The members read (`AuthenticationConfiguration$OAuth2Properties`,
//! `$CustomAuthenticationProperties`, `$AuthenticationType`, `ConnectionOptions`,
//! `ConnectionProperties`) and the per-property fields (`Description`, `DisplayName`,
//! `Required`, `PropertyTypes`, `DefaultValue`, `AllowedValues`, `Validations`,
//! `ConditionallyRequired`) are the modelled ones
//! (`smithy_query(query="operation", operation="DescribeConnectionType")` and
//! `smithy_query(query="shape", shape="Property,AuthConfiguration")`).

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

/// One endpoint of a provider's authorization exchange, as the connector's own row records it.
struct EndpointRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the OAuth2 configuration the endpoint is published under.
    member: &'static str,
    /// What the connector's catalog publishes the endpoint to be.
    description: &'static str,
    /// Who supplies the value (the modelled `Property$PropertyType`).
    supplied_by: &'static str,
    /// Whether a create of such a connection has to write the address.
    required: bool,
    /// An address the published form must admit, or `None` where the row records no form.
    admits: Option<&'static str>,
    /// An address that same form must reject.
    rejects: Option<&'static str>,
}

/// The rows: the two endpoints of six connectors reached through six different providers —
/// a tenant's own identity host, two providers running ONE endpoint for every account, an
/// account-scoped REST endpoint, and an organization served on one of three domains of the
/// provider — so neither the wording, the party that supplies the address nor the form it
/// takes can be coming from the way every one of them is authorized.
const ENDPOINT_ROWS: &[EndpointRow] = &[
    EndpointRow {
        case: "the authorization server of a tenant's own identity host",
        connection_type: "MICROSOFTDYNAMICS365CRM",
        member: "AuthorizationCodeUrl",
        description: "Select an authentication code URL to access Microsoft Dynamics 365 CRM \
                      instance.",
        supplied_by: "READ_ONLY",
        required: false,
        admits: None,
        rejects: None,
    },
    EndpointRow {
        case: "the token endpoint of that same host, which the create writes",
        connection_type: "MICROSOFTDYNAMICS365CRM",
        member: "TokenUrl",
        description: "Microsoft Dynamics 365 CRM's token URL.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://login.microsoftonline.com/common/oauth2/v2.0/token"),
        rejects: Some("https://login.microsoftonline.com/common/oauth2/v2.0/authorize"),
    },
    EndpointRow {
        case: "the authorization server a work-management platform runs one of for everyone",
        connection_type: "MONDAY",
        member: "AuthorizationCodeUrl",
        description: "Select an authorization code URL to access Monday instance.",
        supplied_by: "READ_ONLY",
        required: false,
        admits: None,
        rejects: None,
    },
    EndpointRow {
        case: "the token endpoint of that same platform",
        connection_type: "MONDAY",
        member: "TokenUrl",
        description: "Monday Production token URL.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://auth.monday.com/oauth2/token"),
        rejects: Some("https://auth.example.com/oauth2/token"),
    },
    EndpointRow {
        case: "the account-scoped token endpoint of an ERP suite",
        connection_type: "NETSUITEERP",
        member: "TokenUrl",
        description: "NetSuiteERP Production token URL.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some(
            "https://tstdrv1234567.suitetalk.api.netsuite.com/services/rest/auth/oauth2/v1/token",
        ),
        rejects: Some("https://tstdrv1234567.app.netsuite.com/services/rest/auth/oauth2/v1/token"),
    },
    EndpointRow {
        case: "the authorize endpoint of an identity provider's own organization",
        connection_type: "OKTA",
        member: "AuthorizationCodeUrl",
        description: "Authorization Code URL for your Okta account. Okta domain can be one of \
                      okta.com, okta-emea.com and oktapreview.com.",
        supplied_by: "USER_INPUT",
        required: false,
        admits: Some("https://dev-12345.oktapreview.com/oauth2/v1/authorize"),
        rejects: Some("https://dev-12345.okta.example.com/oauth2/v1/authorize"),
    },
    EndpointRow {
        case: "the token endpoint of a payments platform, one per environment of the product",
        connection_type: "PAYPAL",
        member: "TokenUrl",
        description: "Token URL to access PayPal instance.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://api-m.sandbox.paypal.com/v1/oauth2/token"),
        rejects: Some("https://api-m.example.com/v1/oauth2/token"),
    },
    EndpointRow {
        case: "the token endpoint of a product-management platform",
        connection_type: "PRODUCTBOARD",
        member: "TokenUrl",
        description: "Productboard Production token URL.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://app.productboard.com/oauth2/token"),
        rejects: Some("https://app.productboard.com/oauth2/authorize"),
    },
    EndpointRow {
        case: "the token endpoint each tenant of a marketing platform serves itself",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        member: "TokenUrl",
        description: "SalesforceMarketingCloud Production token URL.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://mcabcdefghijklmnopqrstuvwxyz.auth.marketingcloudapis.com/v2/token"),
        rejects: Some("https://example.auth.marketingcloudapis.com/v2/token"),
    },
    EndpointRow {
        case: "the token endpoint a commerce platform's provider runs for every realm",
        connection_type: "SALESFORCECOMMERCECLOUD",
        member: "TokenUrl",
        description: "SalesforceCommerceCloud Production token URL.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: Some("https://account.demandware.com/dwsso/oauth2/access_token"),
        rejects: Some("https://account.demandware.com/dwsso/oauth2/token"),
    },
    EndpointRow {
        case: "the token endpoint of a marketing-automation product, picked per environment",
        connection_type: "SALESFORCEPARDOT",
        member: "TokenUrl",
        description: "Select a token URL to access Salesforce Production (default option) or \
                      Sandbox (2nd option) environment.",
        supplied_by: "USER_INPUT",
        required: true,
        admits: None,
        rejects: None,
    },
];

/// Each endpoint of a connector's authorization exchange is published the way THAT connector's
/// own row records it: what the catalog states the endpoint to be, who supplies its address,
/// whether a create has to write it, and the form a written address must take.
#[tokio::test]
async fn each_endpoint_is_published_as_its_own_connectors_row_records_it() {
    let router = emulator();

    for row in ENDPOINT_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read["AuthenticationConfiguration"]["OAuth2Properties"][row.member];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected {}.{} published as {:?}, got {descriptor}",
            row.connection_type,
            row.member,
            row.description
        );
        assert_eq!(
            string_list(descriptor, "PropertyTypes"),
            vec![row.supplied_by.to_string()],
            "case {case:?}: expected {}.{} supplied as {}, got {descriptor}",
            row.connection_type,
            row.member,
            row.supplied_by
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected {}.{} due of every create: {}, got {descriptor}",
            row.connection_type,
            row.member,
            row.required
        );
        let forms = descriptor["Validations"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let Some(admits) = row.admits else {
            assert!(
                forms.is_empty(),
                "case {case:?}: {}.{} records no form of its own, got {descriptor}",
                row.connection_type,
                row.member
            );
            continue;
        };
        assert_eq!(
            forms.len(),
            1,
            "case {case:?}: {}.{} carries the one form its row records, got {descriptor}",
            row.connection_type,
            row.member
        );
        let pattern = forms[0]["Patterns"][0].as_str().unwrap_or_default();
        let form = Regex::new(pattern).unwrap_or_else(|error| {
            panic!("case {case:?}: the published pattern must compile, got {pattern:?}: {error}")
        });
        assert!(
            form.is_match(admits).unwrap_or(false),
            "case {case:?}: the published form must admit {admits:?}, got {pattern:?}"
        );
        if let Some(rejects) = row.rejects {
            assert!(
                !form.is_match(rejects).unwrap_or(true),
                "case {case:?}: the published form must reject {rejects:?}, got {pattern:?}"
            );
        }
    }
}

/// One connector's recorded access, grant and prompt.
struct AuthorizationRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The access its token is asked for, as its row records it.
    scope: &'static str,
    /// The grant its flow obtains that token by, which every conditional requirement of its
    /// credentials names.
    grant: &'static str,
}

/// The rows: connectors asking for one scope, for several of a provider's own, and for the
/// renewal of the token alone, authorized by either of the two grants their providers run.
const AUTHORIZATION_ROWS: &[AuthorizationRow] = &[
    AuthorizationRow {
        case: "a CRM asking for the renewal of its token alone",
        connection_type: "MICROSOFTDYNAMICS365CRM",
        scope: "refresh_token",
        grant: "AUTHORIZATION_CODE",
    },
    AuthorizationRow {
        case: "an identity provider asking for each of the directories it reads",
        connection_type: "OKTA",
        scope: "offline_access okta.apps.read okta.devices.read okta.groups.read \
                okta.users.read okta.userTypes.read",
        grant: "AUTHORIZATION_CODE",
    },
    AuthorizationRow {
        case: "a product-management platform asking for each record kind it reads and writes",
        connection_type: "PRODUCTBOARD",
        scope: "product_hierarchy_data:read custom_fields:read notes:create notes:read \
                product_hierarchy_data:create product_hierarchy_data:manage",
        grant: "AUTHORIZATION_CODE",
    },
    AuthorizationRow {
        case: "a CRM platform asking for its API, the renewal of its token and the user's id",
        connection_type: "SALESFORCE",
        scope: "api refresh_token id",
        grant: "AUTHORIZATION_CODE",
    },
    AuthorizationRow {
        case: "the marketing-automation product of that same vendor, asking for its own API too",
        connection_type: "SALESFORCEPARDOT",
        scope: "pardot_api refresh_token api offline_access",
        grant: "AUTHORIZATION_CODE",
    },
    AuthorizationRow {
        case: "a marketing platform whose provider authorizes the client application",
        connection_type: "SALESFORCEMARKETINGCLOUD",
        scope: "",
        grant: "CLIENT_CREDENTIALS",
    },
    AuthorizationRow {
        case: "a payments platform whose provider authorizes the client application",
        connection_type: "PAYPAL",
        scope: "https://uri.paypal.com/services/reporting/search/read",
        grant: "CLIENT_CREDENTIALS",
    },
];

/// The members a connection's authorization is asked for are published per connector: the
/// access its own row records as the value the scopes take, the grant its own flow obtains the
/// token by as the one value its grant property admits and as the grant every conditional
/// requirement of its credentials names, and the user's CONSENT as what its authorization
/// server is asked to show.
#[tokio::test]
async fn the_access_grant_and_prompt_are_published_per_connector() {
    let router = emulator();

    for row in AUTHORIZATION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
        let scope = &oauth2["Scope"];
        if row.scope.is_empty() {
            assert!(
                scope["DefaultValue"].is_null(),
                "case {case:?}: a row recording no access publishes none, got {scope}"
            );
        } else {
            assert_eq!(
                scope.get("DefaultValue").and_then(Value::as_str),
                Some(row.scope),
                "case {case:?}: expected the access {} asks for, got {scope}",
                row.connection_type
            );
            assert_eq!(
                scope.get("PropertyType").and_then(Value::as_str),
                Some("READ_ONLY"),
                "case {case:?}: a connector publishing the access supplies it and the caller \
                 reads it, got {scope}"
            );
        }
        assert_eq!(
            admitted_values(&oauth2["OAuth2GrantType"]),
            vec![row.grant.to_string()],
            "case {case:?}: expected the grant {} is authorized by, got {}",
            row.connection_type,
            oauth2["OAuth2GrantType"]
        );
        // Every credential only one grant's leg calls for names THAT grant.
        for key in [
            "USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET",
            "UserManagedClientApplicationClientId",
            "Prompt",
            "ACCESS_TOKEN",
        ] {
            let descriptor = &oauth2[key];
            assert_eq!(
                grants_required_for(descriptor),
                vec![row.grant.to_string()],
                "case {case:?}: {key} of {} is due of a create stating {}, got {descriptor}",
                row.connection_type,
                row.grant
            );
        }
        let prompt = &oauth2["Prompt"];
        assert_eq!(
            prompt.get("DefaultValue").and_then(Value::as_str),
            Some("consent"),
            "case {case:?}: the authorization server is asked for the user's consent, got \
             {prompt}"
        );
    }
}

/// The values a property admits, in the order they are published.
fn admitted_values(descriptor: &Value) -> Vec<String> {
    descriptor["AllowedValues"]
        .as_array()
        .map(|values| {
            values
                .iter()
                .filter_map(|value| value["Value"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The grants a descriptor states it is due of, as the answer carries them.
fn grants_required_for(descriptor: &Value) -> Vec<String> {
    descriptor["ConditionallyRequired"]
        .as_array()
        .map(|conditions| {
            conditions
                .iter()
                .filter_map(|condition| {
                    condition["OAuth2GrantType"].as_str().map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One credential a connector's own connector defines the key of, and what its provider calls
/// the mechanism that credential authenticates by.
struct CredentialRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The key the connector defines its credential under.
    key: &'static str,
    /// What its catalog states that credential to be.
    description: &'static str,
    /// The label the catalog publishes it under.
    display_name: &'static str,
    /// What its provider calls the mechanism the credential authenticates by, as the admitted
    /// authentication type describes itself.
    mechanism: &'static str,
}

/// The rows: three connectors whose providers each name the credential they issue differently —
/// a personal access token, an API token and a signed token — so the account of the mechanism
/// cannot be coming from the mechanism's own name.
const CREDENTIAL_ROWS: &[CredentialRow] = &[
    CredentialRow {
        case: "a platform issuing a personal access token",
        connection_type: "MONDAY",
        key: "personalAccessToken",
        description: "Your Monday PAT Token.",
        display_name: "Personal Access Token",
        mechanism: "PAT Authentication",
    },
    CredentialRow {
        case: "an identity provider issuing an API token",
        connection_type: "OKTA",
        key: "OktaApiToken",
        description: "Your Okta Api Token.",
        display_name: "Api Token",
        mechanism: "Okta API Token Authentication",
    },
    CredentialRow {
        case: "a platform taking a signed token",
        connection_type: "PRODUCTBOARD",
        key: "access_token",
        description: "Enter a valid value for Access Token.",
        display_name: "Access Token",
        mechanism: "JWT Authentication",
    },
];

/// A connector that defines a credential of its own publishes it under the key its provider
/// issues it by, says what that credential is in its provider's words, and publishes the
/// mechanism it authenticates by as that provider names it.
#[tokio::test]
async fn a_connectors_own_credential_and_mechanism_are_published_in_its_providers_words() {
    let router = emulator();

    for row in CREDENTIAL_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        let descriptor = &configuration["CustomAuthenticationProperties"][row.key];
        assert_eq!(
            descriptor.get("Name").and_then(Value::as_str),
            Some(row.key),
            "case {case:?}: {} defines the credential key {}, got {}",
            row.connection_type,
            row.key,
            configuration["CustomAuthenticationProperties"]
        );
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected the credential stated as {:?}, got {descriptor}",
            row.description
        );
        assert_eq!(
            descriptor.get("DisplayName").and_then(Value::as_str),
            Some(row.display_name),
            "case {case:?}: expected the credential labelled {:?}, got {descriptor}",
            row.display_name
        );
        assert_eq!(
            string_list(descriptor, "PropertyTypes"),
            vec!["SECRET".to_string()],
            "case {case:?}: a credential is published as a secret and as nothing else, got \
             {descriptor}"
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: a create authenticating that way carries the credential, got \
             {descriptor}"
        );
        let admitted = configuration["AuthenticationType"]["AllowedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let custom = admitted
            .iter()
            .find(|value| value["Value"].as_str() == Some("CUSTOM"))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a connector defining its own credential admits CUSTOM \
                     authentication, got {}",
                    configuration["AuthenticationType"]
                )
            });
        assert_eq!(
            custom.get("Description").and_then(Value::as_str),
            Some(row.mechanism),
            "case {case:?}: expected the mechanism published as {:?}, got {custom}",
            row.mechanism
        );
    }
}

/// One option or create property whose detail a connector's own row records.
struct OptionRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The member of the answer the descriptor lives in.
    member: &'static str,
    /// The key it is addressed by.
    key: &'static str,
    /// What the connector's catalog states it to be.
    description: &'static str,
    /// The values it admits, in order, or the empty list for a key admitting any value.
    admits: &'static [&'static str],
    /// The value it takes when none is supplied.
    default_value: Option<&'static str>,
    /// The data operations it applies to.
    scopes: &'static [&'static str],
    /// Whether a create or a job has to state it.
    required: bool,
}

/// The rows: the releases and the entity of a payments platform's API (which a job both reads
/// and writes through), the eleven releases of a CRM's API, the scopes a commerce platform's
/// create states, and the one address a marketing-automation product serves its API at.
const OPTION_ROWS: &[OptionRow] = &[
    OptionRow {
        case: "the releases of a payments platform's API",
        connection_type: "PAYPAL",
        member: "ConnectionOptions",
        key: "API_VERSION",
        description: "Select the PayPal API version.",
        admits: &["v1"],
        default_value: Some("v1"),
        scopes: &["READ", "WRITE"],
        required: true,
    },
    OptionRow {
        case: "the entity of that same platform a job works on",
        connection_type: "PAYPAL",
        member: "ConnectionOptions",
        key: "ENTITY_NAME",
        description: "Select your PayPal entity.",
        admits: &[],
        default_value: None,
        scopes: &["READ", "WRITE"],
        required: true,
    },
    OptionRow {
        case: "the releases of a CRM's API, one per release the connector reads through",
        connection_type: "SALESFORCE",
        member: "ConnectionOptions",
        key: "API_VERSION",
        description: "Select the Salesforce API version.",
        admits: &[
            "v52.0", "v53.0", "v54.0", "v55.0", "v56.0", "v57.0", "v58.0", "v59.0", "v60.0",
            "v61.0", "v62.0",
        ],
        default_value: Some("v60.0"),
        scopes: &["READ"],
        required: true,
    },
    OptionRow {
        case: "the one address a marketing-automation product serves its API at",
        connection_type: "SALESFORCEPARDOT",
        member: "ConnectionProperties",
        key: "INSTANCE_URL",
        description: "Enter your Salesforce Pardot instance URL.",
        admits: &["https://pi.pardot.com"],
        default_value: Some("https://pi.pardot.com"),
        scopes: &[],
        required: true,
    },
];

/// Every option and create property a connector's row records detail for is answered from that
/// row: what the catalog states it to be, the values it admits, the value it takes when none is
/// stated, the operations it applies to and whether it has to be stated at all.
#[tokio::test]
async fn each_recorded_option_is_answered_from_its_own_connectors_row() {
    let router = emulator();

    for row in OPTION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let descriptor = &read[row.member][row.key];
        assert_eq!(
            descriptor.get("Description").and_then(Value::as_str),
            Some(row.description),
            "case {case:?}: expected {}.{} stated as {:?}, got {descriptor}",
            row.connection_type,
            row.key,
            row.description
        );
        assert_eq!(
            admitted_values(descriptor),
            row.admits
                .iter()
                .map(|value| (*value).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the values {}.{} admits, got {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            descriptor["DefaultValue"].as_str(),
            row.default_value,
            "case {case:?}: expected the value {}.{} takes when none is stated, got {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            scopes_of(descriptor),
            row.scopes
                .iter()
                .map(|scope| (*scope).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the operations {}.{} applies to, got {descriptor}",
            row.connection_type,
            row.key
        );
        assert_eq!(
            descriptor.get("Required").and_then(Value::as_bool),
            Some(row.required),
            "case {case:?}: expected {}.{} stated by such a create or job: {}, got {descriptor}",
            row.connection_type,
            row.key,
            row.required
        );
    }
}

/// One connector's record of the connected app a create presents and of the secret its
/// credentials may be held in.
struct ClientApplicationRow {
    /// What the row is about.
    case: &'static str,
    /// The type read.
    connection_type: &'static str,
    /// The provider the caller's own connected app is registered with, as the row names it.
    provider: &'static str,
    /// Whether a create authorizing through the caller's own app states that app's id.
    client_id_required: bool,
    /// Whether every create of such a connection names the secret its credentials are held in.
    secret_required: bool,
}

/// The rows: four connectors whose providers each record the caller's own connected app
/// differently — two authorizing a caller that registers none, one naming the vendor's platform
/// rather than the product, and one whose credentials are held in a secret of this cloud.
const CLIENT_APPLICATION_ROWS: &[ClientApplicationRow] = &[
    ClientApplicationRow {
        case: "a CRM whose provider authorizes through the app this service registered",
        connection_type: "SALESFORCE",
        provider: "Salesforce",
        client_id_required: false,
        secret_required: false,
    },
    ClientApplicationRow {
        case: "an ERP suite whose provider authorizes a caller that registers no app",
        connection_type: "NETSUITEERP",
        provider: "NetSuiteERP",
        client_id_required: false,
        secret_required: false,
    },
    ClientApplicationRow {
        case: "a product whose connected app is registered with the vendor's platform",
        connection_type: "SALESFORCEPARDOT",
        provider: "Salesforce",
        client_id_required: true,
        secret_required: false,
    },
    ClientApplicationRow {
        case: "a commerce platform whose credentials are held in a secret of this cloud",
        connection_type: "SALESFORCECOMMERCECLOUD",
        provider: "SalesforceCommerceCloud",
        client_id_required: true,
        secret_required: true,
    },
];

/// The connected app a create presents is described by naming the provider the row records it
/// is registered with, whether a create has to name that app at all is the row's own record,
/// and so is whether a create names the secret the credentials are held in.
#[tokio::test]
async fn the_connected_app_and_stored_secret_are_published_per_connector() {
    let router = emulator();

    for row in CLIENT_APPLICATION_ROWS {
        let case = row.case;
        let read = describe(&router, row.connection_type).await;
        let configuration = &read["AuthenticationConfiguration"];
        let oauth2 = &configuration["OAuth2Properties"];
        let provider = row.provider;
        assert_eq!(
            oauth2["UserManagedClientApplicationClientId"]
                .get("Description")
                .and_then(Value::as_str),
            Some(format!("Enter the clientId of your {provider} connected app.").as_str()),
            "case {case:?}: expected the client id described by naming {provider:?}, got {}",
            oauth2["UserManagedClientApplicationClientId"]
        );
        assert_eq!(
            oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"]
                .get("Description")
                .and_then(Value::as_str),
            Some(format!("Enter the ClientSecret of your {provider} connected app.").as_str()),
            "case {case:?}: expected the credential described by naming {provider:?}, got {}",
            oauth2["USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET"]
        );
        assert_eq!(
            oauth2["UserManagedClientApplicationClientId"]
                .get("Required")
                .and_then(Value::as_bool),
            Some(row.client_id_required),
            "case {case:?}: expected the client id due of such a create: {}, got {}",
            row.client_id_required,
            oauth2["UserManagedClientApplicationClientId"]
        );
        assert_eq!(
            configuration["SecretArn"]
                .get("Required")
                .and_then(Value::as_bool),
            Some(row.secret_required),
            "case {case:?}: expected the stored secret named by every create: {}, got {}",
            row.secret_required,
            configuration["SecretArn"]
        );
    }

    // And the scopes a create of the commerce platform's connection states are published under
    // that connector's own label, with its own account of them, as a value such a create has to
    // carry — where a connector recording none of that is answered with the account every
    // connector authorized the same way carries.
    let read = describe(&router, "SALESFORCECOMMERCECLOUD").await;
    let scopes = &read["AuthenticationConfiguration"]["OAuth2Properties"]["OAuthScopes"];
    assert_eq!(
        scopes.get("Description").and_then(Value::as_str),
        Some("Add one or more scopes. Separate each scope with a space."),
        "case the commerce platform's own scopes: expected its own account of them, got {scopes}"
    );
    assert_eq!(
        scopes.get("DisplayName").and_then(Value::as_str),
        Some("OAuth scopes"),
        "case the commerce platform's own scopes: expected its own label, got {scopes}"
    );
    assert_eq!(
        scopes.get("Required").and_then(Value::as_bool),
        Some(true),
        "case the commerce platform's own scopes: such a create states them, got {scopes}"
    );
    let read = describe(&router, "SALESFORCE").await;
    let shared = &read["AuthenticationConfiguration"]["OAuth2Properties"]["OAuthScopes"];
    assert_eq!(
        shared.get("Required").and_then(Value::as_bool),
        Some(false),
        "case a connector recording no requirement of its own: the scopes are the caller's to \
         leave unstated, got {shared}"
    );
}

/// A connector whose provider authorizes the client APPLICATION publishes the access its
/// exchange asks for beside the grant that exchange uses: the token outlives the user's own
/// session, which is what a refresh token is issued for.
#[tokio::test]
async fn an_application_authorized_connector_publishes_the_access_its_exchange_asks_for() {
    let router = emulator();

    let read = describe(&router, "SALESFORCEMARKETINGCLOUD").await;
    let oauth2 = &read["AuthenticationConfiguration"]["OAuth2Properties"];
    let access_type = &oauth2["AccessType"];
    assert_eq!(
        access_type.get("DefaultValue").and_then(Value::as_str),
        Some("offline"),
        "case the marketing platform's access type: expected the access its exchange asks for, \
         got {access_type}"
    );
    assert_eq!(
        access_type.get("PropertyType").and_then(Value::as_str),
        Some("READ_ONLY"),
        "case the marketing platform's access type: the connector supplies it and the caller \
         reads it, got {access_type}"
    );
    assert_eq!(
        grants_required_for(access_type),
        vec!["CLIENT_CREDENTIALS".to_string()],
        "case the marketing platform's access type: it is due of a create stating the grant its \
         exchange uses, got {access_type}"
    );
}
