// SPDX-License-Identifier: CC0-1.0

//! The TERMS a published model's agreement offer is made on: the usage prices the model is
//! metered at, the licence document accepting the offer binds the account to, and the refund
//! policy of those charges.
//!
//! PUBLISHED data, like the model rows the offers are built over: the terms a provider offers
//! its model on are the same for every account, no operation of this service writes one, and
//! reading them changes nothing. Which rows the price list carries is read off the model's own
//! published row — what a model is metered on follows what it produces — so a model's terms
//! are a projection of the catalogue rather than a second table beside it.

use super::*;

/// The unit a TOKEN price is published per: Amazon Bedrock publishes an on-demand price per
/// one thousand tokens, so a rate card row states that unit and the price of one of them.
const PER_THOUSAND_TOKENS: &str = "1K tokens";

/// The unit an IMAGE price is published per: a generated image.
const PER_IMAGE: &str = "image";

/// The unit a VIDEO price is published per: a second of generated clip.
const PER_VIDEO_SECOND: &str = "second";

/// The metered dimension of the tokens a model is PROMPTED with.
///
/// Named as Amazon Bedrock names that quantity wherever it reports it per model — the
/// `InputTokenCount` of an invocation — so a client that lines a rate card up against a
/// model's reported usage reads one name for one quantity.
pub const OFFER_DIMENSION_INPUT_TOKENS: &str = "InputTokenCount";

/// The metered dimension of the tokens a model GENERATES, named as
/// [`OFFER_DIMENSION_INPUT_TOKENS`] is and for the same reason.
pub const OFFER_DIMENSION_OUTPUT_TOKENS: &str = "OutputTokenCount";

/// The metered dimension of the images a model generates.
pub const OFFER_DIMENSION_IMAGES: &str = "ImageCount";

/// The metered dimension of the clip a model generates, metered by its duration.
pub const OFFER_DIMENSION_VIDEO_SECONDS: &str = "VideoDurationSeconds";

/// The published list price of one thousand tokens a model is PROMPTED with, as the offer's
/// rate card states it.
///
/// A seeded published figure, the way a catalogue row's publication date
/// ([`FoundationModel::start_of_life_time`]) is: this emulator publishes one list rate per
/// metered DIMENSION rather than a price list per model, because what the rate card has to
/// report is the price of each dimension the model's usage is metered on. Prompt tokens are
/// the cheaper half of a token-metered offer, as every published Amazon Bedrock price list has
/// them.
const INPUT_TOKEN_PRICE: &str = "0.0008";

/// The published list price of one thousand tokens a model GENERATES. Dearer than
/// [`INPUT_TOKEN_PRICE`], which is the shape of every published token price list.
const OUTPUT_TOKEN_PRICE: &str = "0.0032";

/// The published list price of one generated image.
const IMAGE_PRICE: &str = "0.04";

/// The published list price of one second of generated video.
const VIDEO_SECOND_PRICE: &str = "0.08";


/// The refund policy a usage-metered offer is published with: usage is billed as it is
/// incurred, so there is no prepaid charge to refund.
///
/// One sentence for the whole class, because the policy belongs to the KIND of charge the
/// offer carries rather than to one model — every offer this control plane publishes is
/// metered on usage ([`model_agreement_offers`]).
const REFUND_POLICY_DESCRIPTION: &str =
    "Charges are metered on usage as it is incurred and are not refundable.";

/// One priced row of a published rate card: the dimension, the unit its price is published
/// per and the price of one such unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PricedDimension {
    /// The metered quantity the row prices.
    dimension: &'static str,
    /// The unit the price is published per.
    unit: &'static str,
    /// The price of one unit, in the offer's currency.
    price: &'static str,
}

impl PricedDimension {
    /// The row as the `DimensionalPriceRate` a rate card carries. The `description` is the
    /// row read back as a sentence — the price, its unit and the quantity it meters — because
    /// that is what the member is for ("Description of the price rate").
    fn rate(self) -> DimensionalPriceRate {
        DimensionalPriceRate {
            dimension: Some(self.dimension.to_string()),
            price: Some(self.price.to_string()),
            unit: Some(self.unit.to_string()),
            description: Some(format!(
                "{} per {} of {}",
                self.price, self.unit, self.dimension
            )),
        }
    }
}

/// The dimensions `model`'s usage is metered on, in the order a rate card reports them.
///
/// Read off what the model PRODUCES, which is what decides how its usage is counted: a model
/// that answers with a turn of a conversation ([`model_answers_a_turn`]) is metered on the
/// tokens it is prompted with and the tokens it answers with; one that answers with an
/// embedding vector is metered on what it was given alone, because it generates no tokens;
/// one that answers with an image or a clip is metered on what it produced. A model that
/// produces more than one of those carries a row for each, so the card prices every dimension
/// its usage can be counted in.
fn priced_dimensions(model: &FoundationModel) -> Vec<PricedDimension> {
    let mut rows = vec![PricedDimension {
        dimension: OFFER_DIMENSION_INPUT_TOKENS,
        unit: PER_THOUSAND_TOKENS,
        price: INPUT_TOKEN_PRICE,
    }];
    if model_answers_a_turn(model) {
        rows.push(PricedDimension {
            dimension: OFFER_DIMENSION_OUTPUT_TOKENS,
            unit: PER_THOUSAND_TOKENS,
            price: OUTPUT_TOKEN_PRICE,
        });
    }
    if model.output_modalities.contains(&MODALITY_IMAGE) {
        rows.push(PricedDimension {
            dimension: OFFER_DIMENSION_IMAGES,
            unit: PER_IMAGE,
            price: IMAGE_PRICE,
        });
    }
    if model.output_modalities.contains(&MODALITY_VIDEO) {
        rows.push(PricedDimension {
            dimension: OFFER_DIMENSION_VIDEO_SECONDS,
            unit: PER_VIDEO_SECOND,
            price: VIDEO_SECOND_PRICE,
        });
    }
    rows
}

/// The terms the offer of `model` is made on: its usage-based price list, the licence
/// document it is accepted under and the refund policy of its charges.
///
/// Every member the model declares on `TermDetails` is reported
/// (`smithy_query(query="shape",shape="TermDetails")`: `usageBasedPricingTerm`, `legalTerm`
/// and `supportTerm` are `@required`), each carrying the published value above, so a caller
/// that reads a price before accepting an agreement, or indexes the first row of the rate
/// card, finds the terms the offer is actually made on.
///
/// `validityTerm` is the one member `TermDetails` leaves optional, and it describes "the
/// agreement duration": an offer metered on usage runs until the account withdraws from it
/// ([`model_agreement_offers`]), so there is no duration to publish and the member is absent
/// rather than carrying an invented span.
///
/// The legal term carries the PATH of the licence document
/// ([`crate::state::legal_term_document_path`]) — the one document the whole class of offers
/// is made on, since the term is published for the KIND of offer rather than per model and
/// this control plane publishes no custom licence for any model. A read announces that path
/// on the authority it is answering ([`offers_announced_on`]), because the document is
/// FETCHED and so has to name an address this process answers on.
#[must_use]
pub fn model_offer_term_details(model: &FoundationModel) -> TermDetails {
    TermDetails {
        usage_based_pricing_term: PricingTerm {
            rate_card: priced_dimensions(model)
                .into_iter()
                .map(PricedDimension::rate)
                .collect(),
        },
        legal_term: LegalTerm {
            url: Some(crate::state::legal_term_document_path()),
        },
        support_term: SupportTerm {
            refund_policy_description: Some(REFUND_POLICY_DESCRIPTION.to_string()),
        },
        validity_term: None,
    }
}

/// `offers` as they are ANNOUNCED on `endpoint_base`: the legal term's document is read at
/// the address this emulator serves it at, and every other member of the offer is reported
/// exactly as published.
///
/// The projection a READ applies, for the reason the stored value is a path at all: the
/// authority a client has to fetch the document from is the one the answering request arrived
/// on, which is known only while that request is being served
/// ([`crate::state::announced_document_base`]).
#[must_use]
pub fn offers_announced_on(offers: Vec<Offer>, endpoint_base: &str) -> Vec<Offer> {
    offers
        .into_iter()
        .map(|offer| Offer {
            term_details: TermDetails {
                legal_term: LegalTerm {
                    url: offer.term_details.legal_term.url.as_deref().map(|url| {
                        crate::state::announced_document(url, endpoint_base)
                    }),
                },
                ..offer.term_details
            },
            ..offer
        })
        .collect()
}
