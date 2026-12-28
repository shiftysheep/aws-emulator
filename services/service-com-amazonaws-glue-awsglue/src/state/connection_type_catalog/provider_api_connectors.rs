// SPDX-License-Identifier: CC0-1.0

//! What ONE application read over its PROVIDER'S OWN API publishes about itself, beside what
//! every connector reached that way publishes.
//!
//! These are the connectors the catalog publishes by the PROTOCOL they speak
//! ([`published_rest_connectors`](super::published_rest_connectors)) and whose own published
//! catalog the service records: the credential the provider issues and the key and template its
//! own requests carry it under, the headers the connector states for itself, the tenant, site or
//! account a request is addressed under, the base address of the provider's API, and — for a
//! connector authorized through the provider's own authorization server rather than with a key
//! it issued — the addresses of that server's endpoints and the access its token is asked for.
//!
//! A row here is read exactly as any other connector's row is
//! ([`CONNECTOR_PROFILES`](super::CONNECTOR_PROFILES)): the connector's own descriptors are
//! published over the shared descriptors of the way it reaches its source, so a connector whose
//! catalog records a credential key answers that key rather than the key every connector reached
//! with a provider-issued key is published with
//! ([`rest_connector_credential_descriptors`](super::rest_connector_credential_descriptors)).
//!
//! RECORDED catalog data, as every connector row is: none of it follows from the connection
//! type's name or from its family — the header a provider takes its credential in, the template
//! the value is written into, the segment of the address a tenant fills, the endpoints of the
//! provider's authorization server and the scopes its token is asked for are published per
//! connector, and two connectors read over their providers' APIs answer differently wherever
//! their own catalogs differ.

use super::*;

/// The header a request presents a credential in under the scheme a bearer token is sent by:
/// the key such a provider takes the value under, which is the one key the scheme names.
const AUTHORIZATION_HEADER: &str = "Authorization";

/// The template a credential sent as a BEARER token is written into: the scheme the value is
/// presented under, carrying the value in place of its placeholder, which is what a connector
/// sending a provider-issued token under that scheme publishes for its credential.
const BEARER_FORMAT: &str = "Bearer {value}";

/// The media type a connector states for the responses it asks its provider's API for, where
/// the catalog records that header as one the connector itself states.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The key a request states the media type it accepts under, as such a connector's catalog
/// records it.
const ACCEPT_HEADER: &str = "Accept";

/// A credential the PROVIDER issues, keyed as that provider's own API keys it: a value held on
/// the connection or in the secret it names, due of every create of such a connection, sent in a
/// request header, and published under the key the provider names it by rather than under a
/// label composed from that key.
const fn provider_credential(name: &'static str, description: &'static str) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .credential()
        .located_in(PROPERTY_LOCATION_HEADER)
        .labelled(name)
}

/// The same credential where the provider takes it as a BEARER token: sent in the one header
/// that scheme names, written into that scheme's own template ([`BEARER_FORMAT`]).
const fn bearer_credential(name: &'static str, description: &'static str) -> PropertySpec {
    provider_credential(name, description)
        .sent_as(AUTHORIZATION_HEADER)
        .formatted_as(BEARER_FORMAT)
}

/// A header the CONNECTOR itself states on every request it makes — the version of the
/// provider's API it reads through, the media type it accepts: the service supplies the value
/// and the caller reads it, and the connector sends it on every request, so the catalog
/// publishes it as due and carrying the value the connector sends.
const fn published_header(
    name: &'static str,
    description: &'static str,
    default_value: &'static str,
) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .published()
        .located_in(PROPERTY_LOCATION_HEADER)
        .defaulting_to(default_value)
        .labelled(name)
}

/// The media-type header such a connector states for itself, as its catalog publishes the
/// descriptor.
const fn accepts_json(description: &'static str) -> PropertySpec {
    published_header(ACCEPT_HEADER, description, JSON_MEDIA_TYPE)
}

/// A tenant, site or account key the provider addresses its own API by, as the catalog
/// publishes the descriptor: a value the CALLER states, due of every create of such a
/// connection, travelling where the connector writes it in the request it makes, and published
/// under the provider's own key.
const fn addressed_by(
    name: &'static str,
    description: &'static str,
    location: &'static str,
) -> PropertySpec {
    PropertySpec::new(name, description)
        .required()
        .located_in(location)
        .labelled(name)
}

/// The `URL` descriptor of a connector whose catalog publishes a CHOICE of base addresses — one
/// per environment or per region of the provider's API: the caller picks which of them the
/// connection reaches, so the value is one a create states, the published addresses are the
/// ones it admits, and the first of them is the value it takes when a create states none.
const fn base_address_among(addresses: &'static [PublishedValue]) -> PropertySpec {
    published_base_address(addresses[0].value)
        .admitting(addresses)
        .required()
}

/// The base addresses of the Square API, one per environment of the product.
const SQUARE_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://connect.squareup.com",
        "The production environment of the Square API.",
    ),
    described_value(
        "https://connect.squareupsandbox.com",
        "The customer's own test environment of the Square API.",
    ),
];

/// The base addresses of the Gusto API, one per environment of the product an account lives on.
const GUSTO_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.gusto.com",
        "The production environment of the Gusto API.",
    ),
    described_value(
        "https://api.gusto-demo.com",
        "The customer's own demo environment of the Gusto API.",
    ),
];

/// The release of that API this connector reads through, which is the version its requests
/// state; see [`GUSTO_ENDPOINTS`].
const GUSTO_API_VERSION: &str = "2024-04-01";

/// The base addresses of the Typeform API, one per region the provider serves an account's own
/// data in.
const TYPEFORM_ENDPOINTS: &[PublishedValue] = &[
    described_value(
        "https://api.typeform.com",
        "The Typeform API for an account served outside the European Union.",
    ),
    described_value(
        "https://api.eu.typeform.com",
        "The Typeform API for an account served in the European Union.",
    ),
];

/// The address the Zoho authorization server sends a user to for an authorization code, which
/// is the one such endpoint the provider runs for an account's own data centre.
const ZOHO_AUTHORIZATION_URL: &str = "https://accounts.zoho.com/oauth/v2/auth";

/// The address that same server issues tokens at; see [`ZOHO_AUTHORIZATION_URL`].
const ZOHO_TOKEN_URL: &str = "https://accounts.zoho.com/oauth/v2/token";

/// The authorization endpoint of that provider, as each of its products' connectors publishes
/// it: the catalog records the account of the endpoint per connector, so each product names
/// itself in it.
const fn zoho_authorization_urls(description: &'static str) -> [PublishedValue; 1] {
    [described_value(ZOHO_AUTHORIZATION_URL, description)]
}

/// The token endpoint of that provider, under the same rule; see [`zoho_authorization_urls`].
const fn zoho_token_urls(description: &'static str) -> [PublishedValue; 1] {
    [described_value(ZOHO_TOKEN_URL, description)]
}

/// The authorization endpoint of the Zoho Books connector.
const ZOHOBOOKS_AUTHORIZATION_URLS: &[PublishedValue] =
    &zoho_authorization_urls("ZohoBooks auth code URL.");
/// Its token endpoint; see [`ZOHOBOOKS_AUTHORIZATION_URLS`].
const ZOHOBOOKS_TOKEN_URLS: &[PublishedValue] = &zoho_token_urls("ZohoBooks token URL.");
/// The authorization endpoint of the Zoho Desk connector.
const ZOHODESK_AUTHORIZATION_URLS: &[PublishedValue] =
    &zoho_authorization_urls("ZohoDesk auth code URL.");
/// Its token endpoint; see [`ZOHODESK_AUTHORIZATION_URLS`].
const ZOHODESK_TOKEN_URLS: &[PublishedValue] = &zoho_token_urls("ZohoDesk token URL.");
/// The authorization endpoint of the Zoho Invoice connector.
const ZOHOINVOICE_AUTHORIZATION_URLS: &[PublishedValue] =
    &zoho_authorization_urls("ZohoInvoice auth code URL.");
/// Its token endpoint; see [`ZOHOINVOICE_AUTHORIZATION_URLS`].
const ZOHOINVOICE_TOKEN_URLS: &[PublishedValue] = &zoho_token_urls("ZohoInvoice token URL.");

/// The address of the Xero authorization server a user is sent to for an authorization code.
const XERO_AUTHORIZATION_URLS: &[PublishedValue] = &[described_value(
    "https://login.xero.com/identity/connect/authorize",
    "Xero auth code URL.",
)];

/// The address that provider issues tokens at; see [`XERO_AUTHORIZATION_URLS`].
const XERO_TOKEN_URLS: &[PublishedValue] = &[described_value(
    "https://identity.xero.com/connect/token",
    "Xero token URL.",
)];

/// The descriptor such a connector publishes for the endpoint the USER is sent to: the caller
/// writes the address — the provider runs one per data centre or region of the account — so the
/// value is matched against the form an address is written in, and it is read in the
/// authorization exchange itself. What the descriptor states nothing of stays as the shared one
/// publishes it, the published address among it
/// ([`ConnectorProfile::published_oauth2_properties`](super::ConnectorProfile::published_oauth2_properties)).
const AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER: &[PropertySpec] =
    &[
        PropertySpec::new("AuthorizationCodeUrl", AUTHORIZATION_CODE_URL_DESCRIPTION)
            .supplied_at_authentication()
            .matching(ENDPOINT_URL_PATTERN, URL_VALIDATION_DESCRIPTION),
    ];

/// The addresses of the Gusto authorization server, one per environment of the product an
/// account lives on, each under the label of that environment: an account built against the
/// provider's demo environment is authorized there and a live one on the production host, so the
/// caller states which of the two its own account is on.
const GUSTO_AUTHORIZATION_URLS: &[PublishedValue] = &[
    described_value(
        "https://api.gusto.com/oauth/authorize",
        "Gusto Production auth code URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://api.gusto-demo.com/oauth/authorize",
        "Gusto Demo auth code URL.",
    )
    .named(DEMO_ENVIRONMENT),
];

/// The addresses that same server issues tokens at; see [`GUSTO_AUTHORIZATION_URLS`].
const GUSTO_TOKEN_URLS: &[PublishedValue] = &[
    described_value(
        "https://api.gusto.com/oauth/token",
        "Gusto Production token URL.",
    )
    .named(PRODUCTION_ENVIRONMENT),
    described_value(
        "https://api.gusto-demo.com/oauth/token",
        "Gusto Demo token URL.",
    )
    .named(DEMO_ENVIRONMENT),
];

/// The environment of the product a customer builds against before it is live, as that
/// provider's catalog names it; see [`PRODUCTION_ENVIRONMENT`](super::PRODUCTION_ENVIRONMENT).
const DEMO_ENVIRONMENT: &str = "Demo";

/// One row per connector read over its provider's own API whose published catalog the service
/// records; see this module's own documentation for what a row holds.
pub(super) const PROVIDER_API_CONNECTORS: &[ConnectorProfile] = &[
    // The customer-messaging platform: its API is called with an account's own user name and
    // password ([`REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS`](super::REST_CONNECTORS_TAKING_ACCOUNT_CREDENTIALS)),
    // and every request states the TIER the connector reads the account's data through, under a
    // header of the provider's own naming.
    profile("CRISP")
        .properties(&[
            published_header(
                "tier",
                "The tier of the Crisp API this connector reads the account's data through.",
                "plugin",
            )
            .sent_as("X-Crisp-Tier"),
            published_base_address("https://api.crisp.chat"),
        ]),
    // The payroll platform, authorized through the provider's own authorization server: its API
    // states the version the connector reads through and the media type it accepts on every
    // request it makes, and is reached at the address of the environment the account lives on.
    profile("GUSTO")
        .properties(&[
            accepts_json("The media type the Gusto API answers this connector in."),
            published_header(
                "ApiVersion",
                "The version of the Gusto API this connector reads through.",
                GUSTO_API_VERSION,
            )
            .sent_as("X-Gusto-API-Version"),
            base_address_among(GUSTO_ENDPOINTS),
        ])
        .authorization_urls(GUSTO_AUTHORIZATION_URLS)
        .token_urls(GUSTO_TOKEN_URLS),
    // The code-quality platform served at the one address its provider runs, reached with the
    // token that provider issues presented as a bearer token: a request addresses the
    // ORGANIZATION whose projects it reads in the query the connector writes.
    profile("SONARCLOUD")
        .properties(&[
            addressed_by(
                "organization",
                "Enter the key of the SonarCloud organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            // The provider serves its API at ONE address no account overrides, so the SERVICE
            // supplies it and the caller reads it.
            published_base_address("https://sonarcloud.io")
                .published()
                .required(),
        ])
        .credentials(&[bearer_credential(
            "token",
            "The token SonarCloud issues for your account.",
        )]),
    // The payments platform: its API is called with the access token of the application the
    // account authorized, presented as a bearer token, and every request states the version of
    // that API the connector reads through.
    profile("SQUARE")
        .properties(&[
            published_header(
                "Square-Version",
                "The version of the Square API this connector reads through.",
                "2026-09-16",
            ),
            base_address_among(SQUARE_ENDPOINTS),
        ])
        .credentials(&[bearer_credential(
            "access_token",
            "The access token Square issues for your application.",
        )]),
    // The analytics platform: its API signs a request in with the session token the provider's
    // own sign-in returns, under a header of its own, and a request addresses the SITE of the
    // account it reads through a segment of the address.
    profile("TABLEAU")
        .properties(&[
            accepts_json("The media type the Tableau API answers this connector in."),
            addressed_by(
                "SITE_ID",
                "Enter the id of the Tableau site this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            addressed_by(
                "INSTANCE_HOST",
                "Enter the host of the Tableau instance this connection reaches.",
                PROPERTY_LOCATION_PATH,
            ),
            published_base_address("https://{INSTANCE_HOST}"),
        ])
        .credentials(&[provider_credential(
            "session_token",
            "The credential the Tableau sign-in returns for this connection.",
        )
        .sent_as("X-Tableau-Auth")]),
    // The CRM read at the one address its provider serves its API on, with the token that
    // provider issues presented as a bearer token.
    profile("TWENTY")
        .properties(&[published_base_address("https://api.twenty.com/rest")])
        .credentials(&[bearer_credential(
            "api_token",
            "The API token Twenty issues for your workspace.",
        )]),
    // The form platform, whose API an account reaches in the region its data is served in, with
    // the personal access token the provider issues.
    profile("TYPEFORM")
        .properties(&[base_address_among(TYPEFORM_ENDPOINTS)])
        .credentials(&[bearer_credential(
            "personalAccessToken",
            "The personal access token Typeform issues for your account.",
        )]),
    // The deployment platform: a request addresses the TEAM whose projects it reads, by the
    // team's own identifier or by the slug it is published under, each written into the query of
    // the request the connector makes.
    profile("VERCEL")
        .properties(&[
            addressed_by(
                "teamId",
                "Enter the id of the Vercel team this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            addressed_by(
                "slug",
                "Enter the slug of that Vercel team.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://api.vercel.com"),
        ])
        .credentials(&[bearer_credential(
            "accessToken",
            "The access token Vercel issues for your account.",
        )]),
    // The experimentation platform: its API takes the token it issues under a header of its own
    // naming, and a request addresses the ACCOUNT it reads through a segment of the address.
    profile("VWO")
        .properties(&[
            addressed_by(
                "accountId",
                "Enter the id of the VWO account this connection reads.",
                PROPERTY_LOCATION_PATH,
            ),
            published_base_address("https://app.vwo.com"),
        ])
        .credentials(&[provider_credential(
            "apiToken",
            "The API token VWO issues for your account.",
        )
        .sent_as("token")]),
    // The accounting platform, authorized through the provider's own authorization server: a
    // request addresses the TENANT of the account it reads under a header of the provider's
    // naming, and states the media type it accepts.
    profile("XERO")
        .properties(&[
            accepts_json("The media type the Xero API answers this connector in."),
            addressed_by(
                "tenantId",
                "Enter the id of the Xero tenant this connection reads.",
                PROPERTY_LOCATION_HEADER,
            )
            .sent_as("Xero-tenant-id"),
            published_base_address("https://api.xero.com"),
        ])
        .authorization_urls(XERO_AUTHORIZATION_URLS)
        .token_urls(XERO_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for(
            "offline_access accounting.settings.read accounting.contacts.read \
             accounting.transactions.read accounting.reports.read",
        ),
    // The three products of the same vendor, each authorized through that vendor's own
    // authorization server and each addressing the ORGANIZATION whose records it reads under the
    // key its own API names — the books and the invoices in the query of the request, the desk
    // in a header of it.
    profile("ZOHOBOOKS")
        .properties(&[
            addressed_by(
                "organization_id",
                "Enter the id of the Zoho Books organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://www.zohoapis.com/books/v3"),
        ])
        .authorization_urls(ZOHOBOOKS_AUTHORIZATION_URLS)
        .token_urls(ZOHOBOOKS_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for("ZohoBooks.fullaccess.READ"),
    profile("ZOHODESK")
        .properties(&[
            addressed_by(
                "orgId",
                "Enter the id of the Zoho Desk organization this connection reads.",
                PROPERTY_LOCATION_HEADER,
            ),
            published_base_address("https://desk.zoho.com/api/v1"),
        ])
        .authorization_urls(ZOHODESK_AUTHORIZATION_URLS)
        .token_urls(ZOHODESK_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for("Desk.basic.READ,Desk.tickets.READ,Desk.contacts.READ"),
    profile("ZOHOINVOICE")
        .properties(&[
            addressed_by(
                "organization_id",
                "Enter the id of the Zoho Invoice organization this connection reads.",
                PROPERTY_LOCATION_QUERY_PARAM,
            ),
            published_base_address("https://www.zohoapis.com/invoice/v3"),
        ])
        .authorization_urls(ZOHOINVOICE_AUTHORIZATION_URLS)
        .token_urls(ZOHOINVOICE_TOKEN_URLS)
        .oauth2(AUTHORIZATION_CODE_URL_WRITTEN_BY_THE_CALLER)
        .asking_for("ZohoInvoice.fullaccess.READ"),
];

/// The connection types of this module's rows, in the order the rows are written: the types the
/// catalog publishes as read over their provider's own AUTHORIZATION SERVER are the ones whose
/// row records that server's endpoints, so which of these connectors is authorized that way is
/// read off the rows themselves rather than recorded twice.
pub(super) const fn authorized_through_the_providers_server(connection_type: &str) -> bool {
    let mut row = 0;
    while row < PROVIDER_API_CONNECTORS.len() {
        let profile = &PROVIDER_API_CONNECTORS[row];
        if same_name(profile.connection_type, connection_type) {
            return !profile.token_urls.is_empty();
        }
        row += 1;
    }
    false
}

/// Whether two names are the same name, as a `const` lookup compares them: the byte-for-byte
/// comparison `==` performs, written out because that operator is not available in a constant.
pub(super) const fn same_name(one: &str, other: &str) -> bool {
    let (one, other) = (one.as_bytes(), other.as_bytes());
    if one.len() != other.len() {
        return false;
    }
    let mut index = 0;
    while index < one.len() {
        if one[index] != other[index] {
            return false;
        }
        index += 1;
    }
    true
}
