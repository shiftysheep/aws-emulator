// SPDX-License-Identifier: CC0-1.0

//! What an API fulfillment option of this catalog publishes beyond its type, and the payment
//! protocols a listing supports because of it.
//!
//! `ApiFulfillmentOption` is the arm of the `FulfillmentOption` union a buyer reaches through
//! an API integration rather than by deploying anything
//! (`smithy_query(query="shape",shape="ApiFulfillmentOption")`). Besides the AWS services the
//! integration is supported on, the option publishes:
//!
//! * `apiType`, "[t]he type of API, such as an agent, an MCP server, or a knowledge base";
//! * `quickLaunch`, whether the option supports Quick Launch;
//! * `endpoints`, "[t]he endpoints for this API fulfillment option";
//! * `accessModels`, "[t]he ways that you can access this fulfillment option" — either
//!   registering with the seller, or calling its endpoints as an agent under a payment
//!   protocol (`ApiAccessConfiguration`).
//!
//! The payment protocols of that second access model are the ONE source in this model for
//! `ListingSummary$paymentProtocols`, "[t]he payment protocols that the listing supports": a
//! listing is fulfilled through its products, so the protocols it supports are the
//! de-duplicated union of those its products' API options accept. Derived here rather than
//! stored beside the listing, so a listing can neither advertise a protocol no option of it
//! accepts nor omit one an option does.

use super::*;

/// The human-readable name of each payment protocol.
///
/// Source: the model's `PaymentProtocolType` enum, generated as
/// `PAYMENT_PROTOCOL_TYPE_VALUES`, whose own documentation names its one value
/// (`smithy_query(query="doc",shape="PaymentProtocolType")`). A protocol the enum gains later
/// is displayed by its own value until it is named here.
const PAYMENT_PROTOCOL_DISPLAY_NAMES: &[(&str, &str)] = &[("X402", "x402")];

/// The Region a seller's payment-quote key is named in.
///
/// A KMS resource is Regional, so its ARN carries a Region — unlike the AWS Marketplace
/// catalog ARNs this service judges authorization against, which are global and carry none
/// ([`crate::service::authorization`]). This emulator serves one Region, which is also the
/// one the model's own endpoint resolution defaults to, so the seed names it once here
/// rather than at each ARN.
const KEY_REGION: &str = "us-east-1";

/// The payment protocol `protocol_type`, named as this catalog displays it.
///
/// `PaymentProtocol$displayName` is `@required` and non-blank, so a protocol type this table
/// does not name is displayed by the value itself.
#[must_use]
pub fn payment_protocol(protocol_type: &str) -> PaymentProtocol {
    let display_name = PAYMENT_PROTOCOL_DISPLAY_NAMES
        .iter()
        .find(|(known, _)| *known == protocol_type)
        .map_or(protocol_type, |(_, display_name)| *display_name);
    PaymentProtocol {
        payment_protocol_type: protocol_type.to_string(),
        display_name: display_name.to_string(),
    }
}

/// How this catalog's API fulfillment options are accessed, as the record holds it.
///
/// One value per fact `ApiFulfillmentOption` publishes about access, so the seed states them
/// where it states the option and no arm of the union is filled in by guesswork.
#[derive(Debug, Clone, Copy)]
pub struct ApiAccess {
    /// `ApiFulfillmentOption$apiType`, a value of the model's `ApiType` enum.
    pub api_type: &'static str,
    /// `ApiFulfillmentOption$quickLaunch`, a value of the model's `ApiQuickLaunchStatus`
    /// enum.
    pub quick_launch: &'static str,
    /// The payment protocols the option's endpoints accept as an agentic-commerce access
    /// model, each a value of the model's `ApiPaymentProtocol` enum. EMPTY for an option that
    /// publishes no such access model, which then carries none — and whose listing reports no
    /// payment protocol because of it.
    pub payment_protocols: &'static [&'static str],
}

/// The access models an API fulfillment option of this catalog publishes.
///
/// `registrationWithSeller` names "[t]he URL of the seller's software registration landing
/// page" — the same page a SaaS option's `fulfillmentUrl` names, which this emulator serves
/// itself ([`super::saas_fulfillment`]) — so the record STORES that page's path and the read
/// that reports it stamps the answering request's own authority on it
/// ([`FulfillmentOptionRecord::announced`]). Every option this catalog holds is registered
/// for, so every one of them publishes it.
///
/// `agenticCommerce` is published only by an option that accepts a payment protocol. Its
/// `publicKeySource` is "[t]he public key that verifies the seller's signed payment quotes",
/// which this catalog names as a KMS key alias of this account together with the role that
/// reads it — ARNs rather than an address, so nothing is published that a client would
/// dereference and nothing answers.
fn api_access_models(fulfillment_option_id: &str, access: ApiAccess) -> Vec<ApiAccessConfiguration> {
    let mut models = vec![ApiAccessConfiguration::registrationWithSeller(
        ApiRegistrationWithSellerConfiguration {
            fulfillment_url: saas_page_path(fulfillment_option_id, SaasPage::Registration),
        },
    )];
    if !access.payment_protocols.is_empty() {
        models.push(ApiAccessConfiguration::agenticCommerce(
            ApiAgenticCommerceConfiguration {
                payment_protocols: access
                    .payment_protocols
                    .iter()
                    .map(|protocol| (*protocol).to_string())
                    .collect(),
                public_key_source: ApiPublicKeySource::kmsKeySource(ApiKmsKeySource {
                    alias_arn: ::engine::emulator_arn(
                        "kms",
                        KEY_REGION,
                        &format!("alias/{fulfillment_option_id}-payment-quotes"),
                    ),
                    role_arn: ::engine::emulator_arn(
                        "iam",
                        "",
                        &format!("role/{fulfillment_option_id}-payment-quotes"),
                    ),
                }),
            },
        ));
    }
    models
}

/// The endpoint an API fulfillment option of this catalog publishes: the one endpoint a buyer
/// calls, described by what the catalog holds about it.
///
/// `endpointUrl` and `schemas` are absent, and so are the `endpointType` and
/// `endpointUrlParameters` that describe that URL's shape: all four are addresses on the
/// SELLER's own hosts, which this emulator neither owns nor answers at, and every address
/// this service publishes is one it serves itself ([`super::catalog_pages`]). Every member
/// that is a FACT about the endpoint rather than an address is reported.
fn api_endpoint(name: &str, api_type: &str) -> ApiEndpoint {
    ApiEndpoint {
        name: Some(name.to_string()),
        endpoint_type: None,
        endpoint_url: None,
        description: Some(format!(
            "The {} endpoint of {name}.",
            api_type.to_lowercase().replace('_', " ")
        )),
        // "The authorization types supported by this endpoint": the key the buyer is issued
        // when it registers with the seller, which is what the option's usage instructions
        // tell it to call with.
        authorization_types: Some(vec!["API_KEY".to_string()]),
        integration_protocols: Some(vec![ApiIntegrationProtocol {
            integration_protocol_type: "MCP".to_string(),
            usage_instructions: format!(
                "Add {name} as a Model Context Protocol server, authorized with the key issued \
                 at registration."
            ),
        }]),
        schemas: None,
        endpoint_url_parameters: None,
        estimated_cost_description: Some(
            "Charged under the pricing of the purchase option you accept.".to_string(),
        ),
    }
}

/// An API fulfillment option: the buyer calls the seller's API, so the option names the AWS
/// services the integration is supported on, the endpoint it is called at and the ways it is
/// accessed.
pub fn api_option(
    id: &str,
    usage_instructions: &str,
    services: Vec<AwsSupportedService>,
    available_from: i64,
    access: ApiAccess,
) -> FulfillmentOptionRecord {
    FulfillmentOptionRecord::new(FulfillmentOption::apiFulfillmentOption(
        ApiFulfillmentOption {
            fulfillment_option_id: id.to_string(),
            fulfillment_option_type: "API".to_string(),
            fulfillment_option_display_name: fulfillment_option_display_name("API"),
            usage_instructions: Some(usage_instructions.to_string()),
            aws_supported_services: services,
            available_from_time: Some(datetime(available_from)),
            api_type: Some(access.api_type.to_string()),
            quick_launch: Some(access.quick_launch.to_string()),
            endpoints: vec![api_endpoint(id, access.api_type)],
            access_models: api_access_models(id, access),
        },
    ))
}

/// The payment protocols one fulfillment option accepts: those of its agentic-commerce access
/// model, and none at all for an option that publishes no such model or is not an API option
/// (no other arm of the union models a payment protocol).
pub(super) fn accepted_payment_protocols(record: &FulfillmentOptionRecord) -> Vec<String> {
    let FulfillmentOption::apiFulfillmentOption(api) = &record.default else {
        return Vec::new();
    };
    api.access_models
        .iter()
        .filter_map(|model| match model {
            ApiAccessConfiguration::agenticCommerce(agentic) => {
                Some(agentic.payment_protocols.clone())
            }
            ApiAccessConfiguration::registrationWithSeller(_) => None,
        })
        .flatten()
        .collect()
}

impl ComAmazonawsMarketplacediscoveryAwsmarketplacediscoveryState {
    /// The payment protocols a listing supports: one per distinct protocol its products'
    /// fulfillment options accept, in product and option order.
    ///
    /// `ListingSummary$paymentProtocols` is "[t]he payment protocols that the listing
    /// supports", and the only place this model states a protocol is accepted is an API
    /// option's agentic-commerce access model — so the listing's list is the de-duplicated
    /// union of its products' options', the same projection the `PAYMENT_PROTOCOL` search
    /// filter and facet read.
    pub fn listing_payment_protocols(&self, listing: &Listing) -> Vec<PaymentProtocol> {
        let mut protocols: Vec<PaymentProtocol> = Vec::new();
        for product_id in &listing.product_ids {
            let Some(product) = self.products.get(product_id) else {
                continue;
            };
            for record in &product.fulfillment_options {
                for protocol_type in accepted_payment_protocols(record) {
                    if !protocols
                        .iter()
                        .any(|held| held.payment_protocol_type == protocol_type)
                    {
                        protocols.push(payment_protocol(&protocol_type));
                    }
                }
            }
        }
        protocols
    }
}
