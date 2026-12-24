// SPDX-License-Identifier: CC0-1.0

//! What a `Monetize` action answers the request it matched, and the payment requirements
//! the client completes payment against.
//!
//! `MonetizeAction` states the envelope: "when WAF applies this action, it returns an HTTP
//! 402 Payment Required response containing pricing information that the requesting client
//! uses to complete payment and gain access to the resource. This is a terminating action —
//! if the client does not complete the 402 payment flow, the request is blocked." So a
//! matching request is answered AT THE EDGE, with none of the origin's bytes, and what the
//! answer carries is the price the web ACL's `MonetizationConfig` configures: the
//! requirements document in the [`PAYMENT_REQUIRED_HEADER`] and the fixed body naming the
//! protocol it is written in ([`PAYMENT_REQUIRED_BODY`]).
//!
//! The document is the x402 payment-requirements document a paying client reads: its
//! version, why this request is being charged, the resource the payment is for, and one
//! offer per network the web ACL's configuration configures — the scheme a payment is made
//! under, the blockchain network it settles on, the amount in the asset's own base units,
//! the asset itself, the address the payment goes to, how long the client has to complete
//! it, and the asset details an EVM signature needs.
//! Every variable part is read from the configuration the web ACL was
//! saved with and from the rule's own `PriceMultiplier`: nothing here invents a price, a
//! network or an address.
//!
//! A configuration this service holds no receiving address for — one settling through a
//! connected account, whose "wallet addresses are managed for the connected account rather
//! than configured by you" (`ConnectedAccountConfig`) — has no `payTo` to state, so the
//! request is still answered `402` and the requirements document is left out rather than
//! written with an address nothing manages here.

use super::*;
use crate::ops::types::{MonetizationConfig, MonetizeAction, PaymentNetwork};

/// The status a `Monetize` action answers with: "an HTTP 402 Payment Required response"
/// (`MonetizeAction`).
pub const PAYMENT_REQUIRED_STATUS: u16 = 402;

/// The response header the payment requirements travel in, base64-encoded.
pub const PAYMENT_REQUIRED_HEADER: &str = "payment-required";

/// The body a `Monetize` action serves: the error the status names and the payment
/// protocol the requirements are written in, so a client that reads the body alone knows
/// which flow to run.
pub const PAYMENT_REQUIRED_BODY: &str = r#"{"error": "payment_required", "protocol": "x402"}"#;

/// The media type [`PAYMENT_REQUIRED_BODY`] is served as.
const PAYMENT_REQUIRED_MEDIA_TYPE: &str = "application/json";

/// The request header a client carries its signed payment authorization in, which is what
/// it resubmits the request with to "complete payment and gain access to the resource"
/// (`MonetizeAction`).
///
/// The name is the one the requirements document itself names in the error it states for a
/// request that carried none ([`PAYMENT_SIGNATURE_REQUIRED_ERROR`], as the recorded 402
/// words it), so the two cannot name different headers.
pub const PAYMENT_SIGNATURE_HEADER: &str = "payment-signature";

/// Why a request carrying NO payment authorization is being charged: the header it has to
/// carry, named as the requirements document names it.
const PAYMENT_SIGNATURE_REQUIRED_ERROR: &str = "PAYMENT-SIGNATURE header is required";

/// Why a request that DID carry an authorization is still being charged.
///
/// A payment is completed by a transfer on the blockchain network the offer names, and
/// this emulator settles nothing on any such network: it opens no connection to one and
/// holds no wallet there, so an authorization a client presents is never confirmed and the
/// request stays unpaid rather than being reported as settled.
const PAYMENT_SIGNATURE_UNVERIFIED_ERROR: &str = "PAYMENT-SIGNATURE could not be verified";

/// The version of the payment-requirements document this response carries.
const X402_VERSION: i64 = 2;

/// The payment scheme one offer is made under: `exact` — the payer transfers exactly the
/// amount the offer names.
const X402_EXACT_SCHEME: &str = "exact";

/// How long a client has to complete the payment the offer names, in seconds.
///
/// The offer's own `maxTimeoutSeconds`: the window it stays payable for, stated so a client
/// knows whether it can still settle. The figure is the one a recorded WAF offer carries,
/// and it is a span of the OFFER rather than of this emulator: nothing here waits for it,
/// and no state of this emulator changes when it passes.
const X402_MAX_TIMEOUT_SECONDS: i64 = 300;

/// The `PriceMultiplier` a `Monetize` action that names none applies: "an integer
/// multiplier applied to the base price defined in the web ACL's `MonetizationConfig`"
/// (`MonetizeAction$PriceMultiplier`) — an absent multiplier multiplies the base price by
/// one, which is the base price itself.
const DEFAULT_PRICE_MULTIPLIER: u32 = 1;

/// One blockchain network as a payment offer names it: the network id an x402 client
/// knows it by, the asset a price in `USDC` is paid in on it, and the asset details an
/// EVM signature over that asset needs.
struct NetworkOffer {
    /// The network id the x402 document carries: the chain-agnostic identifier (CAIP-2)
    /// of the network — `eip155:<chain id>` for an EVM chain and `solana:<the first 32
    /// characters of the cluster's genesis hash>` for a Solana cluster.
    network: &'static str,
    /// The address of the USDC token on that network — the contract on an EVM chain and
    /// the mint on Solana, as its issuer publishes them.
    asset: &'static str,
    /// The `name` and `version` of the asset's EIP-712 domain, which a payer signing an
    /// EVM transfer authorization needs; `None` on a network whose signatures carry no
    /// such domain.
    eip712: Option<(&'static str, &'static str)>,
}

/// What each `BlockchainChain` is to a paying client: "production networks: `BASE` (Base
/// mainnet), `SOLANA` (Solana mainnet). Test networks: `BASE_SEPOLIA` (Base Sepolia
/// testnet), `SOLANA_DEVNET` (Solana Devnet)" (`PaymentNetwork$Chain`), each as the
/// chain-agnostic network identifier a payment offer names it by and with the address USDC
/// is issued at on it.
///
/// Reference data about the networks themselves, like every other published address this
/// emulator states: a payment offer names the network a payer settles on — Base mainnet is
/// EVM chain 8453 and Base Sepolia chain 84532, and a Solana cluster is identified by the
/// first 32 characters of its genesis hash — and the asset it transfers, which on these
/// four networks is the published USDC token.
const NETWORK_OFFERS: &[(&str, NetworkOffer)] = &[
    (
        "BASE",
        NetworkOffer {
            network: "eip155:8453",
            asset: "0x833589fCD6eDb6E08f4c7C32D4f71b54bdA02913",
            eip712: Some(("USD Coin", "2")),
        },
    ),
    (
        "BASE_SEPOLIA",
        NetworkOffer {
            network: "eip155:84532",
            asset: "0x036CbD53842c5426634e7929541eC2318f3dCF7e",
            eip712: Some(("USDC", "2")),
        },
    ),
    (
        "SOLANA",
        NetworkOffer {
            network: "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp",
            asset: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
            eip712: None,
        },
    ),
    (
        "SOLANA_DEVNET",
        NetworkOffer {
            network: "solana:EtWTRABZaYq6iMfeYKouRu166VU2xqa1",
            asset: "4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU",
            eip712: None,
        },
    ),
];

/// The response WAF serves for a request the `Monetize` action `priced` matched, under the
/// web ACL `web_acl`'s own monetization settings.
///
/// ALWAYS a response: the status and the body are the action's envelope, served whatever the
/// configuration says; the requirements header is carried for a configuration this service
/// holds a receiving address in ([`payment_requirements`]), and states why THIS request is
/// being charged ([`charged_because`]).
pub(super) fn served(
    web_acl: &WebACL,
    priced: &MonetizeAction,
    request: &InspectedRequest,
    context: &ViewerContext,
) -> EdgeResponse {
    let requirements = web_acl.monetization_config.as_ref().and_then(|config| {
        payment_requirements(
            config,
            priced,
            charged_because(request),
            addressed(request, context).as_deref(),
        )
    });
    EdgeResponse {
        status: PAYMENT_REQUIRED_STATUS,
        content_type: Some(PAYMENT_REQUIRED_MEDIA_TYPE.to_string()),
        body: PAYMENT_REQUIRED_BODY.as_bytes().to_vec(),
        headers: requirements
            .map(|document| vec![(PAYMENT_REQUIRED_HEADER.to_string(), document)])
            .unwrap_or_default(),
    }
}

/// The RESOURCE this request asked for, as the URL a paying client re-requests it at:
/// the scheme it dialled, the host it addressed and the target it asked for.
///
/// A payment offer is for one resource, so the requirements name it — and the name is the
/// request's own: the host the VIEWER addressed (`Host`, as the client sent it) under the
/// scheme it dialled, which only the serving plane states ([`ViewerContext`]). `None` where
/// either is unknown, in which case the document states no resource rather than one
/// composed from a value nothing stated.
fn addressed(request: &InspectedRequest, context: &ViewerContext) -> Option<String> {
    let scheme = context.scheme.as_deref()?;
    let host = request.header("host").filter(|host| !host.is_empty())?;
    Some(format!("{scheme}://{host}{}", request.request_uri()))
}

/// Why `request` is being charged rather than served: it carried no payment authorization
/// at all ([`PAYMENT_SIGNATURE_REQUIRED_ERROR`]), or it carried one this emulator cannot
/// confirm ([`PAYMENT_SIGNATURE_UNVERIFIED_ERROR`]).
fn charged_because(request: &InspectedRequest) -> &'static str {
    match request.header(PAYMENT_SIGNATURE_HEADER) {
        None => PAYMENT_SIGNATURE_REQUIRED_ERROR,
        Some(presented) if presented.trim().is_empty() => PAYMENT_SIGNATURE_REQUIRED_ERROR,
        Some(_) => PAYMENT_SIGNATURE_UNVERIFIED_ERROR,
    }
}

/// The payment requirements one matching request is offered, base64-encoded as the header
/// carries them — `None` for a configuration that names no network this service holds a
/// receiving address for.
///
/// ONE offer per network the configuration configures, in the order the save wrote them:
/// `CryptoConfig$PaymentNetworks` is "the blockchain payment networks configured to receive
/// payments" and a payer picks the one it can settle on, so every configured network is
/// offered rather than only the first. Each offer's price is "the base price multiplied by
/// this value" (`MonetizeAction$PriceMultiplier`) in the asset's own base units, and a
/// network this emulator has no payment offer for is left out.
///
/// `error` is why this request is being charged rather than served, which is what tells a
/// client whether to complete the payment flow or to correct what it presented.
pub(super) fn payment_requirements(
    config: &MonetizationConfig,
    priced: &MonetizeAction,
    error: &str,
    resource: Option<&str>,
) -> Option<String> {
    let offers: Vec<::serde_json::Value> = config
        .crypto_config
        .as_ref()?
        .payment_networks
        .iter()
        .filter_map(|network| offered(network, priced))
        .collect();
    if offers.is_empty() {
        return None;
    }
    let mut document = ::serde_json::json!({
        "x402Version": X402_VERSION,
        "error": error,
        "accepts": offers,
    });
    if let Some(resource) = resource {
        document["resource"] = ::serde_json::json!({ "url": resource });
    }
    Some(::base64::Engine::encode(
        &::base64::engine::general_purpose::STANDARD,
        document.to_string().as_bytes(),
    ))
}

/// One `accepts` entry: what a payer transfers, where, and to whom.
///
/// The price is the network's own first entry: `PaymentNetwork$Prices` is "the price
/// configuration for this payment network" and the model bounds it at exactly one
/// (`Prices`, length 1..1), so one network states one price.
fn offered(network: &PaymentNetwork, priced: &MonetizeAction) -> Option<::serde_json::Value> {
    let known = NETWORK_OFFERS
        .iter()
        .find_map(|(chain, offer)| (*chain == network.chain).then_some(offer))?;
    let price = network.prices.first()?;
    let mut offer = ::serde_json::json!({
        "scheme": X402_EXACT_SCHEME,
        "network": known.network,
        "amount": base_units(&price.amount, priced.price_multiplier.as_deref()),
        "asset": known.asset,
        "payTo": network.wallet_address,
        "maxTimeoutSeconds": X402_MAX_TIMEOUT_SECONDS,
    });
    if let Some((name, version)) = known.eip712 {
        offer["extra"] = ::serde_json::json!({ "name": name, "version": version });
    }
    Some(offer)
}

/// The amount one request costs, in the asset's own BASE UNITS, as the decimal string a
/// payment offer carries.
///
/// Two readings compose it. The PRICE is "the price per request as a decimal string in the
/// specified currency" (`Price$Amount`), read as the exact decimal it spells through the
/// one reading of a monetization amount this service has
/// ([`crate::state::monetization_amount`]). The MULTIPLIER is "an integer multiplier
/// applied to the base price defined in the web ACL's `MonetizationConfig`. The effective
/// price for the request is the base price multiplied by this value"
/// (`MonetizeAction$PriceMultiplier`), so the product is what the request costs. A
/// multiplier the member's own pattern does not admit is no multiplier at all and counts
/// as [`DEFAULT_PRICE_MULTIPLIER`].
///
/// The offer states that quantity in the asset's smallest unit, because that is what an
/// on-chain transfer moves: `Currency` names one denomination, `USDC`, whose smallest unit
/// is one millionth of a token ([`crate::state::MONETIZATION_AMOUNT_SCALE`]).
fn base_units(amount: &str, multiplier: Option<&str>) -> String {
    let multiplier = multiplier
        .and_then(|value| value.parse::<u32>().ok())
        .unwrap_or(DEFAULT_PRICE_MULTIPLIER);
    let scale = ::bigdecimal::BigDecimal::from(10i64)
        .with_scale(0)
        .powi(crate::state::MONETIZATION_AMOUNT_SCALE);
    let units = crate::state::monetization_amount(amount)
        * ::bigdecimal::BigDecimal::from(multiplier)
        * scale;
    units.with_scale(0).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{CryptoConfig, Price};

    /// One row of the pricing table: the case, the chain the configuration names, the base
    /// price, the rule's multiplier, the network id the offer must carry and the amount it
    /// must name in the asset's base units.
    type PricedRow = (
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
        &'static str,
        &'static str,
    );

    /// One row of the offer-count table: the case, the configuration and how many offers the
    /// requirements must carry.
    type OfferedRow = (&'static str, Option<MonetizationConfig>, usize);

    /// One row of the charged-because table: the case, what the request presented in the
    /// authorization header and the reason the requirements must state.
    type ChargedRow = (&'static str, Option<&'static str>, &'static str);

    /// One monetization configuration paying `amount` on `chain` into `wallet`.
    fn configured(chain: &str, wallet: &str, amount: &str) -> MonetizationConfig {        MonetizationConfig {
            crypto_config: Some(CryptoConfig {
                payment_networks: vec![PaymentNetwork {
                    chain: chain.to_string(),
                    wallet_address: wallet.to_string(),
                    prices: vec![Price {
                        amount: amount.to_string(),
                        currency: "USDC".to_string(),
                    }],
                }],
            }),
            connected_account_configs: None,
            currency_mode: None,
        }
    }

    /// A viewer request carrying `payment`, the authorization header a client resubmits a
    /// charged request with, or none at all.
    fn viewer(payment: Option<&str>) -> InspectedRequest {
        let mut headers = vec![("host".to_string(), "d111111abcdef8.test".to_string())];
        if let Some(value) = payment {
            headers.push((PAYMENT_SIGNATURE_HEADER.to_string(), value.to_string()));
        }
        InspectedRequest::of_parts(
            "GET",
            "/object.txt",
            "",
            headers,
            Vec::new(),
            crate::service::edge::IN_PROCESS_CLIENT_IP,
        )
    }

    /// The connection a viewer dialled this plane over.
    fn dialled() -> ViewerContext {
        ViewerContext {
            scheme: Some("https".to_string()),
            ..ViewerContext::default()
        }
    }

    /// The requirements document the header carries, decoded back into JSON.
    fn decoded(header: &str) -> ::serde_json::Value {
        let bytes = ::base64::Engine::decode(
            &::base64::engine::general_purpose::STANDARD,
            header,
        )
        .expect("the header carries base64");
        ::serde_json::from_slice(&bytes).expect("the document is JSON")
    }

    /// RULE: a matching request is answered at the edge with 402, the fixed body naming the
    /// payment protocol, and payment requirements whose single offer carries the configured
    /// network, the configured receiving address and the base price multiplied by the
    /// rule's own multiplier, in the asset's base units.
    ///
    /// The rows span what the configuration and the rule vary: the network (both
    /// production chains and both test ones, so every value `BlockchainChain` declares is
    /// priced), the base price (whole, fractional and the smallest the member admits) and
    /// the multiplier (absent, one, and the largest the member admits).
    #[test]
    fn a_monetize_action_prices_the_request_from_the_configuration_and_the_multiplier() {
        let rows: &[PricedRow] = &[
            ("base mainnet, whole price", "BASE", "1", None, "eip155:8453", "1000000"),
            ("base sepolia, fractional price", "BASE_SEPOLIA", "0.001", None, "eip155:84532", "1000"),
            ("base sepolia, multiplied", "BASE_SEPOLIA", "0.01", Some("5"), "eip155:84532", "50000"),
            ("solana, the largest multiplier", "SOLANA", "0.5", Some("100"), "solana:5eykt4UsFv8P8NJdTREpY1vzqKqZKvdp", "50000000"),
            ("solana devnet, multiplier of one", "SOLANA_DEVNET", "2.5", Some("1"), "solana:EtWTRABZaYq6iMfeYKouRu166VU2xqa1", "2500000"),
            ("a multiplier outside the pattern", "BASE", "1", Some("x"), "eip155:8453", "1000000"),
        ];
        for (case, chain, amount, multiplier, network, expected) in rows {
            let wallet = "0x0000000000000000000000000000000000001234";
            let web_acl = WebACL {
                monetization_config: Some(configured(chain, wallet, amount)),
                ..WebACL::default()
            };
            let priced = MonetizeAction {
                price_multiplier: multiplier.map(str::to_string),
            };
            let served = served(&web_acl, &priced, &viewer(None), &dialled());
            assert_eq!(
                served.status, PAYMENT_REQUIRED_STATUS,
                "case {case:?}: expected the payment-required status, got {}",
                served.status
            );
            assert_eq!(
                String::from_utf8_lossy(&served.body),
                PAYMENT_REQUIRED_BODY,
                "case {case:?}: expected the payment-required body, got {:?}",
                String::from_utf8_lossy(&served.body)
            );
            let header = served
                .headers
                .iter()
                .find(|(name, _)| name == PAYMENT_REQUIRED_HEADER)
                .map(|(_, value)| value.clone())
                .unwrap_or_else(|| panic!("case {case:?}: expected the requirements header"));
            let document = decoded(&header);
            assert_eq!(
                document["x402Version"],
                ::serde_json::json!(X402_VERSION),
                "case {case:?}: expected version {X402_VERSION}, got {document}"
            );
            let accepts = document["accepts"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: expected one offer, got {document}"));
            assert_eq!(
                accepts.len(),
                1,
                "case {case:?}: expected exactly one offer, got {document}"
            );
            let offer = &accepts[0];
            assert_eq!(
                (
                    offer["scheme"].as_str(),
                    offer["network"].as_str(),
                    offer["amount"].as_str(),
                    offer["payTo"].as_str(),
                ),
                (
                    Some(X402_EXACT_SCHEME),
                    Some(*network),
                    Some(*expected),
                    Some(wallet),
                ),
                "case {case:?}: expected {expected} on {network:?} to {wallet:?}, got {offer}"
            );
            assert!(
                offer["asset"].as_str().is_some_and(|asset| !asset.is_empty())
                    && offer["maxTimeoutSeconds"].as_i64().is_some(),
                "case {case:?}: expected the asset and the timeout to be stated, got {offer}"
            );
            // The resource the offer is FOR: the URL the viewer asked for, composed from
            // the scheme it dialled, the host it addressed and the target it requested.
            assert_eq!(
                document["resource"]["url"].as_str(),
                Some("https://d111111abcdef8.test/object.txt"),
                "case {case:?}: expected the requested URL as the resource, got {document}"
            );
        }
    }

    /// RULE: the answer is the action's own envelope whatever the configuration holds, the
    /// requirements document is carried only where this service holds a receiving address to
    /// state — a configuration settling through a connected account manages that address
    /// elsewhere, so no offer is written for it — and a configuration naming SEVERAL
    /// networks offers each of them.
    #[test]
    fn the_requirements_are_carried_only_where_a_receiving_address_is_configured() {
        let rows: &[OfferedRow] = &[
            (
                "a configured wallet",
                Some(configured("BASE", "0x0000000000000000000000000000000000001234", "1")),
                1,
            ),
            (
                "both of the networks a configuration may name",
                Some(MonetizationConfig {
                    crypto_config: Some(CryptoConfig {
                        payment_networks: vec![
                            PaymentNetwork {
                                chain: "BASE".to_string(),
                                wallet_address: "0x0000000000000000000000000000000000001234"
                                    .to_string(),
                                prices: vec![Price {
                                    amount: "1".to_string(),
                                    currency: "USDC".to_string(),
                                }],
                            },
                            PaymentNetwork {
                                chain: "SOLANA".to_string(),
                                wallet_address: "So11111111111111111111111111111111111111112"
                                    .to_string(),
                                prices: vec![Price {
                                    amount: "2".to_string(),
                                    currency: "USDC".to_string(),
                                }],
                            },
                        ],
                    }),
                    connected_account_configs: None,
                    currency_mode: None,
                }),
                2,
            ),
            (
                "a connected account alone",
                Some(MonetizationConfig {
                    crypto_config: None,
                    connected_account_configs: Some(Vec::new()),
                    currency_mode: None,
                }),
                0,
            ),
            (
                "a network no payment offer names",
                Some(configured("NOT_A_CHAIN", "0x1234", "1")),
                0,
            ),
            ("no monetization configuration at all", None, 0),
        ];
        for (case, config, offers) in rows {
            let web_acl = WebACL {
                monetization_config: config.clone(),
                ..WebACL::default()
            };
            let served = served(&web_acl, &MonetizeAction::default(), &viewer(None), &dialled());
            assert_eq!(
                served.status, PAYMENT_REQUIRED_STATUS,
                "case {case:?}: expected the payment-required status, got {}",
                served.status
            );
            let carried = served
                .headers
                .iter()
                .find(|(name, _)| name == PAYMENT_REQUIRED_HEADER)
                .map(|(_, value)| decoded(value));
            let counted = carried
                .as_ref()
                .and_then(|document| document["accepts"].as_array().map(Vec::len))
                .unwrap_or_default();
            assert_eq!(
                counted, *offers,
                "case {case:?}: expected {offers} offer(s), got {carried:?}"
            );
        }
    }

    /// RULE: the requirements say WHY this request is being charged rather than served: a
    /// request carrying no payment authorization is told the header it has to carry, and
    /// one that carried an authorization is told it was not confirmed — nothing settles a
    /// transfer on a blockchain network here, so a presented authorization is never
    /// reported as paid.
    #[test]
    fn the_requirements_say_why_this_request_is_charged() {
        // The rows differ along what the request presented in the authorization header.
        let rows: &[ChargedRow] = &[
            ("no authorization at all", None, PAYMENT_SIGNATURE_REQUIRED_ERROR),
            ("an empty authorization", Some("   "), PAYMENT_SIGNATURE_REQUIRED_ERROR),
            (
                "a presented authorization",
                Some("eyJzaWduYXR1cmUiOiAiMHhhYmMifQ=="),
                PAYMENT_SIGNATURE_UNVERIFIED_ERROR,
            ),
        ];
        for (case, presented, expected) in rows {
            let web_acl = WebACL {
                monetization_config: Some(configured(
                    "BASE_SEPOLIA",
                    "0x0000000000000000000000000000000000001234",
                    "0.01",
                )),
                ..WebACL::default()
            };
            let served = served(
                &web_acl,
                &MonetizeAction::default(),
                &viewer(*presented),
                &dialled(),
            );
            let header = served
                .headers
                .iter()
                .find(|(name, _)| name == PAYMENT_REQUIRED_HEADER)
                .map(|(_, value)| value.clone())
                .unwrap_or_else(|| panic!("case {case:?}: expected the requirements header"));
            let document = decoded(&header);
            assert_eq!(
                document["error"].as_str(),
                Some(*expected),
                "case {case:?}: expected the reason {expected:?}, got {document}"
            );
        }
    }
}
