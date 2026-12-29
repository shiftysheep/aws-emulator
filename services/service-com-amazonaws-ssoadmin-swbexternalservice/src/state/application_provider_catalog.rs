// SPDX-License-Identifier: CC0-1.0

//! The application-provider CATALOG IAM Identity Center publishes: its entries, the
//! access scopes they publish and the projection both provider reads report them through.
//!
//! Split out of `crate::state` so one concern lives in one file; every name here is
//! re-exported from `crate::state`, which is the path handlers and tests use.

use super::*;

/// One of the application providers IAM Identity Center publishes ITSELF.
///
/// An application provider is not a caller-created resource: the model's
/// `ApplicationProviderArn` pattern pins the owner segment to `aws`
/// (`^arn:aws(-[a-z]{1,5}){0,3}:sso::aws:applicationProvider/[a-zA-Z0-9-/]+$`), so every
/// provider belongs to AWS and no operation of this service creates or deletes one.
/// They are therefore a FIXED catalog ([`BUILT_IN_APPLICATION_PROVIDERS`]) rather than a
/// store: `DescribeApplicationProvider` reports an entry of it and refuses every other
/// ARN, and `ListApplicationProviders` enumerates the same entries, through
/// [`BuiltInApplicationProvider::to_shape`], so the two agree member for member.
#[derive(Debug, Clone, Copy)]
pub struct BuiltInApplicationProvider {
    /// Everything after `applicationProvider/` in the provider's ARN: the service slug of
    /// an AWS managed provider (`glue`), or `catalog/<Name>` for one of the pre-integrated
    /// applications of the IAM Identity Center application catalog. The model's
    /// `ApplicationProviderArn` pattern admits `/` inside the id
    /// (`applicationProvider/[a-zA-Z0-9-/]+`), which is what makes the `catalog/` form an
    /// id and not a second path segment.
    pub id: &'static str,
    /// `ApplicationProvider$FederationProtocol` — "The protocol that the application
    /// provider uses to perform federation", one of the model's `FederationProtocol`
    /// enum values `SAML | OAUTH`.
    pub federation_protocol: &'static str,
    /// Whether the applications under this provider are managed by the CUSTOMER — set up
    /// through this API — rather than by Amazon Web Services on the customer's behalf.
    ///
    /// True for the custom application provider alone: an application of an AWS managed
    /// provider is created by the Amazon Web Services service that owns it, and a
    /// pre-integrated catalog application is set up in the console. This is what
    /// [`BuiltInApplicationProvider::accepts_customer_managed_application`] reads, and it
    /// is NOT reported on the wire — no member of the modelled `ApplicationProvider`
    /// carries it.
    pub customer_managed: bool,
    /// `DisplayData$DisplayName` — "The name of the application provider that appears in
    /// the portal" (`Name`, 1..100).
    pub display_name: &'static str,
    /// The access scopes `ApplicationProvider$ResourceServerConfig` reports for this
    /// provider — empty for a provider that exposes no resource server, which is then
    /// reported with no `ResourceServerConfig` at all rather than an empty one.
    pub scopes: &'static [BuiltInAccessScope],
    /// The ASSET ID the RECORDED catalog publishes this entry's portal icon under, for an
    /// entry it names one for, and `None` for an entry it does not.
    ///
    /// Per-entry published data: the asset id belongs to the catalog entry, not to the
    /// provider's id or display name. Every entry of the catalog publishes an icon
    /// ([`Self::icon_asset_id`]), so an entry no recorded address names is published under the
    /// asset id derived from its own id ([`derived_icon_asset_id`]), addressed in the same form
    /// every other entry's asset is addressed in ([`published_icon_url`]).
    pub recorded_icon_asset_id: Option<&'static str>,
}

/// One IAM Identity Center access scope of a provider's resource server, as
/// `ResourceServerConfig$Scopes` reports it: the scope NAME is the map key and the two
/// `ResourceServerScopeDetails` members (both 1..128) its value.
#[derive(Debug, Clone, Copy)]
pub struct BuiltInAccessScope {
    /// The map key: `<service>:<scope>`, the form IAM Identity Center publishes an access
    /// scope under (the recorded catalog carries `glue:read_write` on the Glue provider).
    pub name: &'static str,
    /// The Amazon Web Services service an identity is propagated INTO through this scope,
    /// as the consent text of the scope names it — the one variable part of that text
    /// ([`Self::detailed_title`], [`Self::long_description`]).
    pub service: &'static str,
    /// The consent text IAM Identity Center publishes for THIS scope —
    /// `(DetailedTitle, LongDescription)` — where this catalog records it, and `None` for a
    /// scope it does not.
    ///
    /// Per-scope published data: a scope's consent text is what the service shows a user
    /// consenting to it, so it belongs to the scope record and cannot be read off the scope
    /// name. A scope this catalog records none for is a trusted identity propagation
    /// consent, stated by the one sentence pair every such scope is stated by
    /// ([`SCOPE_TITLE_PREFIX`], [`SCOPE_DESCRIPTION_PREFIX`]).
    pub published_consent_text: Option<(&'static str, &'static str)>,
}

/// The fixed text of a propagation scope's `ResourceServerScopeDetails$DetailedTitle` —
/// "The title of an access scope for a resource server" — which names the service the
/// scope propagates an identity into.
///
/// SOURCE: recorded behavior — the catalog's Glue provider publishes `glue:read_write`
/// with the title `Permission to propagate trusted user-identity to Glue`. An access scope
/// of an Amazon Web Services managed provider IS a trusted identity propagation consent,
/// so the same sentence states every one of them and only the service it names differs.
const SCOPE_TITLE_PREFIX: &str = "Permission to propagate trusted user-identity to";

/// The fixed text of a propagation scope's `ResourceServerScopeDetails$LongDescription` —
/// "The description of an access scope for a resource server" — the companion sentence of
/// [`SCOPE_TITLE_PREFIX`], recorded on the same scope as `Enable trusted-identity
/// propagation support in Glue`.
const SCOPE_DESCRIPTION_PREFIX: &str = "Enable trusted-identity propagation support in";

impl BuiltInAccessScope {
    /// This scope's `DetailedTitle`: the title this catalog records for the scope
    /// ([`Self::published_consent_text`]), and otherwise [`SCOPE_TITLE_PREFIX`] followed by
    /// the service the scope propagates an identity into. Truncated on a character boundary
    /// to the modelled `Description` ceiling of 128, which is the bound both members carry.
    pub fn detailed_title(&self) -> String {
        match self.published_consent_text {
            Some((detailed_title, _)) => truncate_chars(detailed_title, 128),
            None => truncate_chars(&format!("{SCOPE_TITLE_PREFIX} {}", self.service), 128),
        }
    }

    /// This scope's `LongDescription`: the description this catalog records for the scope,
    /// and otherwise [`SCOPE_DESCRIPTION_PREFIX`] followed by the same service, bounded as
    /// [`Self::detailed_title`] is.
    pub fn long_description(&self) -> String {
        match self.published_consent_text {
            Some((_, long_description)) => truncate_chars(long_description, 128),
            None => truncate_chars(&format!("{SCOPE_DESCRIPTION_PREFIX} {}", self.service), 128),
        }
    }

    /// This scope as the modeled `ResourceServerScopeDetails` shape.
    pub fn to_shape(&self) -> ResourceServerScopeDetails {
        ResourceServerScopeDetails {
            detailed_title: Some(self.detailed_title()),
            long_description: Some(self.long_description()),
        }
    }
}

/// The portal description of an application provider: its display name followed by this
/// word.
///
/// SOURCE: recorded behavior — a provider's `DisplayData$Description` is its
/// `DisplayName` as an application, for EVERY provider of the catalog and not only the
/// pre-integrated ones: the entry whose display name is `Statuspage` carries
/// `Statuspage Application`, and the custom provider's own description is its display
/// name followed by the same word. The description is therefore composed from the
/// display name ([`BuiltInApplicationProvider::description`]) rather than carried per
/// entry.
const PROVIDER_DESCRIPTION_SUFFIX: &str = "Application";

/// `FederationProtocol::SAML`, the protocol of a pre-integrated catalog application: the
/// IAM Identity Center application catalog is a catalog of SAML 2.0 applications.
pub const FEDERATION_SAML: &str = "SAML";

/// `FederationProtocol::OAUTH`, the protocol of an AWS managed application provider that
/// receives a propagated identity (trusted identity propagation).
pub const FEDERATION_OAUTH: &str = "OAUTH";

impl BuiltInApplicationProvider {
    /// The ASSET this entry's portal icon is published under: the asset id the recorded
    /// catalog names for the entry ([`Self::recorded_icon_asset_id`]), and otherwise the one
    /// derived from the entry's own id ([`derived_icon_asset_id`]).
    ///
    /// Every entry of the published catalog publishes an icon — it is a catalog of
    /// applications a portal shows — so the asset is what differs between two entries, never
    /// whether there is one.
    pub fn icon_asset_id(&self) -> String {
        match self.recorded_icon_asset_id {
            Some(recorded) => recorded.to_string(),
            None => derived_icon_asset_id(self.id),
        }
    }

    /// This provider's `DisplayData$IconUrl`: the address the published catalog addresses the
    /// icon of the entry's own asset at ([`Self::icon_asset_id`], [`published_icon_url`]) — a
    /// static asset reference a portal fetches next, caches and compares between reads, so it
    /// is catalog data, the same text for every reader and on every read, rather than an
    /// address of whichever endpoint a read arrived on.
    pub fn icon_url(&self) -> String {
        published_icon_url(&self.icon_asset_id())
    }

    /// This provider's `DisplayData`: the display name from the record, the description
    /// composed from it, and the address the catalog publishes the entry's own portal icon at.
    pub fn display_data(&self) -> DisplayData {
        DisplayData {
            display_name: Some(self.display_name.to_string()),
            icon_url: Some(self.icon_url()),
            description: Some(self.description()),
        }
    }

    /// This provider's `DisplayData$Description`: its display name as an application
    /// ([`PROVIDER_DESCRIPTION_SUFFIX`]) — the one rule every entry of the catalog
    /// follows, whichever of the two id forms it carries. Truncated on a character
    /// boundary to the modelled `Description` ceiling of 128, so no display name the
    /// modelled `Name` (1..100) admits can put an over-long value on the wire.
    pub fn description(&self) -> String {
        let description = format!("{} {PROVIDER_DESCRIPTION_SUFFIX}", self.display_name);
        truncate_chars(&description, 128)
    }

    /// This provider's `ResourceServerConfig`, or `None` when it exposes no resource
    /// server: an empty `Scopes` map would claim a resource server with no scopes, which
    /// is a different statement from having none.
    pub fn resource_server_config(&self) -> Option<ResourceServerConfig> {
        if self.scopes.is_empty() {
            return None;
        }
        Some(ResourceServerConfig {
            scopes: Some(
                self.scopes
                    .iter()
                    .map(|scope| (scope.name.to_string(), scope.to_shape()))
                    .collect(),
            ),
        })
    }

    /// This provider's ARN in the `aws` partition.
    ///
    /// `arn:aws:sso::aws:applicationProvider/<id>` — the provider ARN carries no region
    /// and the literal `aws` where a resource of the caller's would carry an account, so
    /// it is not built through `engine::emulator_arn`. The same provider exists in every
    /// partition the pattern admits (which is why
    /// [`built_in_application_provider`] matches on the id alone); an ENUMERATION has to
    /// report one ARN per entry, and it reports it in the partition the emulator serves.
    pub fn arn(&self) -> String {
        format!("arn:aws:sso::aws:applicationProvider/{}", self.id)
    }

    /// Whether an application can be CREATED under this provider through this service's
    /// API.
    ///
    /// `CreateApplication` makes an OAuth 2.0 customer managed application, so a provider
    /// backs one only when the customer manages the applications under it AND it federates
    /// over OAuth 2.0: an application whose provider federates over SAML 2.0 is set up in
    /// the console instead, and an application of an Amazon Web Services managed provider
    /// is created by the service that owns it on the customer's behalf. Every other
    /// operation of the provider surface is unaffected — a provider that backs no create
    /// is still described and enumerated like any other entry of the catalog.
    pub fn accepts_customer_managed_application(&self) -> bool {
        self.customer_managed && self.federation_protocol == FEDERATION_OAUTH
    }

    /// This provider as the modeled `ApplicationProvider` shape — the member-for-member
    /// projection `ListApplicationProviders` reports, holding exactly what
    /// `DescribeApplicationProvider` reports for the same entry, under this provider's ARN
    /// in the `aws` partition.
    pub fn to_shape(&self) -> ApplicationProvider {
        self.to_shape_under_arn(self.arn())
    }

    /// This provider as the modeled `ApplicationProvider` shape, reported under
    /// `application_provider_arn`.
    ///
    /// The same provider exists in every partition the ARN pattern admits
    /// ([`built_in_application_provider`] matches on the id alone), so a read that was
    /// ASKED about one partition reports the entry under the ARN it was asked about; an
    /// enumeration, which is asked about no ARN at all, reports [`Self::arn`].
    pub fn to_shape_under_arn(&self, application_provider_arn: String) -> ApplicationProvider {
        ApplicationProvider {
            application_provider_arn,
            federation_protocol: Some(self.federation_protocol.to_string()),
            display_data: Some(self.display_data()),
            resource_server_config: self.resource_server_config(),
        }
    }
}

/// `text`, cut to at most `max_chars` characters on a character boundary.
fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// One AWS MANAGED application provider: an Amazon Web Services application that receives
/// a propagated identity from IAM Identity Center, so it federates over OAuth 2.0 and
/// publishes — where it has one — its resource server's access scopes.
///
/// The applications under such a provider are created by the Amazon Web Services service
/// that owns it, not by the customer, so none of them is customer managed.
const fn aws_managed_provider(
    id: &'static str,
    display_name: &'static str,
    scopes: &'static [BuiltInAccessScope],
) -> BuiltInApplicationProvider {
    BuiltInApplicationProvider {
        id,
        federation_protocol: FEDERATION_OAUTH,
        customer_managed: false,
        display_name,
        scopes,
        recorded_icon_asset_id: None,
    }
}

/// The CUSTOM application provider: the one provider whose applications the CUSTOMER
/// creates and manages, over OAuth 2.0 — the provider `CreateApplication` mints an
/// application under ([`BuiltInApplicationProvider::accepts_customer_managed_application`]).
const fn customer_managed_provider(
    id: &'static str,
    display_name: &'static str,
    scopes: &'static [BuiltInAccessScope],
) -> BuiltInApplicationProvider {
    BuiltInApplicationProvider {
        id,
        federation_protocol: FEDERATION_OAUTH,
        customer_managed: true,
        display_name,
        scopes,
        recorded_icon_asset_id: None,
    }
}

/// One PRE-INTEGRATED application of the IAM Identity Center application catalog: a SAML
/// 2.0 application whose ARN id is `catalog/<Name>` and which exposes no resource server
/// of its own (the application is the relying party, not an API an identity propagates
/// into).
const fn catalog_application(
    id: &'static str,
    display_name: &'static str,
) -> BuiltInApplicationProvider {
    BuiltInApplicationProvider {
        id,
        federation_protocol: FEDERATION_SAML,
        // A pre-integrated application is set up in the console, not through this API.
        customer_managed: false,
        display_name,
        scopes: &[],
        recorded_icon_asset_id: None,
    }
}

/// `provider` with the asset id the RECORDED catalog publishes its portal icon under, for an
/// entry a recorded address names
/// ([`BuiltInApplicationProvider::recorded_icon_asset_id`]).
const fn recorded_icon(
    provider: BuiltInApplicationProvider,
    asset_id: &'static str,
) -> BuiltInApplicationProvider {
    BuiltInApplicationProvider {
        recorded_icon_asset_id: Some(asset_id),
        ..provider
    }
}

/// One trusted identity propagation access scope of an Amazon Web Services managed
/// provider: the scope name IAM Identity Center publishes it under, and the service it
/// propagates an identity into as its consent text names it
/// ([`BuiltInAccessScope::detailed_title`]).
const fn propagation_scope(name: &'static str, service: &'static str) -> BuiltInAccessScope {
    BuiltInAccessScope {
        name,
        service,
        published_consent_text: None,
    }
}

/// `scope` with the consent text IAM Identity Center publishes for it — its
/// `DetailedTitle` and its `LongDescription` — for a scope this catalog records that text
/// for ([`BuiltInAccessScope::published_consent_text`]), because the scope grants something
/// other than a trusted identity propagation and the propagation sentence does not state
/// it.
const fn published_consent_text(
    scope: BuiltInAccessScope,
    detailed_title: &'static str,
    long_description: &'static str,
) -> BuiltInAccessScope {
    BuiltInAccessScope {
        published_consent_text: Some((detailed_title, long_description)),
        ..scope
    }
}

/// The built-in application providers of IAM Identity Center.
///
/// SOURCE: the Smithy model carries no list of them — `ApplicationProviderArn` is only a
/// pattern (`smithy_query(query="shape",shape="ApplicationProviderArn")`) and
/// `ApplicationProvider` only the per-entry structure — so the catalog is written out
/// here, from the sets IAM Identity Center publishes:
///
/// * the CUSTOM provider ([`customer_managed_provider`]) — the one provider a customer
///   managed application is created under;
/// * the AWS MANAGED providers ([`aws_managed_provider`]) — the Amazon Web Services
///   applications that receive a propagated identity (trusted identity propagation),
///   whose id is the service slug its `arn:aws:sso::aws:applicationProvider/<slug>` ARN
///   carries, and whose published access scopes are reported as its resource server;
/// * the APPLICATION CATALOG ([`catalog_application`]) — the pre-integrated SAML 2.0
///   applications of the IAM Identity Center application catalog, whose id is
///   `catalog/<Name>` (recorded behavior: the recorded catalog holds entries such as
///   `catalog/Statuspage`, `catalog/DuoNetworkGateway` and `catalog/DruvaInSync`
///   alongside service providers such as `glue`).
///
/// The MEMBERSHIP and the ORDER are behavior, not model: AWS adds applications to its
/// catalog over time, so this is the catalog the emulator publishes rather than a list any
/// rule derives, and it is published in the order written here — a service-published
/// catalog's order is its own data, which is why no read of it sorts. The order written
/// here leads with the entries the recorded catalog publishes first
/// (`catalog/Statuspage`, `catalog/DuoNetworkGateway`, `catalog/DruvaInSync`, the Glue
/// provider, `catalog/AdobeConnect`, `catalog/CMNTY`, `catalog/Dmarcian`,
/// `catalog/Buildkite`, the Athena provider, `catalog/Jamf`, the `codewhisperer`
/// provider a portal displays as `Kiro`, `catalog/Accredible`, `catalog/AdobeSign`,
/// `catalog/Panorama9`, the `transfer-webapp` provider, `catalog/TargetProcess`, the
/// CUSTOM provider, the `appstudio` provider, `catalog/TalentLMS`,
/// `catalog/BMCRemedyforce` and `catalog/Honeycombio`), so the first page a client
/// sees is the
/// published one; the entries after them are the ones this emulator publishes, in the order
/// written here, which is not the published order of any larger catalog.
/// An entry's POSITION is published data like the rest of its record: a provider is written
/// where the published catalog publishes it, whichever of the groups below it belongs to —
/// which is why the custom provider is written among the entries above rather than beside the
/// other OAuth providers.
/// An entry's DISPLAY NAME is per-entry published data too — the label a portal shows,
/// written out as the catalog publishes it (`Athena`, `Kiro`) and never composed from the
/// entry's id — and so is the asset its icon is published under.
/// What IS a rule — every entry carries a `DisplayData` whose `Description` is its display
/// name as an application ([`BuiltInApplicationProvider::description`]) and whose `IconUrl`
/// is the icon of the entry's own asset, addressed for EVERY entry on the static asset host the
/// catalog publishes its icons on ([`BuiltInApplicationProvider::icon_url`]); an id of one
/// of the
/// two forms above; and a `ResourceServerConfig` exactly when it publishes access scopes,
/// each scope reported with the consent text the catalog records for it, or the trusted
/// identity propagation sentence naming the service it propagates an identity into
/// ([`BuiltInAccessScope::detailed_title`]) — holds for every entry here, and for any entry
/// added to it.
///
/// A provider exists in every partition the ARN pattern admits, so the lookup
/// ([`built_in_application_provider`]) matches on the id and not on the whole ARN.
pub const BUILT_IN_APPLICATION_PROVIDERS: &[BuiltInApplicationProvider] = &[
    // ---- The head of the published catalog --------------------------------------------
    // The entries the recorded catalog publishes first, in the order it publishes them.
    // SOURCE for the asset ids written out here: the published catalog publishes the
    // Statuspage entry's icon under `app-d77638588eff9057`, the Duo Network Gateway entry's
    // under `app-d26e3c96d66ddb5c`, the DruvaInSync entry's under `app-8a46821382494630`,
    // the Glue provider's under `app-f6f06139684c6ff5`, the Adobe Connect entry's under
    // `app-8169e7e8bc808e26`, the CMNTY entry's under `app-f30329fdb4bfce81`, the Dmarcian
    // entry's under `app-e033e0abe6cf11d2`, the Athena provider's under
    // `app-ef2b73498322a6ec`, the Jamf entry's under `app-6609afc77952eb2a`, the Kiro
    // provider's under `app-2c5d6d7f36b1cdfa`, the Accredible entry's under
    // `app-4ab34e9999a1985f`, the TargetProcess entry's under `app-bc7e47720a0ae23a` and the
    // custom provider's under
    // `app-efbe0dd582ec4f87`. An asset
    // id is per-entry data, so an entry whose published asset id is not written out here is
    // published under the asset derived from its own id
    // (`BuiltInApplicationProvider::icon_asset_id`).
    recorded_icon(
        catalog_application("catalog/Statuspage", "Statuspage"),
        "d77638588eff9057",
    ),
    recorded_icon(
        catalog_application("catalog/DuoNetworkGateway", "Duo Network Gateway"),
        "d26e3c96d66ddb5c",
    ),
    recorded_icon(
        catalog_application("catalog/DruvaInSync", "DruvaInSync"),
        "8a46821382494630",
    ),
    recorded_icon(
        aws_managed_provider(
            "glue",
            "AWS Glue",
            &[propagation_scope("glue:read_write", "Glue")],
        ),
        "f6f06139684c6ff5",
    ),
    recorded_icon(
        catalog_application("catalog/AdobeConnect", "Adobe Connect"),
        "8169e7e8bc808e26",
    ),
    recorded_icon(
        catalog_application("catalog/CMNTY", "CMNTY"),
        "f30329fdb4bfce81",
    ),
    recorded_icon(
        catalog_application("catalog/Dmarcian", "Dmarcian"),
        "e033e0abe6cf11d2",
    ),
    catalog_application("catalog/Buildkite", "Buildkite"),
    // The Athena provider is the next entry the recorded catalog publishes, and it publishes
    // the access scope of its WorkGroup resource server with the consent text written out
    // here — recorded behavior, which the propagation sentence does not state because the
    // scope grants a request on a WorkGroup rather than an identity propagation.
    //
    // Its DISPLAY NAME is the label the published catalog carries for the entry — `Athena`,
    // the name a portal shows it under — and not the full product name of the Amazon Web
    // Services service its id names: a display name is per-entry published data, written out
    // as the catalog publishes it rather than composed from the id under a product prefix.
    recorded_icon(
        aws_managed_provider(
            "athena",
            "Athena",
            &[published_consent_text(
                propagation_scope("athena:workgroup:read_write", "Athena"),
                "Details on make workgroup related request to Amazon Athena",
                "Read/Write action to the Amazon Athena WorkGroup",
            )],
        ),
        "ef2b73498322a6ec",
    ),
    // The two entries the recorded catalog publishes immediately after the Athena provider: a
    // pre-integrated application of the catalog, and an Amazon Web Services managed provider
    // whose published display name is the name of the product a portal shows rather than
    // anything its service slug spells — the same per-entry rule the Athena entry states.
    recorded_icon(
        catalog_application("catalog/Jamf", "Jamf"),
        "6609afc77952eb2a",
    ),
    recorded_icon(
        aws_managed_provider(
            "codewhisperer",
            "Kiro",
            // The access scopes the published catalog reports on this entry's resource server,
            // each with the consent text it publishes for that scope. Recorded behavior: a scope
            // of this provider is consent to one capability of the application rather than to a
            // trusted identity propagation, so the propagation sentence does not state it and the
            // published text is carried per scope.
            &[
                published_consent_text(
                    propagation_scope("codewhisperer:analysis", "Kiro"),
                    "Details on analysis",
                    "Enable security scans with suggestions to help remediate issues.",
                ),
                published_consent_text(
                    propagation_scope("codewhisperer:transformations", "Kiro"),
                    "Details on code transformations",
                    "Enable automated language upgrade tasks.",
                ),
                published_consent_text(
                    propagation_scope("codewhisperer:completions", "Kiro"),
                    "Details on completions",
                    "Enable inline code suggestions based on existing code and comments.",
                ),
                published_consent_text(
                    propagation_scope("codewhisperer:taskassist", "Kiro"),
                    "Details on feature development",
                    "Enable generation of plan and code to implement new functionality across \
                     the user's workspace.",
                ),
                published_consent_text(
                    propagation_scope("codewhisperer:conversations", "Kiro"),
                    "Details on conversations",
                    "Enable users to ask software development questions, request explanations \
                     for their code, etc. via chat.",
                ),
            ],
        ),
        "2c5d6d7f36b1cdfa",
    ),
    // The entry the recorded catalog publishes immediately after the Kiro provider: the first
    // pre-integrated application of the catalog's alphabetical tail, published under the asset id
    // written out here.
    recorded_icon(
        catalog_application("catalog/Accredible", "Accredible"),
        "4ab34e9999a1985f",
    ),
    // The three entries the recorded catalog publishes immediately after `catalog/Accredible`:
    // two more pre-integrated applications of the catalog, the first of them published under the
    // asset id written out here, and the Amazon Web Services managed provider of the Transfer
    // Family web app, whose display name is the label the published catalog carries for it.
    recorded_icon(
        catalog_application("catalog/AdobeSign", "Adobe Sign"),
        "f0f566e3d73bee15",
    ),
    catalog_application("catalog/Panorama9", "Panorama9"),
    aws_managed_provider("transfer-webapp", "AWS Transfer Family Web App", &[]),
    // The three entries the recorded catalog publishes immediately after the Transfer Family
    // web app provider: one more pre-integrated application of the catalog, published under the
    // asset id written out here, then the CUSTOM provider — the published catalog carries it at
    // this position, among the entries it publishes first, and not after the Amazon Web
    // Services managed providers — and then the App Studio provider, which the recorded page
    // reports by ARN alone, so its label is the one that product is published under and its
    // protocol the one every Amazon Web Services managed provider federates over.
    recorded_icon(
        catalog_application("catalog/TargetProcess", "TargetProcess"),
        "bc7e47720a0ae23a",
    ),
    recorded_icon(
        customer_managed_provider("custom", "SSO Custom Application Provider", &[]),
        "efbe0dd582ec4f87",
    ),
    aws_managed_provider("appstudio", "AWS App Studio", &[]),
    // The three entries the recorded catalog publishes immediately after the App Studio
    // provider: three more pre-integrated applications of the catalog, the first of them
    // published under the asset id written out here (`app-2ac36751420def3d`). Their display
    // names are the labels the published catalog carries for them, which is why one of them
    // keeps the dot its product name has while the ARN id it is published under does not (the
    // modelled `ApplicationProviderArn` admits `[a-zA-Z0-9-/]+` after `applicationProvider/`).
    recorded_icon(
        catalog_application("catalog/TalentLMS", "TalentLMS"),
        "2ac36751420def3d",
    ),
    catalog_application("catalog/BMCRemedyforce", "BMC Remedyforce"),
    catalog_application("catalog/Honeycombio", "Honeycomb.io"),
    // ---- AWS managed providers -------------------------------------------------------
    aws_managed_provider("emr", "Amazon EMR", &[]),
    aws_managed_provider("emr-serverless", "Amazon EMR Serverless", &[]),
    aws_managed_provider(
        "lakeformation",
        "AWS Lake Formation",
        &[propagation_scope("lakeformation:query", "Lake Formation")],
    ),
    aws_managed_provider("quicksight", "Amazon QuickSight", &[]),
    aws_managed_provider(
        "redshift",
        "Amazon Redshift",
        &[propagation_scope("redshift:connect", "Redshift")],
    ),
    aws_managed_provider(
        "s3",
        "Amazon S3",
        &[propagation_scope("s3:access_grants:read_write", "S3")],
    ),
    // ---- The application catalog -----------------------------------------------------
    // The pre-integrated SAML 2.0 applications of the IAM Identity Center application catalog,
    // in the alphabetical order the catalog lists them under, each published under the asset
    // derived from its own id because no recorded address names theirs.
    catalog_application("catalog/15Five", "15Five"),
    catalog_application("catalog/4me", "4me"),
    catalog_application("catalog/AbsorbLMS", "Absorb LMS"),
    catalog_application("catalog/Adobe", "Adobe"),
    catalog_application("catalog/Aha", "Aha!"),
    catalog_application("catalog/Airtable", "Airtable"),
    catalog_application("catalog/AlertOps", "AlertOps"),
    catalog_application("catalog/Amplitude", "Amplitude"),
    catalog_application("catalog/Anaplan", "Anaplan"),
    catalog_application("catalog/AppDynamics", "AppDynamics"),
    catalog_application("catalog/Appian", "Appian"),
    catalog_application("catalog/Aptible", "Aptible"),
    catalog_application("catalog/Asana", "Asana"),
    catalog_application("catalog/AtlassianCloud", "Atlassian Cloud"),
    catalog_application("catalog/Automox", "Automox"),
    catalog_application("catalog/BambooHR", "BambooHR"),
    catalog_application("catalog/Beekeeper", "Beekeeper"),
    catalog_application("catalog/BetterCloud", "BetterCloud"),
    catalog_application("catalog/BetterWorks", "BetterWorks"),
    catalog_application("catalog/Bitbucket", "Bitbucket"),
    catalog_application("catalog/BlueJeans", "BlueJeans"),
    catalog_application("catalog/Bonusly", "Bonusly"),
    catalog_application("catalog/Box", "Box"),
    catalog_application("catalog/Bugsnag", "Bugsnag"),
    catalog_application("catalog/Calendly", "Calendly"),
    catalog_application("catalog/Canva", "Canva"),
    catalog_application("catalog/Celoxis", "Celoxis"),
    catalog_application("catalog/CircleCI", "CircleCI"),
    catalog_application("catalog/CiscoWebex", "Cisco Webex"),
    catalog_application("catalog/CitrixShareFile", "Citrix ShareFile"),
    catalog_application("catalog/ClickUp", "ClickUp"),
    catalog_application("catalog/Cloudflare", "Cloudflare"),
    catalog_application("catalog/Code42", "Code42"),
    catalog_application("catalog/Confluence", "Confluence"),
    catalog_application("catalog/Convo", "Convo"),
    catalog_application("catalog/Coupa", "Coupa"),
    catalog_application("catalog/CultureAmp", "Culture Amp"),
    catalog_application("catalog/Darwinbox", "Darwinbox"),
    catalog_application("catalog/Databricks", "Databricks"),
    catalog_application("catalog/Datadog", "Datadog"),
    catalog_application("catalog/Deputy", "Deputy"),
    catalog_application("catalog/Dialpad", "Dialpad"),
    catalog_application("catalog/Docebo", "Docebo"),
    catalog_application("catalog/DocuSign", "DocuSign"),
    catalog_application("catalog/Domo", "Domo"),
    catalog_application("catalog/DropboxBusiness", "Dropbox Business"),
    catalog_application("catalog/DynamicSignal", "Dynamic Signal"),
    catalog_application("catalog/Egnyte", "Egnyte"),
    catalog_application("catalog/Envoy", "Envoy"),
    catalog_application("catalog/Expensify", "Expensify"),
    catalog_application("catalog/FederatedDirectory", "Federated Directory"),
    catalog_application("catalog/Figma", "Figma"),
    catalog_application("catalog/Freshdesk", "Freshdesk"),
    catalog_application("catalog/Freshservice", "Freshservice"),
    catalog_application("catalog/Front", "Front"),
    catalog_application("catalog/Fuze", "Fuze"),
    catalog_application("catalog/Gearset", "Gearset"),
    catalog_application("catalog/GitHub", "GitHub"),
    catalog_application("catalog/GitLab", "GitLab"),
    catalog_application("catalog/Gong", "Gong"),
    catalog_application("catalog/GoogleWorkspace", "Google Workspace"),
    catalog_application("catalog/Greenhouse", "Greenhouse"),
    catalog_application("catalog/Gusto", "Gusto"),
    catalog_application("catalog/Harness", "Harness"),
    catalog_application("catalog/HelpScout", "Help Scout"),
    catalog_application("catalog/Hootsuite", "Hootsuite"),
    catalog_application("catalog/HubSpot", "HubSpot"),
    catalog_application("catalog/Humanity", "Humanity"),
    catalog_application("catalog/Hyperproof", "Hyperproof"),
    catalog_application("catalog/Igloo", "Igloo"),
    catalog_application("catalog/Intercom", "Intercom"),
    catalog_application("catalog/JFrogArtifactory", "JFrog Artifactory"),
    catalog_application("catalog/JamfPro", "Jamf Pro"),
    catalog_application("catalog/JiraCloud", "Jira Cloud"),
    catalog_application("catalog/Jostle", "Jostle"),
    catalog_application("catalog/Kantata", "Kantata"),
    catalog_application("catalog/KeeperSecurity", "Keeper Security"),
    catalog_application("catalog/Kisi", "Kisi"),
    catalog_application("catalog/Klaviyo", "Klaviyo"),
    catalog_application("catalog/Kudos", "Kudos"),
    catalog_application("catalog/Lattice", "Lattice"),
    catalog_application("catalog/LaunchDarkly", "LaunchDarkly"),
    catalog_application("catalog/Leapsome", "Leapsome"),
    catalog_application("catalog/Lessonly", "Lessonly"),
    catalog_application("catalog/Lever", "Lever"),
    catalog_application("catalog/LogicMonitor", "LogicMonitor"),
    catalog_application("catalog/Looker", "Looker"),
    catalog_application("catalog/Lucid", "Lucid"),
    catalog_application("catalog/Mailchimp", "Mailchimp"),
    catalog_application("catalog/Marketo", "Marketo"),
    catalog_application("catalog/Microsoft365", "Microsoft 365"),
    catalog_application("catalog/Mimecast", "Mimecast"),
    catalog_application("catalog/Miro", "Miro"),
    catalog_application("catalog/Mixpanel", "Mixpanel"),
    catalog_application("catalog/Mode", "Mode"),
    catalog_application("catalog/MongoDBAtlas", "MongoDB Atlas"),
    catalog_application("catalog/NICEinContact", "NICE inContact"),
    catalog_application("catalog/Namely", "Namely"),
    catalog_application("catalog/Netskope", "Netskope"),
    catalog_application("catalog/NewRelic", "New Relic"),
    catalog_application("catalog/Notion", "Notion"),
    catalog_application("catalog/Nulab", "Nulab"),
    catalog_application("catalog/Officevibe", "Officevibe"),
    catalog_application("catalog/OneTrust", "OneTrust"),
    catalog_application("catalog/Opsgenie", "Opsgenie"),
    catalog_application("catalog/PagerDuty", "PagerDuty"),
    catalog_application("catalog/Pingboard", "Pingboard"),
    catalog_application("catalog/Pipedrive", "Pipedrive"),
    catalog_application("catalog/Pluralsight", "Pluralsight"),
    catalog_application("catalog/Postman", "Postman"),
    catalog_application("catalog/PractiTest", "PractiTest"),
    catalog_application("catalog/Proxyclick", "Proxyclick"),
    catalog_application("catalog/Qualtrics", "Qualtrics"),
    catalog_application("catalog/Rallyware", "Rallyware"),
    catalog_application("catalog/Redbooth", "Redbooth"),
    catalog_application("catalog/Rippling", "Rippling"),
    catalog_application("catalog/Rollbar", "Rollbar"),
    catalog_application("catalog/SAPConcur", "SAP Concur"),
    catalog_application("catalog/Salesforce", "Salesforce"),
    catalog_application("catalog/Samsara", "Samsara"),
    catalog_application("catalog/ScreenSteps", "ScreenSteps"),
    catalog_application("catalog/Sentry", "Sentry"),
    catalog_application("catalog/ServiceNow", "ServiceNow"),
    catalog_application("catalog/Showpad", "Showpad"),
    catalog_application("catalog/Sisense", "Sisense"),
    catalog_application("catalog/Slack", "Slack"),
    catalog_application("catalog/Smartsheet", "Smartsheet"),
    catalog_application("catalog/Snowflake", "Snowflake"),
    catalog_application("catalog/Splunk", "Splunk"),
    catalog_application("catalog/SugarCRM", "SugarCRM"),
    catalog_application("catalog/SumoLogic", "Sumo Logic"),
    catalog_application("catalog/Tableau", "Tableau"),
    catalog_application("catalog/Talkdesk", "Talkdesk"),
    catalog_application("catalog/Tanium", "Tanium"),
    catalog_application("catalog/Teamwork", "Teamwork"),
    catalog_application("catalog/Templafy", "Templafy"),
    catalog_application("catalog/TerraformCloud", "Terraform Cloud"),
    catalog_application("catalog/Thinkific", "Thinkific"),
    catalog_application("catalog/Tipalti", "Tipalti"),
    catalog_application("catalog/Torii", "Torii"),
    catalog_application("catalog/Trello", "Trello"),
    catalog_application("catalog/Tulip", "Tulip"),
    catalog_application("catalog/Twilio", "Twilio"),
    catalog_application("catalog/Udemy", "Udemy"),
    catalog_application("catalog/UserTesting", "UserTesting"),
    catalog_application("catalog/Vanta", "Vanta"),
    catalog_application("catalog/Velpic", "Velpic"),
    catalog_application("catalog/Vonage", "Vonage"),
    catalog_application("catalog/Webflow", "Webflow"),
    catalog_application("catalog/Workable", "Workable"),
    catalog_application("catalog/Workday", "Workday"),
    catalog_application("catalog/WorkplaceByFacebook", "Workplace by Facebook"),
    catalog_application("catalog/Wrike", "Wrike"),
    catalog_application("catalog/Xero", "Xero"),
    catalog_application("catalog/Zendesk", "Zendesk"),
    catalog_application("catalog/Zenefits", "Zenefits"),
    catalog_application("catalog/Zoho", "Zoho"),
    catalog_application("catalog/Zoom", "Zoom"),
    catalog_application("catalog/Zscaler", "Zscaler"),
    catalog_application("catalog/Zuora", "Zuora"),
];

/// The provider id an `ApplicationProviderArn` names, or `None` when the ARN is not an
/// application-provider ARN at all.
///
/// Everything before `:sso::aws:applicationProvider/` is the `arn:<partition>` prefix,
/// which the model's pattern already constrained, so only the id has to be read out.
pub fn application_provider_id(application_provider_arn: &str) -> Option<&str> {
    let (prefix, id) = application_provider_arn.split_once(":sso::aws:applicationProvider/")?;
    prefix.starts_with("arn:").then_some(id)
}

/// The built-in provider `application_provider_arn` names, or `None` for any other
/// syntactically valid ARN — which `DescribeApplicationProvider` answers with the
/// modelled `ResourceNotFoundException`.
pub fn built_in_application_provider(
    application_provider_arn: &str,
) -> Option<&'static BuiltInApplicationProvider> {
    let id = application_provider_id(application_provider_arn)?;
    BUILT_IN_APPLICATION_PROVIDERS
        .iter()
        .find(|provider| provider.id == id)
}
