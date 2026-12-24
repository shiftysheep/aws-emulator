// SPDX-License-Identifier: CC0-1.0

//! What Amazon Bedrock publishes ABOUT a model, beside what the model can do: the
//! DESCRIPTION PAGE a catalogue entry carries — its prose, the context window it is published
//! with, the day it was released and a canonical invocation of it.
//!
//! Here rather than in [`super`] so one file holds one concern; every name it declares is
//! re-exported, so a handler still reaches it as `crate::state::…`.
//!
//! WHICH MODELS CARRY ONE. A description page is published per MODEL and for a subset of the
//! catalogue: Amazon Bedrock carries one for the models whose catalogue entry documents them
//! in prose and carries none for the rest, so the block is reported for a model this
//! catalogue holds a page for (`PUBLISHED_MODEL_DESCRIPTIONS` below) and is absent from every
//! other summary rather than being filled with prose assembled out of the row's other
//! attributes.
//!
//! WHAT IS PUBLISHED AND WHAT IS DERIVED, inside a page. The prose and the context window are
//! published with the model — two models of one line differ on them, and nothing about a row
//! computes them. The release date and the invocation example are not published separately:
//! the release date is the model's launch instant, which the row already carries
//! ([`FoundationModel::start_of_life_time`]), and the example is the `InvokeModel` request
//! that names the model, which is the same request for every model of the catalogue but the
//! id in it. So those two are read off the row of the model whose page is reported.

use super::*;

/// The prose and the context window a model's own description page publishes.
///
/// Every field is `&'static` for the reason [`FoundationModel`]'s are: this is PUBLISHED data
/// rather than anything a request brings into being, so it is the same for every account and
/// no handler writes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedDescription {
    /// `description.shortDescription` — the one-line summary the entry leads with.
    pub short_description: &'static str,
    /// `description.fullDescription` — the paragraph the entry describes the model in.
    pub full_description: &'static str,
    /// `description.modelAttributes` — what the model is published as being good at, as the
    /// attribute line of the entry lists them.
    pub model_attributes: &'static str,
    /// `description.maxContextWindow` — the largest context the model is published with, in
    /// the rounded form an entry states it in ("200K"), which is why it is text rather than a
    /// number.
    ///
    /// An `Option` because a context window is published for a model a context is PROMPTED
    /// into and for no other: an image-editing model takes an image and a short instruction
    /// rather than a context, so its entry states none and one for it is not something to
    /// invent.
    pub max_context_window: Option<&'static str>,
}

/// The description page Amazon Bedrock publishes for a model, by `modelId`.
///
/// Source: the model's own entry under "Supported foundation models in Amazon Bedrock" in the
/// Amazon Bedrock User Guide — the summary line it leads with, the paragraph it describes the
/// model in, its attribute line and the context window stated for it. A model whose entry
/// carries no such page is in no row here and its summary reports no `description`
/// ([`model_description`]).
const PUBLISHED_MODEL_DESCRIPTIONS: &[(&str, PublishedDescription)] = &[
    (
        "amazon.nova-2-lite-v1:0",
        PublishedDescription {
            short_description: "Nova 2 Lite is a low-cost multimodal model that takes text, \
                                image and video input and answers in text.",
            full_description: "Amazon Nova 2 Lite is the fast, low-cost model of the Nova 2 \
                               generation: it reads text, images and video clips, answers in \
                               text, and is built for agentic workflows and for document, \
                               image and video understanding at high volume.",
            model_attributes: "Multimodal input, video understanding, agentic workflows, tool \
                               use, document understanding, low cost, low latency.",
            max_context_window: Some("300K"),
        },
    ),
    (
        "amazon.nova-pro-v1:0",
        PublishedDescription {
            short_description: "Nova Pro is a highly capable multimodal model balancing \
                                accuracy, speed and cost for a wide range of tasks.",
            full_description: "Amazon Nova Pro is the most capable multimodal model of the \
                               Amazon Nova line: it reads text, images and video clips and \
                               answers in text, and it is the model of the line to pick for \
                               video summarisation, document question answering, complex \
                               agentic workflows and software development tasks.",
            model_attributes: "Multimodal input, video understanding, complex reasoning, \
                               agentic workflows, tool use, fine-tuning, distillation.",
            max_context_window: Some("300K"),
        },
    ),
    (
        "anthropic.claude-opus-4-1-20250805-v1:0",
        PublishedDescription {
            short_description: "Claude Opus 4.1 is Anthropic's most capable model for \
                                long-running agentic and coding work.",
            full_description: "Claude Opus 4.1 is Anthropic's frontier model for the hardest \
                               coding, research and agentic tasks: it sustains hours of \
                               multi-step work, refactors across a whole repository, and \
                               reasons over long documents with extended thinking.",
            model_attributes: "Hybrid reasoning, extended thinking, frontier code \
                               generation, long-horizon agentic work, computer use, tool \
                               use, text and image inputs, steering and memory.",
            max_context_window: Some("200K"),
        },
    ),
    (
        "cohere.embed-v4:0",
        PublishedDescription {
            short_description: "Embed 4 embeds text, images and mixed documents in over 100 \
                                languages into one vector space.",
            full_description: "Cohere Embed 4 is a multimodal embedding model: it embeds a \
                               passage, an image or a whole scanned document into one vector \
                               space across more than 100 languages, and it emits vectors at \
                               several dimensions and at int8 and binary precision so a large \
                               index stays affordable.",
            model_attributes: "Multimodal embeddings, multilingual, variable dimensions, \
                               compressed embeddings, retrieval augmented generation, \
                               document understanding.",
            max_context_window: Some("128K"),
        },
    ),
    (
        "deepseek.v3-v1:0",
        PublishedDescription {
            short_description: "DeepSeek-V3 is a mixture-of-experts model for general text \
                                and code generation.",
            full_description: "DeepSeek-V3 is a mixture-of-experts model that activates a \
                               fraction of its parameters per token: it answers general text, \
                               code and agentic prompts at the quality of a much larger dense \
                               model while keeping the cost of a small one, and it supports \
                               tool use and structured output.",
            model_attributes: "Mixture of experts, code generation, agentic workflows, tool \
                               use, structured output, text only.",
            max_context_window: Some("128K"),
        },
    ),
    // The Stability AI image-editing services: each takes an image and a short instruction
    // and answers with an image, so each entry documents the EDIT it performs and states no
    // context window.
    (
        "stability.stable-conservative-upscale-v1:0",
        PublishedDescription {
            short_description: "Conservative Upscale enlarges an image up to 4K while \
                                preserving every aspect of the original.",
            full_description: "Stability AI Conservative Upscale enlarges an image of \
                               ordinary quality up to four megapixels while staying faithful \
                               to it: it adds the detail the larger canvas needs without \
                               reimagining the subject, the composition or the style of the \
                               image it was given.",
            model_attributes: "Image upscaling, detail preservation, faithful enlargement, \
                               4K output.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-creative-upscale-v1:0",
        PublishedDescription {
            short_description: "Creative Upscale enlarges a heavily degraded image up to 4K, \
                                reimagining the detail it lost.",
            full_description: "Stability AI Creative Upscale enlarges a small or heavily \
                               degraded image up to four megapixels: it reimagines the detail \
                               the original no longer carries, guided by the prompt it is \
                               given, so a low-resolution source becomes a usable image \
                               rather than a sharpened blur.",
            model_attributes: "Image upscaling, detail reconstruction, prompt guidance, 4K \
                               output.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-fast-upscale-v1:0",
        PublishedDescription {
            short_description: "Fast Upscaler enlarges an image fourfold in a fraction of a \
                                second.",
            full_description: "Stability AI Fast Upscaler enlarges an image fourfold at the \
                               lowest cost and latency of the upscaling services: it is the \
                               one to pick for a thumbnail, a product image or any volume of \
                               images that needs a larger version rather than a reimagined \
                               one.",
            model_attributes: "Image upscaling, 4x enlargement, low latency, low cost.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-control-sketch-v1:0",
        PublishedDescription {
            short_description: "Control Sketch turns a sketch or a line drawing into a \
                                finished image.",
            full_description: "Stability AI Control Sketch renders a sketch, a line drawing \
                               or a rough layout as a finished image guided by the prompt it \
                               is given, keeping the lines of the drawing while the prompt \
                               decides the subject, the material and the lighting.",
            model_attributes: "Image to image, sketch guidance, structure control, prompt \
                               guidance.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-control-structure-v1:0",
        PublishedDescription {
            short_description: "Control Structure generates an image that keeps the structure \
                                of the image it is given.",
            full_description: "Stability AI Control Structure generates a new image along the \
                               structure of the one it is given: the depth and the layout of \
                               the input are preserved while the prompt decides everything \
                               else, which is what an interior rendering or a product mock-up \
                               needs.",
            model_attributes: "Image to image, structure control, depth preservation, prompt \
                               guidance.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-erase-object-v1:0",
        PublishedDescription {
            short_description: "Erase Object removes an unwanted object from an image and \
                                fills in what was behind it.",
            full_description: "Stability AI Erase Object removes the part of an image a mask \
                               marks and reconstructs the background behind it, so a stray \
                               object, a watermark or a passer-by leaves no trace in the \
                               image that is answered.",
            model_attributes: "Image editing, object removal, mask guided, background \
                               reconstruction.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-inpaint-v1:0",
        PublishedDescription {
            short_description: "Inpaint fills in or replaces the area of an image a mask \
                                marks.",
            full_description: "Stability AI Inpaint modifies an image inside the area a mask \
                               marks and leaves the rest of it untouched: it fills the area \
                               in from its surroundings, or replaces what is there with what \
                               the prompt asks for, blending the edit into the image around \
                               it.",
            model_attributes: "Image editing, inpainting, mask guided, prompt guidance, \
                               seamless blending.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-remove-background-v1:0",
        PublishedDescription {
            short_description: "Remove Background separates the subject of an image from its \
                                background.",
            full_description: "Stability AI Remove Background finds the subject of an image \
                               and removes everything behind it, answering with a cut-out on \
                               a transparent background, which is what a product catalogue or \
                               a composition over another scene needs.",
            model_attributes: "Image editing, background removal, subject segmentation, \
                               transparent output.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-search-recolor-v1:0",
        PublishedDescription {
            short_description: "Search and Recolor changes the colour of an object a prompt \
                                names, with no mask.",
            full_description: "Stability AI Search and Recolor finds the object a prompt \
                               names inside an image and recolours it as a second prompt \
                               asks, leaving the rest of the image and the material and the \
                               shading of the object itself as they were, so no mask has to \
                               be drawn.",
            model_attributes: "Image editing, prompt-addressed objects, recolouring, \
                               mask-free editing.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-search-replace-v1:0",
        PublishedDescription {
            short_description: "Search and Replace swaps an object a prompt names for another \
                                one, with no mask.",
            full_description: "Stability AI Search and Replace finds the object a prompt \
                               names inside an image and replaces it with the object a second \
                               prompt asks for, matching the perspective and the lighting of \
                               the scene, so an object is swapped without a mask being drawn \
                               around it.",
            model_attributes: "Image editing, prompt-addressed objects, object replacement, \
                               mask-free editing.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-image-style-guide-v1:0",
        PublishedDescription {
            short_description: "Style Guide generates an image in the style of a reference \
                                image.",
            full_description: "Stability AI Style Guide generates an image from a prompt in \
                               the visual style of a reference image: the palette, the \
                               texture and the rendering of the reference carry over while \
                               the prompt decides the subject, which is how a brand keeps one \
                               look across a set of images.",
            model_attributes: "Image generation, style reference, brand consistency, prompt \
                               guidance.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-outpaint-v1:0",
        PublishedDescription {
            short_description: "Outpaint extends an image beyond its edges in any direction.",
            full_description: "Stability AI Outpaint adds canvas to an image on any side and \
                               paints what belongs there: a portrait becomes a landscape, a \
                               cropped subject regains its surroundings, and the new area \
                               continues the scene it was extended from.",
            model_attributes: "Image editing, outpainting, canvas extension, scene \
                               continuation, prompt guidance.",
            max_context_window: None,
        },
    ),
    (
        "stability.stable-style-transfer-v1:0",
        PublishedDescription {
            short_description: "Style Transfer applies the style of one image to the content \
                                of another.",
            full_description: "Stability AI Style Transfer takes a content image and a style \
                               image and answers with the content rendered in that style: the \
                               subject and the composition of the one are kept while the \
                               palette and the brushwork of the other are applied over them.",
            model_attributes: "Image editing, style transfer, content preservation, artistic \
                               rendering.",
            max_context_window: None,
        },
    ),
];

/// The DESCRIPTION a foundation model listing and a foundation model read report for `model`,
/// or `None` for a model whose catalogue entry carries no description page.
///
/// A page states the prose and the context window published for the model
/// (`PUBLISHED_MODEL_DESCRIPTIONS`), the model's own release date — its launch instant, read
/// off the row — and a canonical invocation of its own id (`invoke_example`). A member the
/// entry publishes no value for is dropped rather than invented, which is also why `policy` —
/// the use policy a provider attaches to a model, which no entry of this catalogue states — is
/// carried by no description.
#[must_use]
pub fn model_description(model: &FoundationModel) -> Option<ModelDescription> {
    let published = published_description(model.model_id)?;
    Some(ModelDescription {
        full_description: Some(published.full_description.to_string()),
        short_description: Some(published.short_description.to_string()),
        model_attributes: Some(published.model_attributes.to_string()),
        max_context_window: published
            .max_context_window
            .map(::std::string::ToString::to_string),
        invoke_example: Some(invoke_example(model.model_id)),
        release_date: Some(model.start_of_life_time.to_string()),
        policy: None,
    })
}

/// The description page published for the model `model_id` names, or `None` for a model whose
/// catalogue entry carries none.
#[must_use]
pub fn published_description(model_id: &str) -> Option<&'static PublishedDescription> {
    PUBLISHED_MODEL_DESCRIPTIONS
        .iter()
        .find(|(published_for, _)| *published_for == model_id)
        .map(|(_, description)| description)
}

/// A canonical invocation of the model `model_id` names: the `InvokeModel` request that names
/// it, with the body left to the caller.
///
/// DERIVED from the id rather than published per model, because it is the same request for
/// every model of the catalogue but the id in it: Amazon Bedrock takes and answers an
/// invocation as JSON, so the example states the model id, the content type the request
/// carries, the media type the caller accepts, and a placeholder for the provider-specific
/// body. Private to this module, so the only id it ever renders is the id of a row the
/// catalogue publishes.
fn invoke_example(model_id: &str) -> String {
    format!(
        "{{ \"modelId\": \"{model_id}\", \"contentType\": \"application/json\", \
         \"accept\": \"application/json\", \"body\": \"...\" }}"
    )
}
