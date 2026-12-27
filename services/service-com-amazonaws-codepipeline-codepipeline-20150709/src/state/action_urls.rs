// SPDX-License-Identifier: CC0-1.0

//! The URLs a reported action carries: the deep link an action's state names for the
//! resource the action acts on.
//!
//! # The rule this module implements
//!
//! An action type publishes URL TEMPLATES rather than URLs
//! (`ActionTypeSettings$entityUrlTemplate` is "[t]he URL returned to the CodePipeline
//! console that provides a deep link to the resources of the external system"), and a
//! template refers to the action's own configuration by name: `CreateCustomActionType`
//! documents "[y]ou can refer to a name in the configuration properties of the custom
//! action within the URL templates by following the format of {Config:name}".
//! `ActionState$entityUrl` is the other end of that: "[a] URL link for more information
//! about the state of the action, such as a deployment group details page". So the URL a
//! state reports is the template of the action type the action NAMES, with every
//! `{Config:<property>}` reference replaced by the value that action's configuration
//! gives that property — a fact about the stored declaration, which is why it is reported
//! for a declared action whether or not an execution has run it yet.
//!
//! # Which HOST the reported URL names
//!
//! The console substitution point a template of the service's own catalog carries
//! ([`super::CATALOG_CONSOLE_PLACEHOLDER`]) stands for the AWS management console the deep
//! link opens in — `entityUrlTemplate` is "[t]he URL returned to the CodePipeline console" —
//! so a reported link resolves it to the console base of the PARTITION the Region read for
//! belongs to ([`console_base`]), and the template's own fixed path, query and fragment — the
//! Region point among them — follow it unchanged. The authority of a reported link is a
//! property of the resource it names, not of the request that read it: a link resolved onto
//! the address this process is reached at would name the service's own API endpoint, which
//! serves no console page, and would publish this environment's bind address in a modelled
//! response member.
//!
//! A template that names its OWN host — a partner's page, or one a caller registered with a
//! custom action type — keeps that host, because that text is the partner's or the caller's
//! own and this service reports it rather than composing it. The console point is the one
//! substitution point a reported link resolves an authority for.
//!
//! The CATALOG read is NOT a caller of the same expander, and that is the rule's other
//! half: a published `ActionTypeSettings` member is a TEMPLATE for its reader to resolve, so
//! a listing reports it as the catalog holds it — the console point, the Region point and
//! the per-action points `{Config:<property>}`, `{RevisionId}` and `{ExternalExecutionId}`
//! all still in the text
//! ([`ComAmazonawsCodepipelineCodepipeline20150709State::action_type_catalog`]). A reported
//! LINK is the other end of that one text: it names ONE action and is a URL this service
//! resolved for the caller to follow, so it has them filled in. Both ends read the same
//! stored row, so the text a listing publishes and the link resolved from it cannot drift
//! apart.
//!
//! Nothing here opens a connection or resolves a name: the template is a response string
//! and the result is one too.

use super::*;

/// The reference an action type's URL template names one of the action's configuration
/// properties with, as `CreateCustomActionTypeInput$configurationProperties` documents
/// it (`{Config:<property>}`).
const CONFIG_REFERENCE_PREFIX: &str = "{Config:";

/// The most characters a reported URL carries: `ActionState$entityUrl` targets `Url`,
/// `@length(min: 1, max: 2048)` (`smithy_query query="shape" shape="ActionState"`).
const MAX_URL: usize = 2_048;

/// The settings the action type `id` publishes for a read in `region`, with its console
/// substitution point resolved onto that Region's partition console ([`console_base`]), or
/// `None` when this account can reach no action type with that identity, or that action type
/// publishes none.
///
/// [`action_entity_url`] is the only caller, because only a link this service resolves for the
/// caller to follow has an authority at all — a template a listing publishes keeps the console
/// substitution point its own reader fills in.
///
/// A registration of the identity wins over the catalog the service provides itself,
/// exactly as the listing's own view of both does
/// ([`ComAmazonawsCodepipelineCodepipeline20150709State::action_type_catalog`]) \u2014 which
/// publishes the stored text where this resolves it, because it reports a template and this
/// reports ONE action's link \u2014 so one action type cannot publish two different sets of URLs.
pub fn action_type_settings(
    store: &ComAmazonawsCodepipelineCodepipeline20150709State,
    id: &ActionTypeId,
    region: &str,
) -> Option<ActionTypeSettings> {
    let settings = match store.registered_action_type(&ActionTypeKey::from_id(id)) {
        Some(record) => record.settings.clone(),
        None => built_in_action_type(id)?.record().settings,
    }?;
    Some(resolve_settings_placeholders(&settings, region))
}

/// The `ActionState$entityUrl` of the declared action `action`, or `None` when its action
/// type publishes no `entityUrlTemplate` or the template names a configuration property
/// the action does not configure.
///
/// `execution` is the execution whose run of the action is being reported, when one has
/// run it: its variables are what the action's configuration placeholders resolve to
/// ([`execution::resolved_configuration`]), so the link names the resource the action
/// really acted on rather than the unresolved `#{namespace.key}` text.
///
/// `region` is the Region the state is being read for: it is what the template's own Region
/// point carries, and whose partition console the link opens on ([`console_base`], see the
/// module note).
pub fn action_entity_url(
    store: &ComAmazonawsCodepipelineCodepipeline20150709State,
    action: &ActionDeclaration,
    execution: Option<&PipelineExecutionRecord>,
    region: &str,
) -> Option<String> {
    let template =
        action_type_settings(store, &action.action_type_id, region)?.entity_url_template?;
    let variables = execution
        .map(PipelineExecutionRecord::resolution_variables)
        .unwrap_or_default();
    let configuration = execution::resolved_configuration(action, &variables);
    resolve_url_template(&template, &configuration)
}

/// `template` with the two placeholders the catalog table writes for the console a deep
/// link opens in and the Region that console is read in
/// ([`super::CATALOG_CONSOLE_PLACEHOLDER`], [`super::CATALOG_REGION_PLACEHOLDER`])
/// resolved for this read.
///
/// This is what a reader of ONE action's state does to the template its action type
/// publishes: the console placeholder resolves to the management console of `region`'s own
/// partition ([`console_base`]) and the Region placeholder to `region` itself. The per-action
/// substitution points (`{Config:<property>}`, `{RevisionId}`, `{ExternalExecutionId}`) are
/// left to [`resolve_url_template`], which fills them from the action being reported. A
/// template naming neither placeholder — a partner's own page, or one a caller registered —
/// resolves to itself, host and all.
///
/// A LISTING of the action types resolves none of this: it publishes the template
/// ([`ComAmazonawsCodepipelineCodepipeline20150709State::action_type_catalog`]).
///
/// `region` is a Region label (`super::request_region` admits nothing else) and the console
/// base is one of the stated hosts, so no address this process is served at and no other text
/// a request chose is written into the result.
#[must_use]
pub fn resolve_catalog_placeholders(template: &str, region: &str) -> String {
    template
        .replace(super::CATALOG_CONSOLE_PLACEHOLDER, &console_base(region))
        .replace(super::CATALOG_REGION_PLACEHOLDER, region)
}

/// The AWS management console host of each partition whose Region codes carry a label prefix
/// of their own.
///
/// Source: the console host each partition is administered through — the China Regions
/// (`cn-`) through `console.amazonaws.cn` and the GovCloud Regions (`us-gov-`) through
/// `console.amazonaws-us-gov.com`. Every prefix ends in a hyphen, so no entry can swallow a
/// longer Region prefix and the order of the entries carries no meaning.
const PARTITION_CONSOLE_HOSTS: [(&str, &str); 2] = [
    ("cn-", "console.amazonaws.cn"),
    ("us-gov-", "console.amazonaws-us-gov.com"),
];

/// The console host of the commercial partition, which every Region code naming no other
/// partition belongs to.
const COMMERCIAL_CONSOLE_HOST: &str = "console.aws.amazon.com";

/// The base a deep link into the AWS management console of `region`'s partition opens on:
/// HTTPS, that partition's console host ([`PARTITION_CONSOLE_HOSTS`]) and no trailing slash,
/// so the path, query and fragment a template carries follow it unchanged.
///
/// Matching is case-insensitive, as a Region name read off a credential scope is. The console
/// is served over HTTPS and nothing else, so the scheme is fixed here rather than taken from
/// the request.
#[must_use]
pub fn console_base(region: &str) -> String {
    let folded = region.to_ascii_lowercase();
    let host = PARTITION_CONSOLE_HOSTS
        .iter()
        .find(|(prefix, _)| folded.starts_with(prefix))
        .map_or(COMMERCIAL_CONSOLE_HOST, |(_, host)| *host);
    format!("https://{host}")
}

/// `settings` with every member's console and Region substitution points resolved for a read
/// in `region` ([`resolve_catalog_placeholders`]), member by member: the four members are four
/// links into the same read, so one of them cannot be resolved without the others.
///
/// This serves the reader of ONE action ([`action_type_settings`]); a listing of the action
/// types publishes the stored members instead.
#[must_use]
pub fn resolve_settings_placeholders(
    settings: &ActionTypeSettings,
    region: &str,
) -> ActionTypeSettings {
    let resolved = |template: &Option<String>| {
        template
            .as_deref()
            .map(|template| resolve_catalog_placeholders(template, region))
    };
    ActionTypeSettings {
        third_party_configuration_url: resolved(&settings.third_party_configuration_url),
        entity_url_template: resolved(&settings.entity_url_template),
        execution_url_template: resolved(&settings.execution_url_template),
        revision_url_template: resolved(&settings.revision_url_template),
    }
}

/// `template` with every `{Config:<property>}` reference replaced by `configuration`'s
/// value for that property.
///
/// `None` — the action reports no URL of this kind at all — when a reference names a
/// property the action does not configure (the link would carry template text where a
/// resource name belongs) or when the result would pass [`MAX_URL`], the length the
/// member carrying it is modelled for. A template with no reference in it resolves to
/// itself.
///
/// A replacement's own text is never re-scanned: a configuration value that itself looks
/// like a reference is substituted literally, so no chain of configuration values can
/// expand one template beyond the single pass this makes.
///
/// The walk is [`references::substitute_references`], the one scanner both reference forms
/// of this service are walked by, under the
/// [`Unresolved::NoResolution`](references::Unresolved::NoResolution) policy: a URL is
/// either the resource's or absent.
pub fn resolve_url_template(
    template: &str,
    configuration: &BTreeMap<String, String>,
) -> Option<String> {
    references::substitute_references(
        template,
        CONFIG_REFERENCE_PREFIX,
        MAX_URL,
        references::Unresolved::NoResolution,
        &references::value_in(configuration),
    )
}
