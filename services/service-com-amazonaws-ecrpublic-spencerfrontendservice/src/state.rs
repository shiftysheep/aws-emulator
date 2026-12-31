// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-ecrpublic-spencerfrontendservice service.
//!
//! This module owns the public registry the handlers in `src/ops/` share — its
//! repositories, the images pushed into them, the in-flight layer uploads
//! `InitiateLayerUpload` opens and the one catalog display name the registry itself
//! carries — plus the few pieces of behaviour
//! that no single operation file can own on its own:
//!
//! * the ARN every repository carries ([`StoredRepository`] is built once, by
//!   `CreateRepository`, and read back verbatim by every reporting operation) and the
//!   registry / repository URIs this registry publishes, which are composed per answer on the
//!   universal prefix of the gallery this emulator serves ([`registry_address`]);
//! * the repository policy document ([`StoredRepository::policy_text`]) that
//!   `SetRepositoryPolicy` writes in the one rendering this service reports a policy in
//!   ([`canonical_policy_document`]) and `GetRepositoryPolicy` / `DeleteRepositoryPolicy`
//!   read back;
//! * the `sha256:` manifest digest ([`manifest_digest`]) that `PutImage` keys an image
//!   by and `DescribeImages` / `BatchDeleteImage` resolve against, and the JSON-document
//!   check ([`json_document`]) every member the model documents as JSON passes before it
//!   is stored;
//! * what a manifest references ([`manifest_content`]), which is what an image's
//!   reported size is computed over ([`StoredRepository::refresh_image_sizes`]);
//! * the opaque pagination token ([`encode_page_token`] / [`decode_page_token`]) that
//!   `DescribeRepositories`, `DescribeImages` and `DescribeImageTags` must agree on.
//!
//! Every collection is a `BTreeMap`/`BTreeSet`, so each listing walks one stable,
//! key-ordered sequence and a pagination token naming the last key of a page resumes
//! exactly after it. The one listing whose order is not its map's key is the registry's
//! repositories: `DescribeRepositories` walks them in the order they were CREATED
//! ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::repositories_in_creation_order`]),
//! keyed for paging by that same sequence ([`listing_order_key`]).

/// Who a request speaks for, and whether IAM lets it do what it asks — the gate every
/// operation of this service consults before it reads or writes anything.
pub mod authorization;

/// The repository logo as a hosted asset: the payload a catalog write uploads, the URL
/// minted for it and the route that serves those bytes back.
pub mod logo_asset;

/// The address this emulator serves the published logo assets at, and the socket that
/// answers there.
pub mod logo_socket;

/// The repository policy document in the form this service reports it.
pub mod policy_document;

/// The image TAG this registry admits, and how it states one it does not.
pub mod image_tag;

/// The `docker login` credentials this registry has issued, and the bearer tokens its token
/// endpoint has minted against them.
pub mod gallery_credentials;

/// The gallery's OCI Distribution v2 data plane: what a `docker pull` of a public repository
/// asks for, answered from this registry's own stored state.
pub mod gallery_plane;

/// The address this gallery's registry API is published at, and the socket that answers there.
pub mod gallery_socket;

/// The image DIGEST this registry admits, and how it states one it does not.
pub mod image_digest;

/// The PULL a container runtime makes against this gallery: which repository and image a
/// reference names, and whether this registry holds it.
pub mod gallery_pull;

/// The address this registry is reached at, and the registry and repository URIs it
/// publishes on that address.
pub mod registry_address;

/// The repositories the gallery AWS serves publishes itself, and which releases of each this
/// emulator holds — the registries beside this account's that a pull can be decided against.
pub mod published_images;

/// What a COMPLETED layer costs this process, and the ceilings on the bytes it retains.
pub mod layer_storage;

pub use layer_storage::{
    layer_storage_ceiling_reached, LayerStorageCeiling, MAX_LAYER_BYTES_PER_REPOSITORY,
    MAX_STORED_LAYER_BYTES,
};

pub use logo_asset::{logo_asset_route, logo_url, StoredLogo};
pub use logo_socket::{ensure_logo_asset_base, LogoAssetSocket};
pub use gallery_socket::{published_gallery_authority, GallerySocket};
pub use policy_document::canonical_policy_document;

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::ops::types::{
    AssociatedRepository, ImageDetail, ImageIdentifier, ImageTagDetail, PremiumRepository,
    ReferencedImageDetail, RegistryCatalogData, Repository, RepositoryCatalogData,
    RepositoryCatalogDataInput, Tag, UnsupportedCommandException,
};

/// The `ecr-public` ARN namespace, as the Smithy model's `awsService` trait declares it
/// (`OPERATIONS.md`, "Wire protocol": ARN namespace `ecr-public`).
pub const ARN_NAMESPACE: &str = "ecr-public";

/// The Regions an `api.ecr-public` endpoint is published in — every Region whose own DNS
/// name resolves to a regional front door of this API, the first of them its primary one
/// ([`API_REGION`]).
///
/// `UnsupportedCommandException` ("The action isn't supported in this Region", client,
/// HTTP 400) is a SERVICE-level error in this model: it is bound to every one of the 23
/// operations rather than declared per operation (`smithy_query(query="digest")` reports
/// it under `common_errors`), and `endpointResolution` is an endpoint rule set that
/// templates a host per Region (`endpointPrefix` `api.ecr-public`) — so the model says any
/// ECR Public call CAN be refused for the Region it was signed for, and says nothing about
/// WHICH Region performs which action. AWS's service-endpoint reference lists exactly these
/// two for `api.ecr-public`.
///
/// WHERE THIS API PERFORMS ITS ACTIONS is this list: a caller signed for a Region that
/// publishes no front door of this API never reached ECR Public there at all, and is refused
/// every action for it, while a caller signed for either published Region is served the
/// actions performed at that front door ([`serves_region`]). The account-global control
/// action is narrower again ([`REGION_SCOPED_OPERATIONS`]).
pub const ENDPOINT_REGIONS: &[&str] = &["us-east-1", "us-west-2"];

/// The PRIMARY Region of this API's surface (the first of [`ENDPOINT_REGIONS`]): the one
/// Region the account-global control actions of this API are performed in
/// ([`REGION_SCOPED_OPERATIONS`]), and the Region a Region refusal directs a caller to.
pub const API_REGION: &str = ENDPOINT_REGIONS[0];

/// The actions AWS performs ONLY in [`API_REGION`], so even the other front door this API
/// publishes refuses them: the account-global registry-catalog write, which rebrands the
/// account's single public registry for the whole gallery rather than acting on anything
/// regional, and the legs of an image PUSH.
///
/// Which actions belong here is recorded behaviour: the model binds
/// `UnsupportedCommandException` to every operation alike and says nothing about WHICH
/// Region performs which action, and this API's other actions — the repository lifecycle,
/// the policy and catalog legs, the authorization token, the reads — are answered at either
/// front door this API publishes ([`ENDPOINT_REGIONS`]). An action is admitted here on a
/// Region refusal of IT or of another LEG OF THE SAME ACTION, and on nothing else: the legs
/// of one push are performed where the push is, so the observed refusal of one of them is a
/// fact about the push rather than about that one call. Nothing is admitted by analogy with
/// a neighbouring action, and an action that is not a leg of one already here needs its own
/// recorded refusal.
///
/// The LEGS OF ONE PUSH are `InitiateLayerUpload`, which opens an
/// upload, `UploadLayerPart`, which appends to that same upload, `CompleteLayerUpload`,
/// which closes it, and `PutImage`, which publishes the manifest that refers to the layers
/// those three uploaded — four steps of one operation on one repository, so a front door
/// that does not perform the append performs none of them, and a caller served the open
/// would otherwise be told halfway through that the append is not performed where the upload
/// was opened. The recorded refusal is `UploadLayerPart`'s at the non-primary front door.
/// The layer availability REPORT a client consults before it pushes is not one of those legs:
/// it uploads nothing and changes nothing, and is answered wherever the reads are.
pub const REGION_SCOPED_OPERATIONS: &[&str] = &[
    "PutRegistryCatalogData",
    "InitiateLayerUpload",
    "UploadLayerPart",
    "CompleteLayerUpload",
    "PutImage",
];

/// Whether `operation` is one of the actions performed only in [`API_REGION`]
/// ([`REGION_SCOPED_OPERATIONS`]), so even a caller that reached this API at its other
/// published front door is refused it.
pub fn performed_only_in_the_api_region(operation: &str) -> bool {
    REGION_SCOPED_OPERATIONS
        .iter()
        .any(|scoped| scoped.eq_ignore_ascii_case(operation))
}

/// Whether this API performs actions at all for a caller whose credential scope names
/// `region`: it does exactly where it publishes a front door ([`ENDPOINT_REGIONS`]).
///
/// A Region name is case-insensitive, so the comparison is too.
pub fn serves_region(region: &str) -> bool {
    ENDPOINT_REGIONS
        .iter()
        .any(|published| published.eq_ignore_ascii_case(region))
}

/// Whether a call of `operation` by a caller whose credential scope names `region` is
/// performed: this API performs its actions where it publishes a front door
/// ([`serves_region`]), and its account-global control action at the primary one alone
/// ([`performed_only_in_the_api_region`]).
pub fn performs_in_region(region: &str, operation: &str) -> bool {
    serves_region(region)
        && (!performed_only_in_the_api_region(operation)
            || region.eq_ignore_ascii_case(API_REGION))
}

/// The `UnsupportedCommandException` a call of `operation` naming `region` is refused with,
/// or `None` when that Region performs it ([`performs_in_region`]).
///
/// The message is a deterministic function of the request and of the service: the operation
/// the caller named, then the Region such a caller is directed to ([`API_REGION`]).
pub fn unsupported_for_region(
    region: &str,
    operation: &str,
) -> Option<UnsupportedCommandException> {
    if performs_in_region(region, operation) {
        return None;
    }
    Some(UnsupportedCommandException {
        message: Some(format!(
            "{operation} command is only supported in {API_REGION}."
        )),
    })
}

/// The `UnsupportedCommandException` an ECR Public call signed for a Region that does not
/// perform it is refused with, or `None` when it is served ([`unsupported_for_region`]).
///
/// This is the gate every operation of this service is served behind, consulted by the one
/// Region admission in front of the dispatch (`crate::service`'s `region_gate`) rather than
/// by a handler: an action the caller's Region does not perform is refused before its input
/// is validated against the model and before any handler reads or writes registry,
/// repository, image or upload state — what this registry holds decides nothing about such a
/// call, and a refused one reveals nothing about it.
///
/// The Region a request carries is the one in its SigV4 credential scope, parsed by
/// `emulator_server::sigv4_credential_scope` (the single source of SigV4-scope parsing). A
/// request that carries no well-formed SigV4 `Authorization` names no Region at all, so
/// there is nothing to refuse it for and it is served.
pub fn unsupported_in_region(
    parts: &::http::request::Parts,
    operation: &str,
) -> Option<UnsupportedCommandException> {
    let region = ::emulator_server::sigv4_credential_scope(&parts.headers)?.region;
    unsupported_for_region(&region, operation)
}

/// The host AWS serves the public gallery at — the fixed labels every public-registry
/// authority AWS publishes leads with ([`registry_address::GALLERY_HOST_LABELS`]) over AWS's
/// own zone ([`registry_address::AWS_GALLERY_ZONE`]), which is what a container reference a
/// client WRITES BY HAND names this gallery by and how such a reference is read as addressing
/// this registry ([`gallery_pull::parse_gallery_reference`]).
///
/// It is NOT the authority this service publishes: a client that dialled a host AWS serves
/// would leave the emulated environment, so every URI this registry hands out carries the same
/// universal prefix over a domain of THIS EMULATOR'S own instead
/// ([`registry_address::published_gallery_authority`]) — while a reference composed on AWS's own
/// spelling is still read as naming this gallery.
pub const GALLERY_HOST: &str = "public.ecr.aws";

/// The registry alias ECR Public assigns the public registry of the account `registry_id`.
///
/// `RegistryAlias$defaultRegistryAlias` documents that "when the first public repository
/// is created, your public registry is assigned a default registry alias", and the alias is
/// "displayed in both the repository URL and the image URI used in the docker pull commands"
/// (`RegistryAlias$primaryRegistryAlias`): an OPAQUE identifier the service mints for the
/// account, eight characters long alternating a lowercase letter and a digit, which satisfies
/// `RegistryAliasName`'s modelled `^[a-z][a-z0-9]+(?:[._-][a-z0-9]+)*$` and its 2..50 length
/// (`smithy_query(query="shape", shape="RegistryAliasName")`).
///
/// One is minted here the same way, from the OWNING ACCOUNT alone: the alias belongs to the
/// registry rather than to any call, so every read of it reports the same value and a
/// `repositoryUri` a client composed a container reference on keeps resolving, while two
/// accounts are named apart as they are on AWS. Nothing about the alias is read back out of
/// it: which registry a request names is decided against the stored alias
/// ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::is_this_registry`]).
#[must_use]
pub fn default_registry_alias(registry_id: &str) -> String {
    /// The characters an even position of the alias carries.
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
    /// The characters an odd position carries.
    const DIGITS: &[u8] = b"0123456789";
    /// How many characters an alias AWS mints is long.
    const ALIAS_LENGTH: usize = 8;

    let digest = Sha256::digest(registry_id.as_bytes());
    (0..ALIAS_LENGTH)
        .map(|position| {
            let alphabet = if position % 2 == 0 { LETTERS } else { DIGITS };
            char::from(alphabet[usize::from(digest[position]) % alphabet.len()])
        })
        .collect()
}

/// The status every alias of this registry carries.
///
/// `RegistryAliasStatus` is modelled as an enum of `ACTIVE` / `PENDING` / `REJECTED`
/// (`REGISTRY_ALIAS_STATUS_VALUES` in `ops/types/shared_types.rs`), and `PENDING` /
/// `REJECTED` describe a *requested* custom alias: this service exposes no operation that
/// requests one, so the alias the registry was assigned is the only one it has and it is
/// usable — `ACTIVE`.
pub const REGISTRY_ALIAS_STATUS_ACTIVE: &str = "ACTIVE";

/// The registry tier a repository `CreateRepository` inserts sits in, and the tier a
/// request that selects none is served from.
///
/// `RepositoryType` is modelled as the two tiers a public registry hosts repositories in
/// ([`crate::ops::types::REPOSITORY_TYPE_VALUES`]), and the caller does not pick a
/// repository's tier when it creates one: `CreateRepository` carries no tier member and
/// makes a FREE repository, while a PREMIUM one is created by its own operation. So the
/// tier is a property of the repository rather than of the request or of any image pushed
/// to it, and every image of a repository reports the tier of the repository that holds it
/// ([`StoredRepository::image_detail`]).
///
/// It is also the default every request member that SELECTS a tier documents — "If you
/// don't specify a type, Amazon ECR uses `FREE`"
/// (`smithy_query(query="doc", shape="CompleteLayerUploadRequest", member="repositoryType")`)
/// — which is what [`selected_repository_type`] resolves.
///
/// Stated here rather than read off the value list, so the tier does not follow that
/// list's ordering; that it is one of the declared values is asserted by
/// `tests/all/repository_tier_selection.rs`.
pub const DEFAULT_REPOSITORY_TYPE: &str = "FREE";

/// The other tier a public registry hosts repositories in: the one that holds paid content
/// sold through Amazon Web Services Marketplace, created by `CreatePremiumRepository`
/// ([`crate::ops::types::REPOSITORY_TYPE_VALUES`]).
///
/// Stated here rather than read off the value list for the reason
/// [`DEFAULT_REPOSITORY_TYPE`] is, and asserted against that list by the suites that use
/// it.
pub const PREMIUM_REPOSITORY_TYPE: &str = "PREMIUM";

/// The `RepositoryState` a premium repository is CREATED in
/// ([`crate::ops::types::REPOSITORY_STATE_VALUES`]): "A premium repository in the `DRAFT`
/// state is only accessible to you" (`PremiumRepository$state`), which is the state
/// `CreatePremiumRepository` documents a new premium repository as starting in.
///
/// Stated here rather than read off the value list for the reason
/// [`DEFAULT_REPOSITORY_TYPE`] is; that it is one of the declared values is asserted by the
/// suites that use it.
pub const REPOSITORY_STATE_DRAFT: &str = "DRAFT";

/// The `RepositoryState` of a premium repository entitled buyers can pull from, "listed in
/// the Amazon ECR Public Gallery when at least one of its Amazon Web Services Marketplace
/// products is public".
pub const REPOSITORY_STATE_AVAILABLE: &str = "AVAILABLE";

/// The `RepositoryState` of a premium repository that "isn't listed in the Amazon ECR
/// Public Gallery", while "buyers with an active entitlement can still pull from it".
pub const REPOSITORY_STATE_HIDDEN: &str = "HIDDEN";

/// Whether a premium repository in `current` may be moved to `requested`.
///
/// `SetRepositoryStateRequest$state` states the whole rule: "A repository can move from
/// `DRAFT` to `AVAILABLE`, and between `AVAILABLE` and `HIDDEN`. It can't return to
/// `DRAFT`. Other changes fail with `InvalidParameterException`. If you specify the current
/// state, the request succeeds and nothing changes." So the reachable states form a one-way
/// walk out of the draft state and a two-way pair after it, and naming the state a
/// repository is already in is always admitted — it moves nothing.
///
/// Both arguments are declared `RepositoryState` values: the request member targets the
/// enum, so a value outside the modelled set is refused before a handler runs, and the
/// stored side is whatever a previous admitted call wrote.
#[must_use]
pub fn repository_state_transition_allowed(current: &str, requested: &str) -> bool {
    current == requested
        || matches!(
            (current, requested),
            (REPOSITORY_STATE_DRAFT, REPOSITORY_STATE_AVAILABLE)
                | (REPOSITORY_STATE_AVAILABLE, REPOSITORY_STATE_HIDDEN)
                | (REPOSITORY_STATE_HIDDEN, REPOSITORY_STATE_AVAILABLE)
        )
}

/// The `ImageStatus` of an image that is not scheduled for deletion
/// ([`crate::ops::types::IMAGE_STATUS_VALUES`]): "ACTIVE: The image isn't scheduled for
/// deletion."
pub const IMAGE_STATUS_ACTIVE: &str = "ACTIVE";

/// The `ImageStatus` of an image that is: "DEPRECATED: The image is scheduled for
/// deletion. Entitled buyers can still pull it until it's deleted."
pub const IMAGE_STATUS_DEPRECATED: &str = "DEPRECATED";

/// How long one day of a deprecation period is.
///
/// `SetImageStatus$deprecationPeriodDays` is "the number of days that Amazon ECR waits
/// before it deletes the deprecated image", and `scheduledDeletionAt` is "the time of the
/// `SetImageStatus` request plus the deprecation period" — so the instant is that many
/// days after the call, each day being 24 hours.
pub const SECONDS_PER_DEPRECATION_DAY: u64 = 24 * 60 * 60;

/// The registry tier a request selected: the `repositoryType` it named, else
/// [`DEFAULT_REPOSITORY_TYPE`].
///
/// Every operation that names a repository in BOTH tiers carries this optional member, and
/// each documents the same default, so the resolution is one rule rather than one per
/// operation. The member targets the `RepositoryType` enum, so a value outside the
/// modelled set is refused before a handler runs and what reaches here is a declared tier.
///
/// What the tier then SELECTS is [`ComAmazonawsEcrpublicSpencerfrontendserviceState::repository_in`]:
/// a repository answers a request only in the tier it was created in.
pub fn selected_repository_type(requested: Option<&str>) -> &str {
    match requested {
        Some(tier) if !tier.is_empty() => tier,
        _ => DEFAULT_REPOSITORY_TYPE,
    }
}

/// The member every request that SELECTS a tier names it in, as this service spells that
/// member path in a refusal clause: the wire member `repositoryType`
/// (`smithy_query(query="operation", operation="SetImageStatus")`).
pub const REPOSITORY_TYPE_PARAMETER: &str = "repositoryType";

/// What this service tells a caller whose request named a repository tier the operation it
/// called does not serve.
///
/// One clause for every such operation, because it is one rule: an operation that acts only
/// on a premium repository ("You can set the image status only in a `PREMIUM` repository",
/// "you can set the state only for a `PREMIUM` repository" — `smithy_query(query="doc",
/// shape="SetImageStatusRequest", member="repositoryType")` and its `SetRepositoryState`
/// sibling) refuses any other tier as an invalid parameter, in the service's
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the member that names the tier — so the refusal says WHICH member was wrong and which
/// value was rejected, both read off the request.
///
/// `capability` is what the tier does not support, as that operation names what it does
/// ("setting image status", "setting repository state"). The rejected tier is quoted from
/// the request; the tier that does support it is [`PREMIUM_REPOSITORY_TYPE`].
pub fn tier_does_not_support_message(capability: &str, requested_type: &str) -> String {
    format!(
        "Invalid parameter at '{REPOSITORY_TYPE_PARAMETER}' failed to satisfy constraint: \
         '{REPOSITORY_TYPE_PARAMETER} '{requested_type}' does not support {capability}; only \
         '{PREMIUM_REPOSITORY_TYPE}' does'"
    )
}

/// The member a premium-repository request carries its Amazon Web Services Marketplace
/// product ids in, as this service spells that member path in a refusal clause: the wire
/// member `marketplaceProducts` (`smithy_query(query="operation",
/// operation="CreatePremiumRepository")`).
pub const MARKETPLACE_PRODUCTS_PARAMETER: &str = "marketplaceProducts";

/// What this service tells a caller whose Marketplace product list names one product more
/// than once, or `None` when every entry of `products` is distinct.
///
/// ONE rule for both operations that carry the list, because it is one member of one list
/// shape either way: "you can't specify the same product ID more than once"
/// (`smithy_query(query="doc", shape="CreatePremiumRepositoryRequest",
/// member="marketplaceProducts")`, and the `PutPremiumRepositoryProducts` member that states
/// it again). `MarketplaceProductIdList` declares no `@uniqueItems`, so how many entries the
/// list carries is all the boundary validator settles and a repeated id reaches a handler.
///
/// A product id is an opaque identifier whose modelled pattern admits both letter cases
/// (`MarketplaceProductId`, `^[A-Za-z0-9_-]+$`), so two ids differing only in case are two
/// products and the comparison is exact.
///
/// Stated in the service's `Invalid parameter at '<member>' failed to satisfy constraint:
/// '<rule>'` template over the member the request carried the list at, so the refusal says
/// WHICH member was wrong; none of the ids the request listed is quoted back. The rule is
/// the service's OWN check rather than a modelled constraint the validating walk reported,
/// so the clause is the service's own sentence — no leading `Member` qualifier, and it
/// carries the remediation the service states with it ([`DUPLICATE_PRODUCTS_RULE`]).
pub fn repeated_marketplace_product(products: &[String]) -> Option<String> {
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    products
        .iter()
        .any(|product| !seen.insert(product.as_str()))
        .then(|| duplicate_products_message(MARKETPLACE_PRODUCTS_PARAMETER))
}

/// The rule a Marketplace product list that names one product more than once did not
/// satisfy, as this service words it: what the list must be, and what the caller does about
/// it.
///
/// Fixed text in full — nothing of the request appears in it, because what is wrong with the
/// request is the repetition itself rather than any one id it listed.
pub const DUPLICATE_PRODUCTS_RULE: &str =
    "must not contain duplicates. Remove the duplicate product IDs and retry.";

/// [`DUPLICATE_PRODUCTS_RULE`] stated at `member`, the input member the offending list
/// arrived on — the only variable part of the refusal, read off the request.
///
/// Separate from [`repeated_marketplace_product`] because the rule belongs to the LIST
/// shape, not to one operation: every operation carrying a `MarketplaceProductIdList`
/// states it at the member that operation spells the list as.
pub fn duplicate_products_message(member: &str) -> String {
    format!(
        "Invalid parameter at '{member}' failed to satisfy constraint: \
         '{DUPLICATE_PRODUCTS_RULE}'"
    )
}

/// Whether the account that owns this registry is a verified Amazon Web Services
/// Marketplace vendor.
///
/// `Registry$verified` is "whether the account is a verified Amazon Web Services
/// Marketplace vendor" — a standing conferred outside this API, which no operation of this
/// service can grant — so an emulated registry is never verified, and everything that
/// follows from the standing follows from this one fact
/// ([`registry_premium_status`]).
pub const REGISTRY_VERIFIED: bool = false;

/// The `RegistryPremiumStatus` of a registry enabled for premium repositories.
pub const REGISTRY_PREMIUM_STATUS_ENABLED: &str = "ENABLED";

/// The `RegistryPremiumStatus` of a registry that is not.
pub const REGISTRY_PREMIUM_STATUS_DISABLED: &str = "DISABLED";

/// Whether a registry whose vendor standing is `verified` is enabled for premium
/// repositories: `Registry$premiumStatus`, one of
/// [`REGISTRY_PREMIUM_STATUS_ENABLED`] / [`REGISTRY_PREMIUM_STATUS_DISABLED`]
/// (`REGISTRY_PREMIUM_STATUS_VALUES` in `ops/types/shared_types.rs`).
///
/// Premium repositories rest on that standing — "your registry must be verified and have
/// an approved custom registry alias; otherwise, the request fails with
/// `ValidationException`" (`CreatePremiumRepository`) — so the two answers are read off
/// the same fact rather than stated twice.
pub fn registry_premium_status(verified: bool) -> &'static str {
    if verified {
        REGISTRY_PREMIUM_STATUS_ENABLED
    } else {
        REGISTRY_PREMIUM_STATUS_DISABLED
    }
}

/// What a premium-repository CREATE is told about a registry that does not hold the standing
/// premium repositories rest on
/// ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::premium_vendor_standing`]).
///
/// The requirement is the operation's own, and the model states it in words: "your registry
/// must be verified and have an approved custom registry alias; otherwise, the request fails
/// with `ValidationException`" (`CreatePremiumRepository`). So the sentence states exactly
/// that requirement and carries nothing of the request — what is missing is a fact about the
/// registry, not a parameter the caller can correct.
pub const UNVERIFIED_REGISTRY_MESSAGE: &str =
    "Your registry must be verified and have an approved custom registry alias.";

/// The `RepositoryArtifactType` of a Helm chart, and of a container image
/// (`REPOSITORY_ARTIFACT_TYPE_VALUES` in `ops/types/shared_types.rs`).
pub const REPOSITORY_ARTIFACT_TYPE_HELM: &str = "HELM";

/// See [`REPOSITORY_ARTIFACT_TYPE_HELM`].
pub const REPOSITORY_ARTIFACT_TYPE_IMAGE: &str = "IMAGE";

/// The media type a Helm chart's config descriptor carries, as the Helm project registers
/// it for charts stored in an OCI registry (`application/vnd.cncf.helm.config.v1+json`).
///
/// It is what tells a Helm chart apart from a container image in a registry that holds
/// both: the manifest is the same shape either way, and only the config descriptor says
/// which artifact it describes ([`StoredRepository::artifact_types`]).
pub const HELM_CONFIG_MEDIA_TYPE: &str = "application/vnd.cncf.helm.config.v1+json";

/// The largest page either `Describe*` operation will serve, and the page size a request
/// that named none resolves to: `MaxResults` is modelled `range 1..1000`, so 1000 is the
/// most a caller can ask for.
pub const MAX_PAGE_SIZE: i32 = 1000;

/// The most tags a repository may carry.
///
/// `TooManyTagsException` documents the limit itself: "The list of tags on the repository
/// is over the limit. The maximum number of tags that can be applied to a repository is
/// 50." The modelled `TagList` length (0..200) is wider, so this bound is enforced here.
pub const MAX_TAGS_PER_REPOSITORY: usize = 50;

/// The tag-key namespace AWS keeps for its own tags: a tag under it is a system tag,
/// which an API caller may neither write nor change.
///
/// AWS's resource-tagging rules state the prefix is for AWS use, so a tagging call that
/// names a key under it is refused rather than stored. `TagKey` carries no `@pattern` in
/// this model, so a key under it reaches a handler and is refused there.
pub const RESERVED_TAG_KEY_PREFIX: &str = "aws:";

/// The ceiling on how many repositories this store holds, how many images one repository
/// holds, and how many image tags point into one repository: the three caps that bound
/// caller-driven growth.
///
/// A generated emulator keeps its resources in memory for the life of the process and a
/// create or a push is the only thing that adds one, so the store needs a maximum entry
/// count — neither a TTL nor an eviction policy is available to it, because
/// `DescribeRepositories` and `DescribeImages` must still answer what `CreateRepository`
/// and `PutImage` stored. The two operations that grow the store refuse past these caps
/// with the `LimitExceededException` both of them model ("the operation didn't succeed
/// because it would have exceeded a service limit for your account") and no read can
/// return. The image cap is the one that matters most: `imageManifest` is modelled
/// `@length(1..4194304)`, so each image carries up to 4 MiB of caller-supplied text.
/// The numbers are the emulator's own bound, not a published AWS default — AWS publishes
/// the repository and image quotas as adjustable, so no single value is the contract —
/// and they are set high enough that no ordinary workflow meets one.
pub const MAX_REPOSITORIES: usize = 1_000;

/// What `LimitExceededException` states for a create this registry has no room for
/// ([`MAX_REPOSITORIES`]).
///
/// One clause for BOTH creates, because it is one rule and one ceiling: the two tiers are
/// held in the one registry, so a create of either is told the same thing when it is full.
pub fn repository_limit_message() -> String {
    format!(
        "The operation didn't succeed because it would have exceeded this registry's limit of \
         {MAX_REPOSITORIES} repositories"
    )
}

/// See [`MAX_REPOSITORIES`].
pub const MAX_IMAGES_PER_REPOSITORY: usize = 1_000;

/// See [`MAX_REPOSITORIES`]. This one bounds `tag_index`, which grows by one entry per
/// push that introduces an image tag the repository did not carry.
pub const MAX_IMAGE_TAGS_PER_REPOSITORY: usize = 10_000;

/// See [`MAX_REPOSITORIES`]. This one bounds [`ComAmazonawsEcrpublicSpencerfrontendserviceState::uploads`],
/// which grows by one entry per `InitiateLayerUpload`. An upload a client opened and
/// then abandoned is never reclaimed — [`LayerUpload::started_at`] records when the
/// upload was opened, it is not an expiry the store acts on — so the registry needs a
/// ceiling on how many in-flight layer uploads it holds at once. Past it the open is
/// refused with the `ServerException` `InitiateLayerUpload` models: reaching the ceiling
/// is this registry's own capacity, not a fault in the caller's request.
pub const MAX_LAYER_UPLOADS: usize = 1_000;

/// The `partSize` `InitiateLayerUpload` reports: the size, in bytes, the registry tells
/// the client to send future layer parts in.
///
/// AWS publishes no single number for it — it is the registry's own answer, which is
/// exactly why the client is told it rather than assuming one — so this is the
/// emulator's choice, bounded by the only published constraint on a part: the model caps
/// `UploadLayerPart$layerPartBlob` at 20971520 bytes, so a part of `partSize` bytes must
/// fit under that cap.
pub const REPORTED_LAYER_PART_SIZE: i64 = 10 * 1024 * 1024;

/// The published ceiling on ONE layer part, in bytes: the model caps
/// `UploadLayerPart$layerPartBlob` at `@length(0..20971520)` and the operation's own doc
/// states it in words — "The maximum size of each image layer part can be 20971520 bytes
/// (about 20MB)". The boundary validator already refuses a blob longer than this before
/// a handler runs; the constant is what lets `UploadLayerPart` refuse a *declared* byte
/// range wider than any admissible part, and what a test reads the bound from.
pub const MAX_LAYER_PART_BYTES: i64 = 20_971_520;

/// The most bytes ONE in-flight layer upload accumulates before further parts are
/// refused with the `LimitExceededException` `UploadLayerPart` models.
///
/// A layer is held in memory until `CompleteLayerUpload` consumes it, and a part upload
/// is caller-driven, so the bytes one upload may accrue need a ceiling. AWS publishes an
/// adjustable quota rather than a fixed maximum layer size, so no single number is the
/// contract and this is the emulator's own bound — set well above any layer a test or an
/// ordinary `docker push` sends.
pub const MAX_LAYER_UPLOAD_BYTES: usize = 64 * 1024 * 1024;

/// The same bound across EVERY in-flight upload at once: [`MAX_LAYER_UPLOADS`] uploads
/// each holding [`MAX_LAYER_UPLOAD_BYTES`] would be far more than this registry keeps in
/// memory, so the total is capped too, and a part that would carry the store past it is
/// refused with the same `LimitExceededException`. The emulator's own bound, for the same
/// reason as [`MAX_LAYER_UPLOAD_BYTES`].
pub const MAX_IN_FLIGHT_LAYER_BYTES: usize = 256 * 1024 * 1024;

/// The most layer blobs ONE repository records as held.
///
/// `CompleteLayerUpload` is the only operation that adds one, and a completed layer is
/// recorded for the life of the process (no read may stop answering what was stored), so
/// the count needs a ceiling for the same reason [`MAX_REPOSITORIES`] does. It bounds how
/// many ENTRIES one repository records and nothing about their size, so the bytes those
/// entries retain are bounded separately and on the same two scopes
/// ([`layer_storage`]); this is set far above the layer count of any image a client pushes.
/// Past it the completion is refused with the `ServerException` `CompleteLayerUpload`
/// models — reaching the ceiling is this registry's own capacity, not a fault in the
/// caller's request.
pub const MAX_LAYERS_PER_REPOSITORY: usize = 10_000;

/// One in-flight layer upload: what `InitiateLayerUpload` opened, addressed by the
/// upload id it handed the client.
///
/// `UploadLayerPart` appends to it and `CompleteLayerUpload` consumes it, so what is kept
/// here is what opening the upload decided — which repository it is for, the part size
/// the client was told to send parts in, and when it was opened — plus the layer bytes
/// received so far.
#[derive(Debug, Clone)]
pub struct LayerUpload {
    /// The repository the upload was opened against. An upload id is only valid for the
    /// repository it was issued for, so every later call names both.
    pub repository_name: String,
    /// The registry tier of that repository ([`selected_repository_type`]). A name may be
    /// held in either tier, so the tier is part of which repository the upload was opened
    /// against: a later call that selects the other tier names a repository this upload is
    /// not for.
    pub repository_type: String,
    /// The `partSize` reported to the client when the upload was opened.
    pub part_size: i64,
    /// When `InitiateLayerUpload` opened it. Read by nothing that answers a request: AWS
    /// publishes no lifetime for an in-flight upload, so this registry expires none and
    /// the stamp is the audit record of when the upload was opened.
    pub started_at: SystemTime,
    /// The layer bytes accepted so far, in layer order.
    ///
    /// `UploadLayerPart` accepts a part only when its first byte is consecutive to the
    /// last byte already received (`InvalidLayerPartException`: "the first byte specified
    /// isn't consecutive to the last byte of a previous layer part upload"), so this is
    /// always the layer's leading bytes and its length is the offset the next part must
    /// start at. The bytes are kept verbatim: the layer `CompleteLayerUpload` digests is
    /// exactly what the parts carried.
    pub received: Vec<u8>,
}

impl LayerUpload {
    /// The offset the next layer part must declare as its `partFirstByte`: the number of
    /// bytes accepted so far, which is 0 for an upload that has received nothing.
    pub fn next_part_first_byte(&self) -> i64 {
        // A part is refused unless it fits under `MAX_LAYER_UPLOAD_BYTES`, which is far
        // inside `i64`, so the cast cannot wrap.
        self.received.len() as i64
    }

    /// The position of the last byte accepted for this upload — `lastByteReceived` on a
    /// success and `lastValidByteReceived` on a refusal — or `None` while the upload has
    /// received nothing and so has no last byte.
    pub fn last_byte_received(&self) -> Option<i64> {
        self.received
            .len()
            .checked_sub(1)
            .map(|position| position as i64)
    }
}

/// How many levels of manifest list [`StoredRepository::refresh_image_sizes`] resolves
/// when it recomputes the size of every stored image.
///
/// An index entry may name another index, so a list's size can rest on a chain of lists;
/// the documents and the chain are both caller-supplied, so the resolution is bounded.
/// Four is well past anything a registry client builds (an index over image manifests is
/// one level).
pub const MAX_MANIFEST_LIST_DEPTH: usize = 4;

/// The most `manifests[*]` entries this service reads from one manifest list.
///
/// A manifest list's entries are caller-supplied and `imageManifest` is modelled
/// `@length(1..4194304)`, so one document can name tens of thousands of children; this
/// is the bound that, together with [`MAX_MANIFEST_LIST_DEPTH`] and
/// [`MAX_IMAGES_PER_REPOSITORY`], caps the work of recomputing image sizes. AWS
/// publishes no limit on the entries of an index, and real indexes carry one entry per
/// platform (a handful), so a document that names more children than this states no size
/// this service reports rather than being read in part.
pub const MAX_MANIFEST_LIST_ENTRIES: usize = 100;

/// One image stored under a repository: what `PutImage` persisted, and everything
/// `DescribeImages` reports about it.
#[derive(Debug, Clone)]
pub struct StoredImage {
    /// The `sha256:<hex>` digest of [`Self::manifest`] — this image's identity.
    pub digest: String,
    /// The manifest document exactly as it was pushed.
    pub manifest: String,
    /// What [`Self::manifest`] references, read ONCE when the image was stored (see
    /// [`manifest_content`]): the blob sizes an image manifest declares, or the digests a
    /// manifest list names. Sizing an image never re-parses a manifest document.
    pub references: ManifestContent,
    /// `imageSizeInBytes`: the size this image reports, derived from [`Self::references`]
    /// and, for a manifest list, from the images stored beside it. Maintained by
    /// [`StoredRepository::refresh_image_sizes`] whenever the repository's image set
    /// changes, so a read projects it in constant time; `None` when nothing stored
    /// states a size for this image.
    pub size_in_bytes: Option<i64>,
    /// The manifest's own media type: the one the request declared, else the manifest
    /// document's top-level `mediaType`.
    pub manifest_media_type: Option<String>,
    /// The artifact media type: the manifest document's `config.mediaType`.
    pub artifact_media_type: Option<String>,
    /// `subjectManifestDigest`: "the digest of the manifest that this image refers to as
    /// its subject", read ONCE from the manifest document when the image was stored
    /// ([`manifest_subject_digest`]), or `None` for a manifest that refers to no subject.
    pub subject_manifest_digest: Option<String>,
    /// When the manifest was pushed.
    pub pushed_at: SystemTime,
    /// Every tag currently pointing at this digest, in tag order.
    pub tags: BTreeSet<String>,
    /// `ImageDetail$imageStatus`: the status `SetImageStatus` last set on this image
    /// ([`IMAGE_STATUS_ACTIVE`] / [`IMAGE_STATUS_DEPRECATED`]), or `None` while no call
    /// has set one.
    ///
    /// Absent rather than defaulted: the member is neither `@required` nor `@default`, so
    /// an image nothing has ever set a status on makes no statement about one, and a push
    /// never writes it — only `SetImageStatus` does.
    pub status: Option<String>,
    /// `ImageDetail$scheduledDeletionAt`: "the time of the `SetImageStatus` request plus
    /// the deprecation period", so it exists only for an image a call DEPRECATED and is
    /// cleared when a later call cancels that pending deletion by setting the image
    /// `ACTIVE` ("Amazon ECR returns this value only when the image status is
    /// `DEPRECATED`").
    pub scheduled_deletion_at: Option<SystemTime>,
}

impl StoredImage {
    /// Whether this image is scheduled for deletion — the state a manifest list may not
    /// reference while it is itself `ACTIVE`, and the one an image a list references has
    /// to be in before that list can be deprecated.
    pub fn is_deprecated(&self) -> bool {
        self.status.as_deref() == Some(IMAGE_STATUS_DEPRECATED)
    }

    /// The digests of the manifests this image references, for a manifest list or OCI
    /// index; empty for an image manifest, which references blobs rather than manifests.
    pub fn referenced_manifests(&self) -> impl Iterator<Item = &String> {
        let referenced: Option<&BTreeSet<String>> = match &self.references {
            ManifestContent::List(digests) => Some(digests),
            ManifestContent::Blobs(_) | ManifestContent::Opaque => None,
        };
        referenced.into_iter().flatten()
    }
}

/// One image tag of a repository: the manifest it points at, and when the push that
/// put it there created it.
///
/// A tag is mutable — "a tag is mutable, so it moves onto this digest" is what
/// `PutImage` does with a tag already in the repository — so the digest is the tag's
/// CURRENT target rather than the first one it ever had.
#[derive(Debug, Clone)]
pub struct StoredTag {
    /// The `imageDigest` this tag currently names.
    pub digest: String,
    /// `ImageTagDetail$createdAt`: "the time stamp that indicates when the image tag was
    /// created" — the instant of the `PutImage` call that made this tag name
    /// [`Self::digest`]. A tag enters a repository only by being pushed and leaves it
    /// only by being deleted, so this is set once, when the tag is written, and is never
    /// touched by a read: two reads of one tag report the same stamp. Re-pushing a tag
    /// onto a DIFFERENT manifest writes the tag again, so the stamp then describes that
    /// push rather than the superseded one.
    pub created_at: SystemTime,
}

/// The OTHER END of a repository association: the repository a repository of this registry
/// is paired with in the gallery, by the two things that address one — its name and its
/// tier.
///
/// `AssociatedRepository` carries exactly this pair, and a repository is addressed by name
/// AND tier ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::repository_in`]), so an
/// association names both: "one repository must be `FREE` and the other must be `PREMIUM`"
/// (`AssociateRepositories`, `DisassociateRepositories`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssociationEnd {
    /// The associated repository's name.
    pub name: String,
    /// The tier it sits in, which is the other tier from the repository holding this end.
    pub repository_type: String,
}

impl AssociationEnd {
    /// This end as the modelled `AssociatedRepository` shape, which is how every reporting
    /// operation states one.
    pub fn as_associated_repository(&self) -> AssociatedRepository {
        AssociatedRepository {
            repository_name: Some(self.name.clone()),
            repository_type: Some(self.repository_type.clone()),
        }
    }
}

/// One image layer a completed upload put into a repository: the blob's own bytes and the
/// size the registry counted over them.
///
/// The bytes are the layer CONTENT, kept because the registry API serves a blob back by its
/// digest (`crate::service::registry_v2`) — a pull fetches every blob the manifest it resolved
/// references — and the size is what `BatchCheckLayerAvailability` and an image's own
/// `imageSizeInBytes` report. What one repository may hold is bounded by
/// [`MAX_LAYERS_PER_REPOSITORY`] entries, and the BYTES those entries retain by
/// [`MAX_LAYER_BYTES_PER_REPOSITORY`] in one repository and [`MAX_STORED_LAYER_BYTES`] across
/// the registry ([`layer_storage`]) — the same two scopes the uploads themselves are bounded
/// on.
#[derive(Debug, Clone)]
pub struct StoredLayer {
    /// The layer's bytes, exactly as the upload's parts carried them — the content the
    /// digest keying this entry was computed over.
    pub bytes: Vec<u8>,
}

impl StoredLayer {
    /// How many bytes this layer is, as `Layer$layerSize` reports it.
    ///
    /// Read off the content rather than stored beside it, so the size this registry reports
    /// and the bytes it serves can never disagree. The count is inside `i64` because a part
    /// is accepted only while the upload stays under [`MAX_LAYER_UPLOAD_BYTES`].
    pub fn size(&self) -> Option<i64> {
        i64::try_from(self.bytes.len()).ok()
    }
}

/// One public repository: what `CreateRepository` inserted.
#[derive(Debug, Clone)]
pub struct StoredRepository {
    pub name: String,
    pub arn: String,
    pub registry_id: String,
    /// The registry tier this repository sits in — the `repositoryType` every image of it
    /// is reported with. Written once, by the create that inserted the repository
    /// ([`DEFAULT_REPOSITORY_TYPE`] for one created in this registry), so two reads of one
    /// repository report the same tier and a push never changes it.
    pub repository_type: String,
    /// The gallery STATE this repository is in, for a repository of the tier that carries
    /// one, or `None` for a repository of a tier that does not.
    ///
    /// Only a PREMIUM repository has a state: `SetRepositoryState` is the one operation
    /// that writes it and it serves that tier alone, so a free repository's record states
    /// nothing about a state rather than claiming one. A premium repository that nothing
    /// has set a state on yet is in the state a premium repository is created in
    /// ([`Self::premium_state`]).
    pub state: Option<String>,
    /// The Amazon Web Services Marketplace product ids this repository's content is sold
    /// under, in the order the call that set them listed them, or EMPTY for a repository of
    /// a tier that carries none.
    ///
    /// Only a PREMIUM repository has products: `CreatePremiumRepository` sets the list ("the
    /// list of Amazon Web Services Marketplace product IDs for the premium repository") and
    /// `PutPremiumRepositoryProducts` replaces it, and both serve that tier alone, so a free
    /// repository's record holds none rather than claiming an empty list. The member is a
    /// LIST rather than a set, so the order a caller wrote is the order a reader reports.
    pub marketplace_products: Vec<String>,
    pub created_at: SystemTime,
    /// Where this repository sits in the order the registry's repositories were CREATED: the
    /// count of creates this registry had served when `CreateRepository` inserted it, so the
    /// sequence is strictly increasing, unique, and unchanged by anything a later call does to
    /// the record (a delete frees no number, and this service renames nothing).
    ///
    /// `DescribeRepositories` reports "a list of repository objects" in this order
    /// ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::repositories_in_creation_order`]):
    /// the model states no ordering for `RepositoryList`, and the catalogue a client reads back
    /// is the one it built, so the page walks oldest first rather than by name.
    pub created_sequence: u64,
    pub catalog_data: RepositoryCatalogData,
    /// Resource tags, keyed by tag key.
    pub tags: BTreeMap<String, String>,
    /// The repository policy document in the form this service REPORTS it
    /// ([`canonical_policy_document`]), or `None` while this repository carries no policy.
    ///
    /// The document a caller submits is parsed and re-serialized before it is stored, so
    /// `SetRepositoryPolicy`, `GetRepositoryPolicy` and `DeleteRepositoryPolicy` all report
    /// the one canonical rendering of the policy rather than the bytes of whichever request
    /// happened to write it.
    pub policy_text: Option<String>,
    /// Images keyed by `imageDigest`, so `DescribeImages` pages in digest order.
    pub images: BTreeMap<String, StoredImage>,
    /// `imageTag` -> the tag's entry, so a tag-keyed `ImageIdentifier` resolves to a
    /// stored image in one probe and re-pushing a tag moves it between digests.
    ///
    /// Keyed by tag, so `DescribeImageTags` walks one stable, tag-ordered sequence.
    pub tag_index: BTreeMap<String, StoredTag>,
    /// The image layers this repository holds, keyed by the `sha256:<hex>` digest
    /// `CompleteLayerUpload` finalised, each carrying the blob the upload's parts made up.
    ///
    /// A layer enters the registry only when an upload is completed ("informs Amazon ECR
    /// that the image layer upload is complete"), and `BatchCheckLayerAvailability`
    /// reports exactly this set — a digest in it is `AVAILABLE` with its size, one that is
    /// not is a `MissingLayerDigest` failure. The layer's BYTES are kept beside its size
    /// because the registry API serves them back: a pull fetches each blob a manifest
    /// references at `/v2/<alias>/<name>/blobs/<digest>`
    /// (`crate::service::registry_v2`), so the content a push uploaded has to still be
    /// there to be served.
    pub layers: BTreeMap<String, StoredLayer>,
    /// The repository this one is associated with, or `None` while it is in no association
    /// at all.
    ///
    /// "A repository can have only one associated repository"
    /// (`AssociationAlreadyExistsException`), so ONE end is held rather than a list, and
    /// `associatedRepositories` reports it as the one-entry list the model declares
    /// ([`Self::as_repository`]). The association is a fact about the PAIR — "the
    /// repositories aren't associated" (`AssociationNotFoundException`) — so both records
    /// carry the end that names the other, and a call that makes or breaks one writes both:
    /// each repository then reports the association whichever end a reader asks about.
    pub associated_repository: Option<AssociationEnd>,
    /// The logo payload this repository currently publishes, which is the asset
    /// [`RepositoryCatalogData::logo_url`] names, or `None` while the catalog record
    /// supplies none.
    ///
    /// `logoImageBlob` is an INPUT-only member, so these bytes are observable only by
    /// fetching that URL — which is why they are kept here rather than counted and
    /// dropped. Exactly the payload the current catalog record names is held: a catalog
    /// write that supplies a payload replaces this asset, and one that supplies none makes
    /// no statement about the logo and leaves it as it is. That is what bounds what one
    /// repository holds — one payload, itself inside the modelled `@length(0..512000)` on
    /// the member — however many catalog writes it takes.
    pub logo: Option<StoredLogo>,
}

impl StoredRepository {
    /// The state this repository is in, as a premium repository reports one.
    ///
    /// A premium repository "starts in the `DRAFT` state"
    /// (`CreatePremiumRepository`), so a record on which nothing has set a state yet is in
    /// [`REPOSITORY_STATE_DRAFT`] rather than in no state at all: the member is
    /// `@required` on the request and reported on the response, so every premium
    /// repository is in exactly one of the declared states at every instant.
    pub fn premium_state(&self) -> &str {
        self.state
            .as_deref()
            .filter(|state| !state.is_empty())
            .unwrap_or(REPOSITORY_STATE_DRAFT)
    }

    /// The registry TIER to REPORT for this repository.
    ///
    /// Every repository of this registry sits in exactly one tier — the one the operation
    /// that created it conferred ([`PREMIUM_REPOSITORY_TYPE`]) or the default tier an
    /// ordinary public repository carries ([`DEFAULT_REPOSITORY_TYPE`]) — so the tier is a
    /// fact about the record either way and is stated for either tier. A reader branching on
    /// the member therefore reads the tier rather than having to infer the default from its
    /// absence.
    pub fn reported_repository_type(&self) -> Option<String> {
        Some(self.repository_type.clone())
    }

    /// The image a caller's [`ImageIdentifier`] names, or `None` when nothing stored
    /// matches it.
    ///
    /// An identifier may carry a digest, a tag, or both; when it carries both they must
    /// agree, which is what [`Self::resolve_identifier`]'s `Err` reports. A tag outside the
    /// grammar this registry admits a tag from ([`image_tag`]) names no tag at all, so it is
    /// `Err` before any lookup: no stored tag can be outside that grammar, so matching one
    /// against the index would only ever report the image as not found.
    pub fn resolve_identifier(
        &self,
        id: &ImageIdentifier,
    ) -> Result<&StoredImage, IdentifierProblem> {
        let by_digest = id.image_digest.as_deref().filter(|d| !d.is_empty());
        let by_tag = id.image_tag.as_deref().filter(|t| !t.is_empty());
        if by_tag.is_some_and(|tag| !image_tag::admits(tag)) {
            return Err(IdentifierProblem::InvalidImageTag);
        }
        // A digest outside the grammar this registry admits a digest from ([`image_digest`])
        // addresses no content at all, so it is judged on its own form BEFORE any lookup: no
        // stored digest can be outside that grammar, so matching one against the image map
        // would only ever report the image as not found, which says the registry holds no such
        // image rather than that the request's value is malformed.
        if by_digest.is_some_and(|digest| !image_digest::admits(digest)) {
            return Err(IdentifierProblem::InvalidImageDigest);
        }
        match (by_digest, by_tag) {
            (None, None) => Err(IdentifierProblem::MissingDigestAndTag),
            (Some(digest), None) => self
                .images
                .get(digest)
                .ok_or(IdentifierProblem::ImageNotFound),
            (None, Some(tag)) => self
                .tag_index
                .get(tag)
                .and_then(|tagged| self.images.get(&tagged.digest))
                .ok_or(IdentifierProblem::ImageNotFound),
            (Some(digest), Some(tag)) => {
                let tagged = &self
                    .tag_index
                    .get(tag)
                    .ok_or(IdentifierProblem::ImageNotFound)?
                    .digest;
                if tagged != digest {
                    return Err(IdentifierProblem::ImageTagDoesNotMatchDigest);
                }
                self.images
                    .get(digest)
                    .ok_or(IdentifierProblem::ImageNotFound)
            }
        }
    }

    /// This image as the modelled `ImageDetail` shape.
    ///
    /// `imageTags` is "the list of tags associated with this image": an UNTAGGED manifest
    /// has none, so the member is omitted rather than reported as an empty list — it is
    /// neither `@required` nor `@default`, and an empty list would claim the service had
    /// looked and found a tag set, which is a different statement from "this image carries
    /// no tag". A manifest loses its last tag when another push moves that tag onto a
    /// different manifest, so this is a state an ordinary push reaches.
    ///
    /// `registryId` and `repositoryName` describe where the image sits rather than the
    /// manifest itself, so both are projected from the repository that holds it and are the
    /// same on every entry of one repository's page.
    ///
    /// `repositoryType` is the registry TIER the repository holding the image sits in: the
    /// tier conferred by the operation that created it ([`PREMIUM_REPOSITORY_TYPE`]) or the
    /// default tier an ordinary public repository carries ([`DEFAULT_REPOSITORY_TYPE`]). Every
    /// repository sits in exactly one of them, so the member is stated on every entry rather
    /// than left to be inferred from its absence
    /// ([`StoredRepository::reported_repository_type`]).
    pub fn image_detail(&self, image: &StoredImage) -> ImageDetail {
        ImageDetail {
            registry_id: Some(self.registry_id.clone()),
            repository_name: Some(self.name.clone()),
            image_digest: Some(image.digest.clone()),
            image_tags: if image.tags.is_empty() {
                None
            } else {
                Some(image.tags.iter().cloned().collect())
            },
            image_size_in_bytes: image.size_in_bytes,
            image_pushed_at: Some(as_timestamp(image.pushed_at)),
            image_manifest_media_type: image.manifest_media_type.clone(),
            artifact_media_type: image.artifact_media_type.clone(),
            repository_type: self.reported_repository_type(),
            subject_manifest_digest: image.subject_manifest_digest.clone(),
            // `imageStatus` / `scheduledDeletionAt` describe an image `SetImageStatus`
            // has acted on, so both are projected from what that call persisted
            // ([`StoredImage::status`] / [`StoredImage::scheduled_deletion_at`]) and are
            // absent for an image no call has set a status on — claiming a status for
            // such an image would be a statement this registry has not made.
            // `scheduledDeletionAt` is returned "only when the image status is
            // DEPRECATED", which is the only status a deletion instant is stored for.
            image_status: image.status.clone(),
            scheduled_deletion_at: image.scheduled_deletion_at.map(as_timestamp),
        }
    }

    /// The image a tag points at, as the modelled `ReferencedImageDetail` shape.
    ///
    /// `ReferencedImageDetail` is the `ImageDetail` members that describe the MANIFEST
    /// rather than its place in the registry: the same stored values
    /// [`Self::image_detail`] reports for `imageDigest`, `imageSizeInBytes`,
    /// `imagePushedAt`, `imageManifestMediaType` and `artifactMediaType`, so the two
    /// readers never disagree about one image. The shape carries no `imageTags` member —
    /// the tag is the entry it hangs off — and no registry, repository or repository-tier
    /// member: the request already named the repository those describe.
    pub fn referenced_image_detail(&self, image: &StoredImage) -> ReferencedImageDetail {
        ReferencedImageDetail {
            image_digest: Some(image.digest.clone()),
            image_size_in_bytes: image.size_in_bytes,
            image_pushed_at: Some(as_timestamp(image.pushed_at)),
            image_manifest_media_type: image.manifest_media_type.clone(),
            artifact_media_type: image.artifact_media_type.clone(),
            // Projected from the same stored pair [`Self::image_detail`] reports, so the
            // two readers never disagree about one image's status.
            image_status: image.status.clone(),
            scheduled_deletion_at: image.scheduled_deletion_at.map(as_timestamp),
        }
    }

    /// Every image TAG this repository currently carries, in tag order, each paired with
    /// the tag it is keyed by so a page token naming the last tag of a page resumes
    /// exactly after it.
    ///
    /// One entry per tag, never per image: a manifest carrying three tags is reported
    /// three times (once per tag, each naming the same `imageDetail`) and an untagged
    /// manifest is not reported at all, because there is no tag for it to be the detail
    /// of. A tag whose digest nothing stored holds is skipped rather than reported with
    /// an absent image — [`Self::tag_index`] and [`Self::images`] are maintained
    /// together, so that cannot arise from this service's own writes.
    pub fn image_tag_details(&self) -> Vec<(String, ImageTagDetail)> {
        self.tag_index
            .iter()
            .filter_map(|(tag, tagged)| {
                let image = self.images.get(&tagged.digest)?;
                Some((
                    tag.clone(),
                    ImageTagDetail {
                        image_tag: Some(tag.clone()),
                        created_at: Some(as_timestamp(tagged.created_at)),
                        image_detail: Some(self.referenced_image_detail(image)),
                    },
                ))
            })
            .collect()
    }

    /// How many layer bytes THIS repository retains, which is what
    /// [`MAX_LAYER_BYTES_PER_REPOSITORY`] bounds ([`layer_storage`]).
    ///
    /// Counted over the content itself rather than kept beside it, so the figure a ceiling is
    /// measured against cannot drift from what this repository holds.
    pub fn retained_layer_bytes(&self) -> usize {
        self.layers.values().map(|layer| layer.bytes.len()).sum()
    }

    /// Recompute the `imageSizeInBytes` every image in this repository reports.
    ///
    /// `ImageDetail$imageSizeInBytes` is "the size, in bytes, of the image in the
    /// repository": the size of the CONTENT the manifest references, which is the total of
    /// the sizes its content descriptors declare for the blobs that make the image up — its
    /// config blob and its layer blobs — never the size of the manifest document itself.
    /// "If the image is a manifest list, this is the max size of all manifests in the
    /// list", so a list reports the largest of the images it references, each child's size
    /// being its own blob total.
    ///
    /// A list's size is a statement about other images in the repository, so it is
    /// recomputed here whenever the image set changes — a push or a delete — rather than
    /// frozen when the list itself arrived, and every read then projects
    /// [`StoredImage::size_in_bytes`] in constant time. The recomputation reads no
    /// manifest document (each one was parsed once, into [`StoredImage::references`]) and
    /// its work is the product of three documented bounds:
    /// [`MAX_IMAGES_PER_REPOSITORY`] entries, each resolving at most
    /// [`MAX_MANIFEST_LIST_ENTRIES`] children, over at most [`MAX_MANIFEST_LIST_DEPTH`]
    /// levels of nesting.
    ///
    /// A size is `None` for an image nothing stored states one for: the member is
    /// neither required nor defaulted, so an unknown size is absent rather than zero.
    /// That covers a document that references no blob or manifest array at all, a blob
    /// whose size neither its descriptor nor this repository's record of it states,
    /// a total no `long` can represent — the addends are caller-supplied, so they are
    /// added with checked arithmetic and never wrapped — and a list none of whose
    /// children the repository holds. An image manifest with an EMPTY `layers` array is
    /// a statement, not a gap: it references no layer content, so its total is the size of
    /// the config blob alone, and `0` for a document that declares neither.
    ///
    /// What a blob's size is read from: the size its descriptor declares, else the byte
    /// count this repository recorded when the layer upload was completed
    /// ([`StoredRepository::layers`]) — a descriptor that states no size still references
    /// content the registry has counted.
    pub fn refresh_image_sizes(&mut self) {
        // An image manifest's total rests on its own descriptors and on the blobs this
        // repository holds for them.
        let mut sizes: BTreeMap<String, Option<i64>> = self
            .images
            .iter()
            .map(|(digest, image)| {
                let own = match &image.references {
                    ManifestContent::Blobs(blobs) => blobs.iter().try_fold(0i64, |total, blob| {
                        let size = blob
                            .size
                            .or_else(|| self.layers.get(&blob.digest).and_then(StoredLayer::size))?;
                        total.checked_add(size)
                    }),
                    ManifestContent::List(_) | ManifestContent::Opaque => None,
                };
                (digest.clone(), own)
            })
            .collect();

        // A manifest list is the max over the images it names, so a list of lists
        // settles one level per pass; a pass that changes nothing has settled.
        for _ in 0..MAX_MANIFEST_LIST_DEPTH {
            let mut settled = true;
            let mut next = sizes.clone();
            for (digest, image) in &self.images {
                if let ManifestContent::List(children) = &image.references {
                    let resolved = children
                        .iter()
                        .filter_map(|child| sizes.get(child).copied().flatten())
                        .max();
                    if next.insert(digest.clone(), resolved) != Some(resolved) {
                        settled = false;
                    }
                }
            }
            sizes = next;
            if settled {
                break;
            }
        }

        for (digest, size) in sizes {
            if let Some(image) = self.images.get_mut(&digest) {
                image.size_in_bytes = size;
            }
        }
    }

    /// Associate `requested` with this repository, keyed by tag key.
    ///
    /// `TagResource` documents the merge: "if existing tags on a resource aren't
    /// specified in the request parameters, they aren't changed" — so a key the request
    /// names takes the requested value, a key it does not name keeps the value it had,
    /// and the repository ends up carrying the union of the two sets.
    ///
    /// The limit is on what the repository ENDS UP carrying, not on the size of one
    /// request: re-tagging a key the repository already holds replaces it rather than
    /// adding to it. Past the limit nothing is written at all, so a refused call leaves
    /// the repository exactly as it was.
    pub fn apply_tags(&mut self, requested: BTreeMap<String, String>) -> Result<(), TagProblem> {
        let resulting = self
            .tags
            .keys()
            .chain(requested.keys())
            .collect::<BTreeSet<&String>>()
            .len();
        if resulting > MAX_TAGS_PER_REPOSITORY {
            return Err(TagProblem::TooManyTags(TOO_MANY_TAGS_MESSAGE.to_string()));
        }
        self.tags.extend(requested);
        Ok(())
    }

    /// Drop the tags `keys` names from this repository, keyed by tag key.
    ///
    /// `UntagResource` "deletes specified tags from a resource": exactly the keys the
    /// request names leave the repository and every other tag it carries stays, with the
    /// value it had. A key the repository does not carry removes nothing, so asking for
    /// one is not a failure and repeating the same removal is the same single removal.
    pub fn remove_tags(&mut self, keys: &BTreeSet<String>) {
        self.tags.retain(|key, _| !keys.contains(key));
    }

    /// This repository's resource tags as the modelled `TagList`.
    ///
    /// The stored map is keyed by tag key, so the list comes out in key order: a stable
    /// sequence, which is what lets two reads of one repository be compared.
    pub fn tag_list(&self) -> Vec<Tag> {
        self.tags
            .iter()
            .map(|(key, value)| Tag {
                key: Some(key.clone()),
                value: Some(value.clone()),
            })
            .collect()
    }

    /// This repository's catalog record as every reader of it reports it: the stored
    /// document, with the one member that follows the repository's CONTENTS rather than a
    /// catalog write filled in.
    ///
    /// `RepositoryCatalogData$artifactTypes` is "the types of artifacts that the repository
    /// contains, such as `IMAGE` or `HELM`", and `RepositoryCatalogDataInput` declares no
    /// such member, so it is not a caller's statement at all: it is read off the images the
    /// repository holds ([`Self::artifact_types`]) and so changes as pushes and deletions
    /// change what is in there.
    pub fn reported_catalog_data(&self) -> RepositoryCatalogData {
        RepositoryCatalogData {
            artifact_types: self.artifact_types(),
            ..self.catalog_data.clone()
        }
    }

    /// The `RepositoryArtifactType` of every artifact this repository holds, in value
    /// order, or `None` for a repository holding none — an empty list would claim the
    /// service had looked at the contents and found no artifact type, which is a different
    /// statement from "there is nothing in here".
    ///
    /// An artifact announces what it IS in the media type of its config descriptor, which
    /// is the member this registry keeps per image
    /// ([`StoredImage::artifact_media_type`]): a Helm chart's config carries Helm's own
    /// config media type ([`HELM_CONFIG_MEDIA_TYPE`]), and a container image's carries one
    /// of the image-config types, so anything that is not the former is `IMAGE` — which is
    /// also what a manifest list, whose entries are images and which has no config
    /// descriptor of its own, holds.
    pub fn artifact_types(&self) -> Option<Vec<String>> {
        let mut types: BTreeSet<&str> = BTreeSet::new();
        for image in self.images.values() {
            let helm = image
                .artifact_media_type
                .as_deref()
                .is_some_and(|media_type| media_type == HELM_CONFIG_MEDIA_TYPE);
            types.insert(if helm {
                REPOSITORY_ARTIFACT_TYPE_HELM
            } else {
                REPOSITORY_ARTIFACT_TYPE_IMAGE
            });
        }
        (!types.is_empty()).then(|| types.into_iter().map(ToString::to_string).collect())
    }

    /// This repository as the modelled `Repository` shape, published under the registry
    /// URI of this registry (`registry_uri`, composed by
    /// [`ComAmazonawsEcrpublicSpencerfrontendserviceState::registry_uri`]).
    ///
    /// Every other member is the stored record's own: `repositoryUri` is composed per answer
    /// from the registry's URI and this repository's name, while the ARN, the registry id, the
    /// name and `createdAt` are labels this record carries whoever reads it.
    ///
    /// `associatedRepositories` is "the repositories that are associated with this
    /// repository" — an association a caller makes with `AssociateRepositories` and breaks
    /// with `DisassociateRepositories`, between one free and one premium repository — so it
    /// is read off the end this record holds ([`Self::associated_repository`]). A
    /// repository in no association reports the member as ABSENT rather than as an empty
    /// list: it is neither required nor defaulted, so there is nothing to state.
    pub fn as_repository(&self, registry_uri: &str) -> Repository {
        Repository {
            repository_arn: Some(self.arn.clone()),
            registry_id: Some(self.registry_id.clone()),
            repository_name: Some(self.name.clone()),
            repository_uri: Some(registry_address::repository_uri(registry_uri, &self.name)),
            created_at: Some(as_timestamp(self.created_at)),
            associated_repositories: self
                .associated_repository
                .as_ref()
                .map(|end| vec![end.as_associated_repository()]),
        }
    }

    /// This repository as the modelled `PremiumRepository` shape, published under the
    /// registry URI of this registry (`registry_uri`, composed by
    /// [`ComAmazonawsEcrpublicSpencerfrontendserviceState::registry_uri`]).
    ///
    /// The whole shape, which is what every reader of a premium repository that still EXISTS
    /// reports: the labels the record carries — its ARN in the premium tier's own resource
    /// type ([`premium_repository_arn`]), the registry it sits in, its name and when it was
    /// created — with `repositoryUri` composed per answer exactly as
    /// [`Self::as_repository`] composes a free repository's, plus the three members that
    /// describe a premium repository itself: the Marketplace products it is sold under
    /// ([`Self::marketplace_products`]), the association it is in
    /// ([`Self::associated_repository`]) and the gallery state it is in
    /// ([`Self::premium_state`]).
    ///
    /// `marketplaceProducts` and `associatedRepositories` are reported as ABSENT rather than
    /// as empty lists when the record holds none: neither member is required or defaulted, so
    /// an empty list would claim the service had looked and found no product or no
    /// association, which is a different statement from holding none. `state` is stated for
    /// every premium repository, because every one of them is in exactly one of the declared
    /// states at every instant.
    pub fn as_premium_repository(&self, registry_uri: &str) -> PremiumRepository {
        PremiumRepository {
            repository_arn: Some(premium_repository_arn(&self.name)),
            registry_id: Some(self.registry_id.clone()),
            repository_name: Some(self.name.clone()),
            repository_uri: Some(registry_address::repository_uri(registry_uri, &self.name)),
            created_at: Some(as_timestamp(self.created_at)),
            marketplace_products: (!self.marketplace_products.is_empty())
                .then(|| self.marketplace_products.clone()),
            associated_repositories: self
                .associated_repository
                .as_ref()
                .map(|end| vec![end.as_associated_repository()]),
            state: Some(self.premium_state().to_string()),
        }
    }

    /// This repository as the modelled `PremiumRepository` shape a DELETE of it reports.
    ///
    /// "Only the `registryId`, `repositoryName`, `repositoryArn`, `repositoryUri`, and
    /// `createdAt` fields are returned"
    /// (`smithy_query(query="shape", shape="DeletePremiumRepositoryResponse")`), so the three
    /// members a premium repository otherwise carries — its Marketplace products, the
    /// association it was in and the gallery state it was in — are ABSENT here rather than
    /// reported from the record that was just removed: the repository is gone, so there is
    /// nothing for them to describe.
    ///
    /// The five that ARE reported are the labels the removed record carried: its ARN, in the
    /// premium tier's own resource type ([`premium_repository_arn`]), the registry it sat in,
    /// its name, and when it was created — with `repositoryUri` composed per answer from the
    /// registry URI and the name, exactly as [`Self::as_repository`] composes a free
    /// repository's.
    pub fn as_premium_repository_deleted(&self, registry_uri: &str) -> PremiumRepository {
        PremiumRepository {
            repository_arn: Some(premium_repository_arn(&self.name)),
            registry_id: Some(self.registry_id.clone()),
            repository_name: Some(self.name.clone()),
            repository_uri: Some(registry_address::repository_uri(registry_uri, &self.name)),
            created_at: Some(as_timestamp(self.created_at)),
            marketplace_products: None,
            associated_repositories: None,
            state: None,
        }
    }

    /// Whether this repository is associated with the repository `name` names in tier
    /// `repository_type`.
    ///
    /// The pair is matched on BOTH halves of the other end's address, because that is what
    /// addresses a repository here: an association with the same name in the other tier is
    /// an association with another repository ("check the repository names and types",
    /// `AssociationNotFoundException`).
    pub fn associated_with(&self, name: &str, repository_type: &str) -> bool {
        self.associated_repository.as_ref().is_some_and(|end| {
            end.name == name && end.repository_type == repository_type
        })
    }
}

/// How a requested `imageIds` entry reads inside an error message.
///
/// ECR names the whole requested [`ImageIdentifier`] back to the caller, both members
/// spelled out and an absent one rendered as `null`, so the caller sees the entry
/// exactly as it sent it rather than only the half that was matched.
///
/// The private-registry service renders it identically
/// (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`'s
/// `state::identifier_description`); the two are separate functions only because
/// `ImageIdentifier` is generated per service crate. Keep them in step.
pub fn identifier_description(id: &ImageIdentifier) -> String {
    format!(
        "imageId {{imageDigest:'{}', imageTag:'{}'}}",
        id.image_digest.as_deref().unwrap_or("null"),
        id.image_tag.as_deref().unwrap_or("null")
    )
}

/// Why an [`ImageIdentifier`] names no stored image. Each variant is one of the
/// `ImageFailureCode` values the model declares, which is how `BatchDeleteImage` reports
/// it; `DescribeImages` and `SetImageStatus`, which carry no per-entry failure list, answer
/// the same cases with their own modelled errors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierProblem {
    /// The identifier carried neither a digest nor a tag.
    MissingDigestAndTag,
    /// The tag it carried is outside the grammar this registry admits a tag from
    /// ([`image_tag`]), so it names no tag at all — the `InvalidImageTag` the model declares.
    InvalidImageTag,
    /// The digest it carried is outside the grammar this registry admits a digest from
    /// ([`image_digest`]), so it addresses no content at all — the `InvalidImageDigest` the
    /// model declares.
    InvalidImageDigest,
    /// Nothing stored carries that digest or that tag.
    ImageNotFound,
    /// Both were given and the tag points at a different digest.
    ImageTagDoesNotMatchDigest,
}

impl IdentifierProblem {
    /// The `ImageFailureCode` value for this problem.
    pub fn failure_code(self) -> &'static str {
        match self {
            Self::MissingDigestAndTag => "MissingDigestAndTag",
            Self::InvalidImageTag => "InvalidImageTag",
            Self::InvalidImageDigest => "InvalidImageDigest",
            Self::ImageNotFound => "ImageNotFound",
            Self::ImageTagDoesNotMatchDigest => "ImageTagDoesNotMatchDigest",
        }
    }

    /// The reason to report beside the code.
    pub fn failure_reason(self) -> &'static str {
        match self {
            Self::MissingDigestAndTag => {
                "Invalid request parameters: both tag and digest cannot be null"
            }
            Self::InvalidImageTag => {
                "Invalid request parameters: given tag is not a valid image tag"
            }
            Self::InvalidImageDigest => image_digest::INVALID_DIGEST_FAILURE_REASON,
            Self::ImageNotFound => "Requested image not found",
            Self::ImageTagDoesNotMatchDigest => {
                "Invalid request parameters: given tag does not map to the given digest"
            }
        }
    }

    /// Whether this problem is one the REQUEST states, rather than one the repository's
    /// contents decide.
    ///
    /// An identifier carrying neither member, and one whose tag is no tag this registry
    /// admits, name no image whatever the registry holds, so they are reported while the
    /// request's identifiers are being read; the other two are the verdict of a lookup
    /// against a repository. A batch reports the first kind before the second (see
    /// `BatchDeleteImage`), so this is what splits the two passes.
    pub fn states_an_unusable_identifier(self) -> bool {
        matches!(
            self,
            Self::MissingDigestAndTag | Self::InvalidImageTag | Self::InvalidImageDigest
        )
    }
}

/// How this registry ADDRESSES one repository: the `repositoryName` a request names and the
/// registry TIER it names it in ([`selected_repository_type`]).
///
/// A public registry holds a free and a premium repository under one name — "you can give a
/// premium repository the same name as a free repository in the same registry"
/// (`CreatePremiumRepositoryRequest$repositoryName`) — and the two carry different ARNs for
/// exactly that reason ([`premium_repository_arn`]), so the name alone does not say which
/// repository a request asked for.
pub type RepositoryKey = (String, String);

/// The [`RepositoryKey`] of the repository `repository_name` names in `repository_type`: the
/// ONE place the key is built, so every reader and writer of the store spells it the same way.
pub fn repository_key(repository_name: &str, repository_type: &str) -> RepositoryKey {
    (repository_name.to_string(), repository_type.to_string())
}

/// Per-service state for com-amazonaws-ecrpublic-spencerfrontendservice. A handler reaches it through [`service_state`].
#[derive(Debug)]
pub struct ComAmazonawsEcrpublicSpencerfrontendserviceState {
    /// The 12-digit account id of the one public registry this emulator serves. It is
    /// the `registryId` every response carries and the account segment of every ARN.
    pub registry_id: String,
    /// The registry's alias, which is the second segment of every `repositoryUri`.
    pub registry_alias: String,
    /// Whether this registry is a verified Amazon Web Services Marketplace vendor with an
    /// APPROVED CUSTOM registry alias — the standing premium repositories rest on.
    ///
    /// "Your registry must be verified and have an approved custom registry alias; otherwise,
    /// the request fails with `ValidationException`" (`CreatePremiumRepository`), and
    /// `Registry$premiumStatus` is "whether the registry is enabled for premium repositories",
    /// so ONE fact decides both what `DescribeRegistries` reports about this registry and
    /// whether a premium create is served: a reader and the create can never disagree about a
    /// standing they both read here.
    ///
    /// It is a fact of the registry rather than of any call: the standing is conferred OUTSIDE
    /// this API — no operation of this service grants it, which is why nothing writes this
    /// field — so an emulated registry starts without it ([`REGISTRY_VERIFIED`]) exactly as an
    /// ordinary account does.
    pub premium_vendor_standing: bool,
    /// Repositories keyed by the pair that ADDRESSES one — its `repositoryName` and the tier
    /// it was created in ([`RepositoryKey`]) — so a repository a request names and types is
    /// resolved in one probe, and one registry holds a free and a premium repository of the
    /// same name at once ("you can give a premium repository the same name as a free
    /// repository in the same registry", `CreatePremiumRepositoryRequest$repositoryName`). A
    /// LISTING walks them in creation order instead
    /// ([`Self::repositories_in_creation_order`], over
    /// [`StoredRepository::created_sequence`]).
    pub repositories: BTreeMap<RepositoryKey, StoredRepository>,
    /// How many repositories this registry has had CREATED, which is what numbers each one in
    /// the order a listing walks them ([`StoredRepository::created_sequence`]).
    ///
    /// It counts creates rather than repositories held, so it never goes backwards: a delete
    /// leaves the numbers of the repositories that remain alone, and a name created again after
    /// a delete is a new repository at the end of the order.
    pub repositories_created: u64,
    /// The registry's catalog display name — one of the three members the ONE
    /// `RegistryCatalogData` of this registry carries, so they live here beside the
    /// registry id rather than per repository. `None` until a `PutRegistryCatalogData` call
    /// sets one, which is what lets `GetRegistryCatalogData` report an unset member as
    /// absent rather than as an invented string.
    pub registry_display_name: Option<String>,
    /// The registry's catalog description, written and cleared by the same call, for the
    /// same reason [`Self::registry_display_name`] is.
    pub registry_description: Option<String>,
    /// The logo payload the registry catalog currently publishes, which is the asset
    /// [`RegistryCatalogData::logo_url`] names, or `None` while the record names none.
    ///
    /// `logoImageBlob` is an INPUT-only member here exactly as it is on a repository's
    /// catalog, so these bytes are observable only by fetching that URL — which is why the
    /// payload is kept rather than counted and dropped
    /// ([`logo_asset::REGISTRY_LOGO_SEGMENT`]).
    pub registry_logo: Option<StoredLogo>,
    /// The URL [`Self::registry_logo`] is published at, minted by the write that published
    /// the payload ([`logo_asset::registry_logo_url`]) so a read reports the address the
    /// asset is really served at rather than composing one of its own.
    pub registry_logo_url: Option<String>,
    /// In-flight layer uploads keyed by the `uploadId` `InitiateLayerUpload` minted, the
    /// handle `UploadLayerPart` and `CompleteLayerUpload` address an upload by.
    pub uploads: BTreeMap<String, LayerUpload>,
    /// The address this emulator serves the published logo assets at, and the handle that
    /// keeps it open ([`logo_socket`]) — `None` until a catalog write has published a logo
    /// payload, there being nothing to fetch before then. ONE socket serves every
    /// repository's asset, and it is never replaced, so a `logoUrl` a client is holding
    /// keeps naming the address that serves it.
    pub logo_socket: Option<LogoAssetSocket>,
    /// The address this emulator serves the gallery's registry API at, and the handle that
    /// keeps it open ([`gallery_socket`]) — `None` until the first call that PUBLISHES an
    /// address has opened it. ONE socket serves the whole registry, because a request names the
    /// repository by its path, and it is never replaced, so a `repositoryUri` a client is
    /// holding keeps naming the address that serves it.
    pub gallery_socket: Option<GallerySocket>,
    /// The `docker login` credentials this registry has ISSUED, keyed by the content digest
    /// of each password ([`gallery_credentials`]), so the token endpoint can tell a
    /// credential this registry minted from any other value without holding the secret.
    ///
    /// BOUNDED like every other caller-driven collection in this store, for the reason given at
    /// [`MAX_REPOSITORIES`]: at most [`gallery_credentials::MAX_GALLERY_CREDENTIALS`] entries,
    /// with every issue first dropping what the clock has expired
    /// ([`Self::reclaim_expired_gallery_credentials`]) and then forgetting the oldest issue
    /// rather than growing past the cap — which costs that token its data-plane access and
    /// nothing else.
    pub gallery_credentials: BTreeMap<String, gallery_credentials::GalleryCredential>,
    /// The bearer tokens this registry's token endpoint has MINTED, keyed by the content
    /// digest of each token ([`gallery_credentials`]) — the credential the registry API
    /// itself takes, which a client fetches from the realm a `401` challenge names.
    ///
    /// Bounded the same way, at [`gallery_credentials::MAX_GALLERY_TOKENS`]: the token
    /// endpoint reclaims what the clock has expired before it mints
    /// ([`Self::reclaim_expired_gallery_tokens`]) and refuses with the registry API's
    /// `TOOMANYREQUESTS` once the ledger is full, so a client that does nothing but fetch
    /// tokens cannot grow this map for the life of the process
    /// (`gallery_plane::answer`'s token endpoint).
    pub gallery_tokens: BTreeMap<String, gallery_credentials::GalleryToken>,
}

impl Default for ComAmazonawsEcrpublicSpencerfrontendserviceState {
    fn default() -> Self {
        Self {
            registry_id: ::engine::EMULATOR_ACCOUNT_ID.to_string(),
            registry_alias: default_registry_alias(::engine::EMULATOR_ACCOUNT_ID),
            premium_vendor_standing: REGISTRY_VERIFIED,
            repositories: BTreeMap::new(),
            repositories_created: 0,
            registry_display_name: None,
            registry_description: None,
            registry_logo: None,
            registry_logo_url: None,
            uploads: BTreeMap::new(),
            logo_socket: None,
            gallery_socket: None,
            gallery_credentials: BTreeMap::new(),
            gallery_tokens: BTreeMap::new(),
        }
    }
}

impl ComAmazonawsEcrpublicSpencerfrontendserviceState {
    /// The ARN a repository of this registry carries ([`repository_arn`]).
    pub fn repository_arn(&self, repository_name: &str) -> String {
        repository_arn(repository_name)
    }

    /// The ARN of the registry itself.
    ///
    /// `Registry$registryArn` is "the Amazon Resource Name (ARN) of the public registry",
    /// and ECR Public is a partition-wide service, so — exactly as for a repository ARN —
    /// the region segment is empty and the account segment is the registry id, which is
    /// also the registry resource's own name.
    pub fn registry_arn(&self) -> String {
        ::engine::emulator_arn(ARN_NAMESPACE, "", &format!("registry/{}", self.registry_id))
    }

    /// The URI of the registry, on the authority this gallery is published at (composed by
    /// [`published_gallery_authority`] — the universal prefix over the address this emulator
    /// answers the gallery's registry API at): `Registry$registryUri` documents it as "a
    /// universal prefix and the registry alias", so it is that authority scoped by this
    /// registry's own alias — which is the `repositoryUri` form without the trailing
    /// repository segment.
    pub fn registry_uri(&self, gallery_authority: &str) -> String {
        registry_address::registry_uri(gallery_authority, &self.registry_alias)
    }

    /// The `docker pull`-able URI of a repository: this registry's URI
    /// ([`Self::registry_uri`]), then the repository name.
    pub fn repository_uri(&self, gallery_authority: &str, repository_name: &str) -> String {
        registry_address::repository_uri(&self.registry_uri(gallery_authority), repository_name)
    }

    /// The repositories this registry holds in the order they were CREATED — oldest first —
    /// each beside the key a page of them resumes after ([`listing_order_key`] of
    /// [`StoredRepository::created_sequence`]).
    ///
    /// The ONE order `DescribeRepositories` reports "a list of repository objects" in, filtered
    /// or not: `RepositoryList` carries no ordering of its own in the model, and the catalogue
    /// a client reads back is the one it built, so a client that created repositories in some
    /// order and then enumerates them correlates element by element with what it did. The
    /// sequence numbers are strictly increasing and never reused, so the key naming the last
    /// entry of a page resumes exactly after it however the registry changes in between.
    pub fn repositories_in_creation_order(&self) -> Vec<(String, &StoredRepository)> {
        let mut ordered: Vec<&StoredRepository> = self.repositories.values().collect();
        ordered.sort_by_key(|repository| repository.created_sequence);
        ordered
            .into_iter()
            .map(|repository| (listing_order_key(repository.created_sequence), repository))
            .collect()
    }

    /// The PREMIUM repositories this registry holds, in the order they were CREATED —
    /// oldest first — each beside the key a page of them resumes after
    /// ([`premium_listing_order_key`] of [`StoredRepository::created_sequence`]).
    ///
    /// A repository is addressed by name AND tier here ([`Self::repository_in`]), so the
    /// listing `DescribePremiumRepositories` walks is the premium half of this registry
    /// alone: a free repository is reported by the free tier's own reader and never by this
    /// one. The order and the key are the free listing's ([`Self::repositories_in_creation_order`]),
    /// for the same reason, and the key carries this listing's own scope so a cursor one
    /// listing minted is never read as a page of the other.
    pub fn premium_repositories_in_creation_order(&self) -> Vec<(String, &StoredRepository)> {
        let mut ordered: Vec<&StoredRepository> = self
            .repositories
            .values()
            .filter(|repository| repository.repository_type == PREMIUM_REPOSITORY_TYPE)
            .collect();
        ordered.sort_by_key(|repository| repository.created_sequence);
        ordered
            .into_iter()
            .map(|repository| {
                (
                    premium_listing_order_key(repository.created_sequence),
                    repository,
                )
            })
            .collect()
    }

    /// This registry's catalog metadata as the modelled `RegistryCatalogData` shape: what
    /// `GetRegistryCatalogData` reports and `PutRegistryCatalogData` answers with after a
    /// write. There is exactly one per registry, so both operations project this one
    /// stored record.
    pub fn registry_catalog_data(&self) -> RegistryCatalogData {
        RegistryCatalogData {
            display_name: self.registry_display_name.clone(),
            description: self.registry_description.clone(),
            logo_url: self.registry_logo_url.clone(),
        }
    }

    /// How many layer bytes every in-flight upload holds between them, which is what
    /// [`MAX_IN_FLIGHT_LAYER_BYTES`] bounds.
    pub fn in_flight_layer_bytes(&self) -> usize {
        self.uploads
            .values()
            .map(|upload| upload.received.len())
            .sum()
    }

    /// How many layer bytes every repository of this registry RETAINS between them, which is
    /// what [`MAX_STORED_LAYER_BYTES`] bounds ([`layer_storage`]).
    ///
    /// Counted over the content itself rather than kept beside it, so the figure a ceiling is
    /// measured against cannot drift from what this process holds.
    pub fn retained_layer_bytes(&self) -> usize {
        self.repositories
            .values()
            .map(StoredRepository::retained_layer_bytes)
            .sum()
    }

    /// The logo payload `asset_id` of `repository_name` in the registry `registry_id`
    /// names, or `None` when this registry holds no such asset — a registry that is not
    /// this one, an unknown repository, a repository with no logo, or an asset id the
    /// repository's current logo is not.
    ///
    /// The registry's OWN catalog logo is published on the same plane, under the one
    /// segment no repository can be named by ([`logo_asset::REGISTRY_LOGO_SEGMENT`]), so a
    /// path carrying that segment resolves to the registry's payload and every other path
    /// to a repository's.
    ///
    /// The registry is part of the lookup rather than assumed: the fetch of a logo carries
    /// no credential of its own (AWS serves a gallery logo anonymously), so the scope the
    /// asset is read in is the one the URL this service minted named, and a path naming
    /// another registry resolves to nothing rather than to this registry's asset.
    ///
    /// A pure read: the route that serves a logo resolves the asset through this, so the
    /// bytes it answers are the ones a catalog write stored.
    pub fn logo_asset(
        &self,
        registry_id: &str,
        repository_name: &str,
        asset_id: &str,
    ) -> Option<&StoredLogo> {
        if registry_id != self.registry_id {
            return None;
        }
        if repository_name == logo_asset::REGISTRY_LOGO_SEGMENT {
            return self
                .registry_logo
                .as_ref()
                .filter(|logo| logo.asset_id == asset_id);
        }
        self.repository_by_name(repository_name)?
            .logo
            .as_ref()
            .filter(|logo| logo.asset_id == asset_id)
    }

    /// Whether `registry_id` — a request's `registryId`, which the model lets be either
    /// an account id or a registry alias — names this registry.
    ///
    /// This leniency belongs to the `registryId` REQUEST MEMBER only: an ARN's account
    /// segment is an account id, so [`Self::repository_by_arn`] compares that segment
    /// against this registry's id and not against its alias.
    pub fn is_this_registry(&self, registry_id: &str) -> bool {
        registry_id == self.registry_id || registry_id == self.registry_alias
    }

    /// The repository `repository_name` names IN THE TIER `repository_type`, or `None`
    /// when this registry holds no such repository in that tier.
    ///
    /// A public registry holds free and premium repositories under the same names — "you
    /// can give a premium repository the same name as a free repository in the same
    /// registry" — so a repository is addressed by name AND tier ([`RepositoryKey`]), and a
    /// request's `repositoryType` ([`selected_repository_type`]) is what picks between them. A
    /// name this registry holds in the other tier answers nothing here, exactly as a name it
    /// never held: the repository the request asked for does not exist.
    pub fn repository_in(
        &self,
        repository_name: &str,
        repository_type: &str,
    ) -> Option<&StoredRepository> {
        self.repositories
            .get(&repository_key(repository_name, repository_type))
    }

    /// [`Self::repository_in`], for a caller that writes to the repository it resolves.
    pub fn repository_in_mut(
        &mut self,
        repository_name: &str,
        repository_type: &str,
    ) -> Option<&mut StoredRepository> {
        self.repositories
            .get_mut(&repository_key(repository_name, repository_type))
    }

    /// The repository a request that named NO tier addressed: the one this registry holds
    /// under `repository_name` in the tier a request that selects none resolves to
    /// ([`DEFAULT_REPOSITORY_TYPE`], which is what every tier-selecting member defaults to),
    /// and otherwise the one it holds under that name in the premium tier.
    ///
    /// An operation whose input carries no `repositoryType` serves the FREE tier — the premium
    /// tier has its own operation for each of them (the catalog legs, the policy legs, the
    /// describe and the delete) — so the free repository of that name is the one such a request
    /// asked for whenever this registry holds one. The premium fallback is what keeps a name
    /// this registry holds in that tier ALONE resolving for the planes that carry no tier at
    /// all: the gallery's own registry API addresses a repository by its path
    /// ([`gallery_pull`]), and a repository policy is evaluated for whichever repository a
    /// name reaches ([`authorization`]).
    pub fn repository_by_name(&self, repository_name: &str) -> Option<&StoredRepository> {
        self.repository_in(repository_name, DEFAULT_REPOSITORY_TYPE)
            .or_else(|| self.repository_in(repository_name, PREMIUM_REPOSITORY_TYPE))
    }

    /// [`Self::repository_by_name`], for a caller that writes to the repository it resolves.
    pub fn repository_by_name_mut(
        &mut self,
        repository_name: &str,
    ) -> Option<&mut StoredRepository> {
        // Which tier answers is decided before the mutable borrow is taken, so the two
        // resolutions cannot disagree and only one borrow is held.
        let tier = self.tier_holding(repository_name)?;
        self.repository_in_mut(repository_name, &tier)
    }

    /// The tier [`Self::repository_by_name`] resolves `repository_name` in, or `None` when
    /// this registry holds no repository of that name in either tier.
    pub fn tier_holding(&self, repository_name: &str) -> Option<String> {
        self.repository_by_name(repository_name)
            .map(|repository| repository.repository_type.clone())
    }

    /// Whether this registry holds a repository under `repository_name` in EITHER tier.
    pub fn holds_repository_name(&self, repository_name: &str) -> bool {
        self.repository_by_name(repository_name).is_some()
    }

    /// Whether this registry holds a repository under `repository_name` in `repository_type`.
    pub fn holds_repository_in(&self, repository_name: &str, repository_type: &str) -> bool {
        self.repository_in(repository_name, repository_type)
            .is_some()
    }

    /// Put `repository` into this registry, under the pair that addresses it
    /// ([`RepositoryKey`]): its own name and the tier the create that built it conferred.
    pub fn insert_repository(&mut self, repository: StoredRepository) {
        self.repositories.insert(
            repository_key(&repository.name, &repository.repository_type),
            repository,
        );
    }

    /// What `RepositoryAlreadyExistsException` states for a name this registry already holds:
    /// the name the create asked for and the registry it is already held in, which is the
    /// pair the modelled description names ("the specified repository already exists in the
    /// specified registry").
    ///
    /// One clause for BOTH creates, because it is one rule: a name this registry holds is
    /// taken, and a create of either tier is told so the same way.
    pub fn repository_already_exists_message(&self, repository_name: &str) -> String {
        format!(
            "The repository with name '{repository_name}' already exists in the registry with \
             id '{}'",
            self.registry_id
        )
    }

    /// What `RepositoryNotEmptyException` states for a repository a caller asked to delete
    /// while it still holds images: the repository and the registry the caller asked about,
    /// and nothing else — how many images remain is state the caller did not ask for.
    ///
    /// One clause for both deletes, because it is one rule: a repository that still contains
    /// images is deleted only when the caller said so, and the free tier is the only one with
    /// a way to say it ("for a free repository, you can also delete the repository and its
    /// images with the `force` parameter of `DeleteRepository`. `DeletePremiumRepository`
    /// doesn't support `force`" — `smithy_query(query="shape",
    /// shape="RepositoryNotEmptyException")`).
    pub fn repository_not_empty_message(&self, repository_name: &str) -> String {
        format!(
            "The repository with name '{repository_name}' in registry with id '{}' cannot be \
             deleted because it still contains images",
            self.registry_id
        )
    }

    /// Take the repository `repository_name` names in the tier `repository_type` out of this
    /// registry, answering the record that was removed, or `None` when this registry holds no
    /// such repository in that tier ([`Self::repository_in`]).
    ///
    /// The association the repository was in goes with it: "a repository can have only one
    /// associated repository" and the association is a fact about the PAIR, so both records
    /// carry the end naming the other ([`StoredRepository::associated_repository`]) and a
    /// repository that has left the registry holds none. Clearing the partner's end here is
    /// what keeps a later reader of that partner from being told about an association with a
    /// repository this registry no longer holds — the same pairing
    /// `DisassociateRepositories` keeps in step when it breaks an association on purpose.
    pub fn remove_repository_in(
        &mut self,
        repository_name: &str,
        repository_type: &str,
    ) -> Option<StoredRepository> {
        let removed = self
            .repositories
            .remove(&repository_key(repository_name, repository_type))?;
        if let Some(end) = &removed.associated_repository {
            if let Some(partner) = self
                .repositories
                .get_mut(&repository_key(&end.name, &end.repository_type))
            {
                if partner.associated_with(repository_name, &removed.repository_type) {
                    partner.associated_repository = None;
                }
            }
        }
        Some(removed)
    }

    /// Take the repository `repository_name` names out of this registry, in the tier a request
    /// that named none addressed ([`Self::repository_by_name`]), answering the record that was
    /// removed or `None` when this registry holds no repository of that name.
    pub fn remove_repository(&mut self, repository_name: &str) -> Option<StoredRepository> {
        let tier = self.tier_holding(repository_name)?;
        self.remove_repository_in(repository_name, &tier)
    }

    /// What `RepositoryNotFoundException` states for a name this registry does not hold:
    /// the name asked for and the registry it was looked for in, which is the pair the
    /// modelled description names ("Check the spelling of the specified repository and
    /// ensure that you're performing operations on the correct registry").
    pub fn repository_not_found_message(&self, repository_name: &str) -> String {
        self.repository_not_found_in(repository_name, None)
    }

    /// [`Self::repository_not_found_message`] for a request that named the registry it
    /// looked in.
    ///
    /// The registry the message names is the one the look-up was MADE in: this registry
    /// when the request named it (by account id or by alias) or named none at all, and
    /// otherwise the `registryId` the request asked about verbatim — that registry is the
    /// one holding no such repository, and nothing resolved it to another spelling.
    pub fn repository_not_found_in(
        &self,
        repository_name: &str,
        requested_registry: Option<&str>,
    ) -> String {
        let looked_in = match requested_registry {
            Some(requested) if !self.is_this_registry(requested) => requested,
            _ => self.registry_id.as_str(),
        };
        format!(
            "The repository with name '{repository_name}' does not exist in the registry \
             with id '{looked_in}'"
        )
    }

    /// Whether a repository can be looked up in the registry a request's `registryId`
    /// names: this registry, named by account id or by alias
    /// ([`Self::is_this_registry`]), or no registry at all — "if you do not specify a
    /// registry, the default public registry is assumed" (`registryId`).
    ///
    /// `registryId` targets `RegistryIdOrAlias`, which the model constrains by length
    /// alone, so every value that length admits is well-formed input. It says WHERE a
    /// repository is looked for rather than stating a parameter to validate: a registry
    /// this service does not serve holds no repository of any name here, so a request
    /// naming one resolves to nothing and is answered by the operation's repository-level
    /// miss ([`Self::repository_not_found_in`]).
    pub fn serves_requested_registry(&self, requested_registry: Option<&str>) -> bool {
        requested_registry.is_none_or(|requested| self.is_this_registry(requested))
    }

    /// The repository a `resourceArn` names, or why nothing stored answers to it.
    ///
    /// The ARN is parsed by [`parse_repository_arn`] and then resolved against this
    /// registry: it must agree with the ARN this registry mints for that repository
    /// ([`Self::repository_arn`]) on partition, account and name, so an ARN naming
    /// another partition or another registry names no repository here — the same
    /// not-found answer as a name this registry never held ("ensure that you're
    /// performing operations on the correct registry",
    /// `RepositoryNotFoundException$message`). The region segment is not compared:
    /// ECR Public is partition-wide, so the ARNs it mints carry none and a caller that
    /// supplies one still names the same resource.
    pub fn repository_by_arn(
        &self,
        resource_arn: &str,
    ) -> Result<&StoredRepository, ResourceArnProblem> {
        let name = self.repository_name_by_arn(resource_arn)?;
        self.repository_by_name(&name)
            .ok_or_else(|| self.arn_not_found(&name))
    }

    /// The repository a `resourceArn` names, for a caller that writes to it; the same
    /// resolution [`Self::repository_by_arn`] makes for a caller that reads it.
    pub fn repository_by_arn_mut(
        &mut self,
        resource_arn: &str,
    ) -> Result<&mut StoredRepository, ResourceArnProblem> {
        let name = self.repository_name_by_arn(resource_arn)?;
        let absent = self.arn_not_found(&name);
        self.repository_by_name_mut(&name).ok_or(absent)
    }

    /// The NAME of the repository a `resourceArn` names: the one resolution both
    /// [`Self::repository_by_arn`] and [`Self::repository_by_arn_mut`] are built on, so a
    /// reader and a writer never disagree about which repository an ARN names.
    pub fn repository_name_by_arn(
        &self,
        resource_arn: &str,
    ) -> Result<String, ResourceArnProblem> {
        let arn = parse_repository_arn(resource_arn)?;
        // The ARN this registry mints for the same name, so neither the partition nor
        // the account id is written out here: both come from `engine::emulator_arn`.
        let minted = parse_repository_arn(&self.repository_arn(&arn.name))
            .map_err(|_| self.arn_not_found(&arn.name))?;
        if arn.partition != minted.partition || arn.registry_id != minted.registry_id {
            return Err(self.arn_not_found(&arn.name));
        }
        if !self.holds_repository_name(&arn.name) {
            return Err(self.arn_not_found(&arn.name));
        }
        Ok(arn.name)
    }

    /// What a tagging call is told about a `resourceArn` no repository of this registry
    /// answers to: the name asked for and the registry it was looked for in
    /// ([`Self::repository_not_found_message`]).
    fn arn_not_found(&self, repository_name: &str) -> ResourceArnProblem {
        ResourceArnProblem::RepositoryNotFound(self.repository_not_found_message(repository_name))
    }
}

/// Why a `resourceArn` names no repository of this registry.
///
/// The two variants are the two modelled refusals every tagging operation declares:
/// a string that is not a well-formed ECR Public repository ARN is an
/// `InvalidParameterException`, while a well-formed one naming a repository (or a
/// registry) this emulator does not hold is a `RepositoryNotFoundException`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceArnProblem {
    /// Not a well-formed ECR Public repository ARN; carries the message that names
    /// the offending member and the constraint it failed.
    Malformed(String),
    /// Well-formed, but nothing stored answers to it.
    RepositoryNotFound(String),
}

/// The ARN a repository of this registry carries.
///
/// ECR Public is a global (partition-wide) service, so the region segment is empty; the
/// account segment is the registry id, which is this account's id
/// (`engine::emulator_arn`). The ONE place a repository ARN is minted: the reporting
/// operations read the ARN stored on the repository, and the authorization gate
/// ([`authorization::repository_resource`]) builds the one a decision is made about for a
/// repository that may not exist yet, so neither can spell it differently.
pub fn repository_arn(repository_name: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, "", &format!("repository/{repository_name}"))
}

/// The ARN a PREMIUM repository of this registry carries.
///
/// The two tiers are two resource types rather than one: a premium repository's ARN "has the
/// format `arn:aws:ecr-public::012345678910:premium-repository/repository-name`"
/// (`smithy_query(query="shape", shape="PremiumRepository")`, member `repositoryArn`), while
/// a free repository's carries the `repository` resource type ([`repository_arn`]) — which is
/// what keeps the two ARNs of one NAME apart, a registry holding a repository of that name in
/// each tier. Minted from the same account contract as every other ARN this service reports
/// (`engine::emulator_arn`), so only the resource type differs.
pub fn premium_repository_arn(repository_name: &str) -> String {
    ::engine::emulator_arn(
        ARN_NAMESPACE,
        "",
        &format!("premium-repository/{repository_name}"),
    )
}

/// The PARTITION the ARNs this service mints are written in: the partition field of the ARN
/// [`repository_arn`] builds (`engine::emulator_arn`), read back through this module's own
/// reading of such an ARN ([`parse_repository_arn`]) rather than spelled a second time here.
///
/// It is what decides which partition's public gallery this registry publishes itself in
/// ([`registry_address::published_gallery_zone`]), so the authority a client reads out of a
/// published URI and the ARNs reported beside it name one partition. An empty answer means no
/// ARN this service mints carries a partition the reading recognises, which the publishing side
/// reads as the commercial partition's gallery.
pub fn minted_arn_partition() -> String {
    // Which repository an ARN names says nothing about its partition, so any name the modelled
    // pattern admits stands in for one.
    parse_repository_arn(&repository_arn("gallery"))
        .map(|arn| arn.partition)
        .unwrap_or_default()
}

/// The registry and repository a well-formed ECR Public repository ARN names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepositoryArn {
    /// The ARN's partition segment (`aws` and its siblings).
    pub partition: String,
    /// The ARN's account segment, which for this service is the registry id.
    pub registry_id: String,
    /// The repository name, which may itself carry `/` separators (a namespaced
    /// repository such as `team/app`), as `RepositoryName`'s modelled pattern
    /// `^(?:[a-z0-9]+(?:[._-][a-z0-9]+)*/)*[a-z0-9]+(?:[._-][a-z0-9]+)*$` admits.
    pub name: String,
}

/// What the service tells a caller whose `resourceArn` is not a well-formed ECR Public
/// repository ARN: the parameter-constraint form the real service answers with, naming
/// the member and the constraint it failed (`InvalidParameterException`: "the specified
/// parameter is invalid; review the available parameters for the API request").
pub const INVALID_ARN_MESSAGE: &str =
    "Invalid parameter at 'resourceArn' failed to satisfy constraint: 'Invalid ARN'";

/// Parse `resource_arn` as the ARN of an ECR Public repository.
///
/// `ListTagsForResource$resourceArn` documents that "currently, the supported resource
/// is an Amazon ECR Public repository", so the only string this accepts is the six-field
/// ARN form `arn:<partition>:ecr-public:<region>:<account>:repository/<name>` — the
/// general ARN syntax with this service's namespace and the `repository` resource type.
/// Every other string fails the one `resourceArn` constraint, so they all share
/// [`INVALID_ARN_MESSAGE`].
///
/// The region segment is left free: ECR Public is partition-wide, so the ARNs it mints
/// carry none, but a caller that supplies one still names the same resource.
pub fn parse_repository_arn(resource_arn: &str) -> Result<RepositoryArn, ResourceArnProblem> {
    // The resource segment may itself contain `:`, so only the first five fields are
    // split off; everything after the fifth colon is the resource.
    let fields: Vec<&str> = resource_arn.splitn(6, ':').collect();
    let malformed = || {
        Err(ResourceArnProblem::Malformed(
            INVALID_ARN_MESSAGE.to_string(),
        ))
    };
    let [arn, partition, service, _region, account, resource] = fields[..] else {
        return malformed();
    };
    if arn != "arn" || partition.is_empty() || service != ARN_NAMESPACE || account.is_empty() {
        return malformed();
    }
    // A repository name may itself carry `/` separators (`team/app`), so everything
    // after the resource type is the name.
    let Some(name) = resource.strip_prefix("repository/").filter(|n| !n.is_empty()) else {
        return malformed();
    };
    Ok(RepositoryArn {
        partition: partition.to_string(),
        registry_id: account.to_string(),
        name: name.to_string(),
    })
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsEcrpublicSpencerfrontendserviceState>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsEcrpublicSpencerfrontendserviceState>)
}

/// The `sha256:<hex>` digest of a manifest, which is an image's identity in a registry.
///
/// `ImageDetail$imageDigest` documents it as "the `sha256` digest of the image
/// manifest", so it is computed over the manifest bytes exactly as pushed.
pub fn manifest_digest(manifest: &str) -> String {
    content_digest(manifest.as_bytes())
}

/// A fresh `uploadId` for a layer upload this registry opens, in the UUID form
/// `InitiateLayerUpload` reports one in (`UploadId`, `^[a-zA-Z0-9-_]+$`).
///
/// The digits are the leading 16 bytes of a SHA-256 — through the crate's existing `sha2`
/// dependency, the same one that digests a manifest — over three inputs: a per-process random
/// seed from the standard library's `RandomState` (the OS-seeded randomness `HashMap` uses), a
/// monotonically increasing counter, and the clock. The seed keeps two processes apart and the
/// counter keeps two uploads of one process apart even if the clock does not advance, so no two
/// uploads share an id. Nothing in it is derived from the request.
///
/// THE ONE minter: the control plane's `InitiateLayerUpload` and the registry API's own blob
/// upload session ([`gallery_plane`]) open the same kind of upload, so the id a client is handed
/// is minted the same way whichever endpoint opened it.
pub fn new_upload_id() -> String {
    use ::std::hash::{BuildHasher as _, Hasher as _};

    static MINTED: ::std::sync::atomic::AtomicU64 = ::std::sync::atomic::AtomicU64::new(0);

    let counter = MINTED.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed);
    let mut seeder = ::std::collections::hash_map::RandomState::new().build_hasher();
    seeder.write_u64(counter);
    let nanos = ::std::time::SystemTime::now()
        .duration_since(::std::time::UNIX_EPOCH)
        .map_or(0, |since_epoch| since_epoch.as_nanos());

    let mut digest = Sha256::new();
    digest.update(seeder.finish().to_be_bytes());
    digest.update(counter.to_be_bytes());
    digest.update(nanos.to_be_bytes());
    let hex = hex::encode(&digest.finalize()[..16]);

    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

/// The `sha256:<hex>` digest of `bytes` — the one form this registry addresses CONTENT by,
/// whatever the content is.
///
/// A manifest is addressed by it ([`manifest_digest`]), a layer blob is ([`layer_digest`]), and
/// a secret this registry issued is recorded under it
/// ([`gallery_credentials::gallery_secret_key`]) so the registry can recognise a presented
/// value without holding what it handed out.
pub fn content_digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

/// The `sha256:<hex>` digest of the bytes a layer upload carried, which is a layer's
/// identity in a registry.
///
/// `CompleteLayerUpload$layerDigest` and `Layer$layerDigest` are both "the `sha256`
/// digest of the image layer", so it is computed over the uploaded bytes themselves —
/// the same derivation [`manifest_digest`] makes over a manifest document, over a blob
/// rather than text.
pub fn layer_digest(layer: &[u8]) -> String {
    content_digest(layer)
}

/// `candidate` under the spelling a layer digest is stored and compared by: the hex half
/// lower-cased, the algorithm half verbatim.
///
/// Hex is a case-insensitive rendering of the same bytes — the modelled `LayerDigest`
/// pattern admits either case for the digits (`^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$`) — so two
/// spellings of one digest resolve to one layer. The algorithm half is NOT case-folded: an
/// OCI digest's algorithm is a token, so a differently cased token names a different
/// algorithm rather than the same one.
pub fn canonical_layer_digest(candidate: &str) -> String {
    match candidate.split_once(':') {
        Some((algorithm, hex)) => format!("{algorithm}:{}", hex.to_ascii_lowercase()),
        None => candidate.to_string(),
    }
}

/// Whether `candidate` has the form the model gives a layer digest: `<algorithm>:<hex>`,
/// as `LayerDigest`'s pattern `^[a-zA-Z0-9-_+.]+:[a-fA-F0-9]+$` spells it
/// (`smithy_query(query="shape", shape="LayerDigest")`).
///
/// `BatchCheckLayerAvailability` takes its digests as `BatchedOperationLayerDigest`,
/// which carries a length bound and NO pattern, so a digest that is not of this form
/// reaches the handler and is what the modelled `InvalidLayerDigest` failure code is
/// for. Both halves are checked here rather than with a regular expression: the
/// expression has no alternation or repetition beyond one split, so the split is the
/// rule.
pub fn is_layer_digest_form(candidate: &str) -> bool {
    let Some((algorithm, hex)) = candidate.split_once(':') else {
        return false;
    };
    !algorithm.is_empty()
        && algorithm
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '.'))
        && !hex.is_empty()
        && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// The algorithm a layer digest is taken over, as the model states it: `Layer$layerDigest`
/// and `CompleteLayerUpload$layerDigest` are both "the `sha256` digest of the image layer",
/// so a layer of a repository is addressed by a SHA-256 content digest and by nothing else.
const LAYER_DIGEST_ALGORITHM: &str = "sha256";

/// How many hex characters a digest of [`LAYER_DIGEST_ALGORITHM`] is written in: SHA-256 is
/// 32 bytes, so 64 — the length of every digest this registry stores a layer under
/// ([`layer_digest`]).
const LAYER_DIGEST_HEX_LENGTH: usize = 64;

/// Whether `candidate` ADDRESSES a layer: a content digest of the algorithm layers are
/// addressed by ([`LAYER_DIGEST_ALGORITHM`]), written in that algorithm's full hex length
/// ([`LAYER_DIGEST_HEX_LENGTH`]), in either case.
///
/// Stricter than the shape the model's `LayerDigest` pattern admits
/// ([`is_layer_digest_form`]), which bounds neither the algorithm nor the digest's length:
/// a value of that shape whose hex half is not one `sha256` digest long names no content, so
/// it cannot be the digest of any layer a repository could hold, and an operation whose
/// digests arrive as `BatchedOperationLayerDigest` (no pattern at all) has to decide that
/// for itself.
pub fn addresses_a_layer(candidate: &str) -> bool {
    match candidate.split_once(':') {
        Some((algorithm, hex)) => {
            algorithm == LAYER_DIGEST_ALGORITHM
                && hex.len() == LAYER_DIGEST_HEX_LENGTH
                && hex.chars().all(|character| character.is_ascii_hexdigit())
        }
        None => false,
    }
}

/// The document a member whose content the model documents as JSON carries — an image
/// manifest (`ImageManifest`: "The image manifest that corresponds to the image to be
/// uploaded"), a repository policy (`RepositoryPolicyText`: "The policy text will be in
/// JSON format") — parsed BEFORE anything is stored.
///
/// `Err` carries the `InvalidParameterException` message ECR Public fills from the
/// request for a body that is not parseable JSON: the member at fault and the rule it
/// failed, and never the rejected body itself (a manifest is modelled up to 4 MiB).
/// `member` is the member as the service names it in that message.
pub fn json_document(member: &str, text: &str) -> Result<::serde_json::Value, String> {
    ::serde_json::from_str(text).map_err(|_| invalid_json_message(member))
}

/// The `InvalidParameterException` message ECR Public fills from the request for a member
/// whose content is not the JSON document that member has to carry — a body that does not
/// parse, and a manifest that does not satisfy the schema it declares itself to be.
///
/// This service states every refusal OF A DOCUMENT with this one clause: it names the
/// member at fault and that the content is not the document that member takes, so the two
/// manifest-level refusals (a body that is not JSON, and a document whose content is not
/// the schema it declares) read alike on the wire, as the recorded refusal does.
///
/// `member` is the member as the service names it in that message. The rejected content is
/// never part of it.
pub fn invalid_json_message(member: &str) -> String {
    format!("Invalid parameter at '{member}' failed to satisfy constraint: 'Invalid JSON syntax'")
}

/// The content member the schema a manifest media type names requires a document to carry.
///
/// A registry manifest declares its own schema in its `mediaType`, and each schema is
/// defined by where it lists its content: a manifest list / OCI image index lists other
/// manifests under `manifests`, an image manifest lists layer descriptors under `layers`,
/// and the Docker V2 Schema 1 form lists them under `fsLayers`. A media type this table
/// does not name declares no schema this registry knows, so nothing is required of the
/// document that carries it.
const MANIFEST_SCHEMA_MEMBERS: &[(&str, &str)] = &[
    (
        "application/vnd.docker.distribution.manifest.list.v2+json",
        "manifests",
    ),
    ("application/vnd.oci.image.index.v1+json", "manifests"),
    (
        "application/vnd.docker.distribution.manifest.v2+json",
        "layers",
    ),
    ("application/vnd.oci.image.manifest.v1+json", "layers"),
    (
        "application/vnd.docker.distribution.manifest.v1+json",
        "fsLayers",
    ),
    (
        "application/vnd.docker.distribution.manifest.v1+prettyjws",
        "fsLayers",
    ),
];

/// The media type under the spelling [`MANIFEST_SCHEMA_MEMBERS`] is keyed by: without the
/// parameters a media type may carry after a `;`, trimmed, and case-folded, because a
/// media type's type and subtype are case-insensitive.
fn media_type_key(media_type: &str) -> String {
    media_type
        .split(';')
        .next()
        .unwrap_or(media_type)
        .trim()
        .to_ascii_lowercase()
}

/// The `InvalidParameterException` message for a manifest that does not satisfy the schema
/// its own declared media type names, or `None` when the document and the schema agree.
///
/// A manifest is only a manifest of the kind it says it is: the registry is the only place
/// that consistency can be enforced, so a document declaring a schema while carrying no
/// content of that schema (an index media type over a document with no `manifests` array,
/// an image-manifest media type over a document with no layer array) is refused rather
/// than stored, and nothing is created for it. `media_type` is the type declared for the
/// document, which is the one the request declared and otherwise the document's own ("if
/// you push an image manifest that doesn't contain the mediaType field, you must specify
/// the imageManifestMediaType in the request", `PutImage$imageManifestMediaType`). A
/// document that declares no schema at all, or one this registry does not know, is left to
/// the content it carries.
///
/// `member` is the member the message names (`ImageManifest` for a pushed manifest).
pub fn manifest_schema_violation(
    member: &str,
    media_type: Option<&str>,
    document: &serde_json::Value,
) -> Option<String> {
    let declared = media_type_key(media_type?);
    let (_, required) = MANIFEST_SCHEMA_MEMBERS
        .iter()
        .find(|(media_type, _)| *media_type == declared)?;
    let carried = document
        .get(required)
        .is_some_and(::serde_json::Value::is_array);
    if carried {
        return None;
    }
    Some(invalid_json_message(member))
}

/// The blob digests an image manifest names: its config descriptor's, then each layer
/// descriptor's, as the document spelled them, each named once and in document order.
///
/// These are the blobs that have to be in the repository before the manifest that
/// references them can be stored ("when an image is pushed and all new image layers have
/// been uploaded, the PutImage API is called", `PutImage`), so this is what the push
/// resolves against the repository's completed layers. A descriptor that names no digest
/// points at no blob and so states nothing to resolve.
///
/// A manifest list names other MANIFESTS rather than blobs, and a list document carries
/// neither `config` nor `layers`, so it names no blob here: what it references is read by
/// [`manifest_content_of`] instead. A document that carries BOTH — a `layers` array beside
/// a `manifests` one — still names the blobs of its layer descriptors, so they are read:
/// what a document names is read from the members it actually carries, never skipped
/// because another member is present.
///
/// `None` for a document naming more layer descriptors than
/// [`MAX_MANIFEST_LAYER_ENTRIES`]: the count is the caller's, so the walk is bounded
/// before any per-entry work rather than after it, and a document past the bound is not
/// read in part — the push that carries it is refused instead.
pub fn manifest_blob_digests(document: &serde_json::Value) -> Option<Vec<String>> {
    let digest_of = |descriptor: &serde_json::Value| -> Option<String> {
        descriptor
            .get("digest")
            .and_then(serde_json::Value::as_str)
            .filter(|digest| !digest.is_empty())
            .map(ToString::to_string)
    };
    let layers = match document.get("layers").and_then(|l| l.as_array()) {
        Some(layers) if layers.len() > MAX_MANIFEST_LAYER_ENTRIES => return None,
        Some(layers) => layers.as_slice(),
        None => &[],
    };
    // Each blob is named once and in document order, so the order is kept in the `Vec`
    // while membership is decided by the set beside it: one descriptor costs one set
    // lookup, whatever the document's length.
    let mut named: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut push = |digest: Option<String>| {
        if let Some(digest) = digest {
            if seen.insert(digest.clone()) {
                named.push(digest);
            }
        }
    };
    push(document.get("config").and_then(digest_of));
    for layer in layers {
        push(digest_of(layer));
    }
    Some(named)
}

/// The most `layers[*]` descriptors this service reads from one image manifest.
///
/// A push commits a manifest over the blobs the repository holds, and a repository records
/// at most [`MAX_LAYERS_PER_REPOSITORY`] layers, so a document naming more layer
/// descriptors than that names blobs no repository of this registry could hold. The count
/// is caller-supplied and `imageManifest` is modelled `@length(1..4194304)`, so one
/// document could otherwise name hundreds of thousands of descriptors; this is the bound
/// that caps the work of reading one, the way [`MAX_MANIFEST_LIST_ENTRIES`] caps a
/// manifest list's.
pub const MAX_MANIFEST_LAYER_ENTRIES: usize = MAX_LAYERS_PER_REPOSITORY;

/// The `InvalidParameterException` message for a manifest naming more layer descriptors
/// than [`MAX_MANIFEST_LAYER_ENTRIES`].
///
/// The service's parameter template over the member at fault and the rule it failed, as
/// every refused parameter of this API is stated: here the rule is this registry's own
/// ceiling on how many layer descriptors it reads from one document, so the clause states
/// that count rather than the document's syntax.
pub fn manifest_layer_count_message(member: &str) -> String {
    format!(
        "Invalid parameter at '{member}' failed to satisfy constraint: 'Member must have \
         no more than {MAX_MANIFEST_LAYER_ENTRIES} layers'"
    )
}

/// One blob an image manifest references: the digest the descriptor names it by, and the
/// size that descriptor declares for it, if any.
///
/// The digest is kept beside the size because what a manifest does not state about a blob
/// the repository's own record of that blob does: a completed layer upload counted the
/// bytes, so [`StoredRepository::refresh_image_sizes`] can read a size the document left
/// out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestBlob {
    /// The digest the descriptor names, under the spelling layer digests are stored and
    /// compared by ([`canonical_layer_digest`]) so a read of the repository's layer record
    /// costs one lookup and no allocation; empty for a descriptor that names no blob at
    /// all.
    pub digest: String,
    /// The byte count the descriptor declares, or `None` when it declares none usable.
    pub size: Option<i64>,
}

/// What content a stored manifest document references.
///
/// A registry manifest is one of two things: an image manifest, which names the blobs of
/// one image — its config blob and its layer blobs — or a manifest list / OCI index, which
/// lists other manifests by digest. Anything else states the size of nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManifestContent {
    /// An image manifest: the DISTINCT blobs it references — its `config` descriptor, then
    /// each entry of `layers`, in document order.
    Blobs(Vec<ManifestBlob>),
    /// A manifest list or OCI index: the distinct digests of the manifests it
    /// references, in digest order.
    List(BTreeSet<String>),
    /// A document that references neither blobs nor manifests.
    Opaque,
}

/// Read a PARSED manifest document for the content it references.
///
/// The push path has already parsed the document (it reads the media types from it), so
/// this takes the `Value` rather than the text: one request parses one manifest once.
///
/// Both forms carry OCI content descriptors — a `mediaType`, a `digest` and a `size` —
/// under `config` and `layers` for an image manifest and under `manifests` for a list, so
/// this reads those members and nothing else. A document that carries none of them is
/// [`ManifestContent::Opaque`], and so is one that could not be parsed at all (the
/// caller has no `Value` to pass for it).
///
/// An image manifest's descriptors are read in document order, the `config` one first:
/// the config blob is content of the image exactly as a layer blob is
/// ([`StoredRepository::refresh_image_sizes`] totals them). They are DEDUPLICATED by
/// digest, under the spelling digests are compared by ([`canonical_layer_digest`]), because
/// one blob a manifest names twice — as its configuration and as its only layer, which is
/// what a minimal probe image does — is one blob in the repository and is counted once. A
/// descriptor that names no digest references nothing to deduplicate, so each one is kept.
///
/// A descriptor's `size` is the byte count of the blob it points at, so a value that is
/// absent, not an integer, or below zero states no size at all — the document is
/// caller-supplied, and nothing it says may be read as a byte count it did not give.
///
/// A list's digests are collected as a SET, so naming one child a thousand times costs
/// what naming it once costs; a document naming more than [`MAX_MANIFEST_LIST_ENTRIES`]
/// children, or more layer descriptors than [`MAX_MANIFEST_LAYER_ENTRIES`], is
/// [`ManifestContent::Opaque`] rather than read in part.
pub fn manifest_content_of(document: &serde_json::Value) -> ManifestContent {
    if let Some(manifests) = document.get("manifests").and_then(|m| m.as_array()) {
        if manifests.len() > MAX_MANIFEST_LIST_ENTRIES {
            return ManifestContent::Opaque;
        }
        return ManifestContent::List(
            manifests
                .iter()
                .filter_map(|descriptor| descriptor.get("digest"))
                .filter_map(serde_json::Value::as_str)
                .map(ToString::to_string)
                .collect(),
        );
    }
    let config = document.get("config");
    let layers = document.get("layers").and_then(|l| l.as_array());
    if config.is_none() && layers.is_none() {
        return ManifestContent::Opaque;
    }
    // The descriptor count is the caller's and `imageManifest` is modelled
    // `@length(1..4194304)`, so the walk is bounded before any per-descriptor work — the
    // same ceiling [`manifest_blob_digests`] refuses a push over, applied here too so
    // nothing past it is read or stored even when a document reaches this reader by
    // another path. A document naming more descriptors than this registry reads states no
    // size it reports, rather than being read in part.
    if layers.is_some_and(|layers| layers.len() > MAX_MANIFEST_LAYER_ENTRIES) {
        return ManifestContent::Opaque;
    }
    let descriptor_blob = |descriptor: &serde_json::Value| ManifestBlob {
        digest: descriptor
            .get("digest")
            .and_then(serde_json::Value::as_str)
            .map(canonical_layer_digest)
            .unwrap_or_default(),
        size: descriptor
            .get("size")
            .and_then(serde_json::Value::as_i64)
            .filter(|size| *size >= 0),
    };
    let layer_descriptors: &[serde_json::Value] = layers.map(Vec::as_slice).unwrap_or_default();
    let mut blobs: Vec<ManifestBlob> = config
        .map(descriptor_blob)
        .into_iter()
        .chain(layer_descriptors.iter().map(descriptor_blob))
        .collect();
    let mut named: BTreeSet<String> = BTreeSet::new();
    blobs.retain(|blob| blob.digest.is_empty() || named.insert(blob.digest.clone()));
    ManifestContent::Blobs(blobs)
}

/// The subject a stored manifest refers to, read from a PARSED manifest document.
///
/// `ImageDetail$subjectManifestDigest` is "the digest of the manifest that this image
/// refers to as its subject", which a registry manifest states in its own `subject`
/// descriptor — the member an artifact manifest carries to attach itself to another
/// manifest. The descriptor is read like every other content descriptor of the document
/// ([`manifest_content_of`]): its `digest`, under the spelling digests are compared by
/// ([`canonical_layer_digest`]), and only when it has the form a digest has
/// ([`is_layer_digest_form`]) — a document is caller-supplied, so a `subject` that names
/// no usable digest states no subject rather than one this registry reports back.
pub fn manifest_subject_digest(document: &serde_json::Value) -> Option<String> {
    document
        .get("subject")?
        .get("digest")?
        .as_str()
        .filter(|digest| is_layer_digest_form(digest))
        .map(canonical_layer_digest)
}

/// A `SystemTime` as a modelled timestamp: the same instant, stated to the resolution of
/// one whole millisecond.
///
/// The instants this service reports are stated to a resolution of one millisecond:
/// `Repository$createdAt` and `ImageDetail$imagePushedAt` are "the date and time, in
/// JavaScript date format" / "expressed in standard JavaScript date format", whose
/// resolution is the millisecond, and `AuthorizationData$expiresAt` is "the Unix time in
/// seconds and milliseconds when the authorization token expires". A `SystemTime` read
/// from the host clock carries nanoseconds, so the sub-millisecond part is dropped here,
/// in the ONE place a stored instant becomes a reported one — every timestamp member of
/// every response this service serves goes through it, so no answer states an instant more
/// precisely than this API does, whatever the clock it was read from offers.
///
/// The private-registry service states the same rule for its own instants
/// (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`'s
/// `state::reported_instant`).
pub fn as_timestamp(at: SystemTime) -> ::aws_smithy_types::DateTime {
    let millis_since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    ::aws_smithy_types::DateTime::from_millis(i64::try_from(millis_since_epoch).unwrap_or(i64::MAX))
}

/// The catalog record a repository ends up with, given the `RepositoryCatalogDataInput` a
/// request supplied: the document every reader reports, and the logo payload it names.
///
/// The two travel together because `logoUrl` is a statement ABOUT the payload: a record
/// that names an asset is only reportable while the registry holds that asset's bytes.
#[derive(Debug, Clone)]
pub struct CatalogRecord {
    /// The catalog document as every reader of this repository reports it.
    pub catalog_data: RepositoryCatalogData,
    /// The payload [`RepositoryCatalogData::logo_url`] names, or `None` when the record
    /// names no logo.
    pub logo: Option<StoredLogo>,
}

impl CatalogRecord {
    /// This record written OVER the one a repository already holds: every member the
    /// request's document CARRIES takes effect, and every member it omits keeps the value
    /// the repository already had.
    ///
    /// `PutRepositoryCatalogData` "creates or UPDATES the catalog data for a repository",
    /// and `RepositoryCatalogDataInput$logoImageBlob` is an INPUT-only member — no reader
    /// of this API reports the payload, only the `logoUrl` it is served at — so a caller
    /// has no way to read a stored logo back and send it again. A document that did not
    /// mention the logo could therefore never be written without destroying it, which is
    /// why an omitted member is not a statement that the member is now unset: it is the
    /// absence of a statement about it. A member written with an empty string or an empty
    /// list IS a statement, and replaces what was stored.
    ///
    /// `marketplaceCertified`, `badges` and `artifactTypes` are nothing an API caller
    /// states — none of them is a member of `RepositoryCatalogDataInput` — so they are
    /// carried over from the stored record rather than taken from either side's document.
    pub fn written_over(
        self,
        stored: &RepositoryCatalogData,
        stored_logo: Option<&StoredLogo>,
    ) -> Self {
        let written = self.catalog_data;
        Self {
            catalog_data: RepositoryCatalogData {
                description: written.description.or_else(|| stored.description.clone()),
                architectures: written
                    .architectures
                    .or_else(|| stored.architectures.clone()),
                operating_systems: written
                    .operating_systems
                    .or_else(|| stored.operating_systems.clone()),
                // The URL is a statement ABOUT the payload, so it travels with the payload:
                // a document that supplies no payload keeps the asset — and the URL that
                // names it — exactly as it was.
                logo_url: match self.logo.is_some() {
                    true => written.logo_url,
                    false => stored.logo_url.clone(),
                },
                about_text: written.about_text.or_else(|| stored.about_text.clone()),
                usage_text: written.usage_text.or_else(|| stored.usage_text.clone()),
                marketplace_certified: stored.marketplace_certified,
                categories: written.categories.or_else(|| stored.categories.clone()),
                badges: stored.badges.clone(),
                artifact_types: stored.artifact_types.clone(),
            },
            logo: self.logo.or_else(|| stored_logo.cloned()),
        }
    }
}

/// The catalog record a repository ends up with, given the `RepositoryCatalogDataInput` a
/// request supplied, the registry it is a repository of, and the base this emulator serves
/// the logo asset at ([`logo_socket::logo_asset_base`]).
///
/// Every text/list member passes through unchanged. `logoUrl` is documented as "the URL
/// that contains the logo that's associated with the repository", so it exists only once
/// a logo payload has been supplied, and names that payload on the address this emulator
/// serves the asset at ([`logo_asset::logo_url`]) — its last segment being the payload's
/// own digest, so the same logo always yields the same URL and a replacement always yields
/// a different one. `marketplaceCertified` is "whether the repository is certified by
/// Amazon Web Services Marketplace": it is neither required nor defaulted, and nothing a
/// caller of this API can do makes a certification statement about a repository, so it
/// stays unset and is absent from every response — `false` would claim the service had
/// decided the repository is not certified. `badges` ("the badges that apply to the
/// repository") is unset for the same reason: a badge is conferred outside this API, and
/// an empty list would claim the service had looked and found none apply.
///
/// `artifactTypes` is not written here either: it is "the types of artifacts that the
/// repository CONTAINS", so it follows what has been pushed rather than what a catalog
/// write said, and it is derived where the record is reported
/// ([`StoredRepository::reported_catalog_data`]).
pub fn catalog_record_of(
    registry_id: &str,
    repository_name: &str,
    input: Option<&RepositoryCatalogDataInput>,
    logo_asset_base: &str,
) -> CatalogRecord {
    let Some(input) = input else {
        return CatalogRecord {
            catalog_data: RepositoryCatalogData::default(),
            logo: None,
        };
    };
    let logo = logo_asset::logo_of(Some(input));
    CatalogRecord {
        catalog_data: RepositoryCatalogData {
            description: input.description.clone(),
            architectures: input.architectures.clone(),
            operating_systems: input.operating_systems.clone(),
            logo_url: logo.as_ref().map(|logo| {
                logo_url(
                    logo_asset_base,
                    registry_id,
                    repository_name,
                    &logo.asset_id,
                )
            }),
            about_text: input.about_text.clone(),
            usage_text: input.usage_text.clone(),
            marketplace_certified: None,
            categories: input.categories.clone(),
            badges: None,
            artifact_types: None,
        },
        logo,
    }
}

/// Why a request's `tags` cannot be applied to a repository.
///
/// Each variant is one of the modelled refusals every tagging operation declares, so a
/// handler maps a variant onto its own error enum rather than deciding for itself which
/// error a tag problem is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TagProblem {
    /// A tag this registry cannot store as a pair at all (one carrying no key), or a tag
    /// key no caller may write (one under the namespace AWS keeps for its own tags,
    /// [`RESERVED_TAG_KEY_PREFIX`]). Answered as `InvalidTagParameterException`.
    InvalidTagParameter(String),
    /// A write that would leave the repository carrying more than
    /// [`MAX_TAGS_PER_REPOSITORY`] tags. Answered as `TooManyTagsException`.
    TooManyTags(String),
}

impl TagProblem {
    /// The text the refusal carries.
    pub fn message(&self) -> &str {
        match self {
            Self::InvalidTagParameter(message) | Self::TooManyTags(message) => message,
        }
    }
}

/// What a caller is told about a tag key in the namespace AWS keeps for its own tags
/// ([`RESERVED_TAG_KEY_PREFIX`]): a tag under it belongs to the system rather than to the
/// caller, so neither writing one nor changing one is something an API caller may do.
///
/// The text is AWS's own for the `InvalidTagParameterException` class: entirely fixed, with
/// no variable part to fill, naming neither the offending key nor the caller — the refusal is
/// about the tag PARAMETERS the request carried.
pub const SYSTEM_TAG_KEY_MESSAGE: &str = "Tag parameters are invalid";

/// What the TAGGING API tells an ordinary caller that asks to write or remove a tag in the
/// namespace AWS keeps for its own tags ([`RESERVED_TAG_KEY_PREFIX`]).
///
/// A tag under that namespace belongs to the system, and only an AWS service principal
/// mutates one; the API caller is an end user, so the refusal states exactly that. Entirely
/// fixed text with no variable part — it names neither the offending key, nor the resource,
/// nor the caller.
///
/// A DIFFERENT refusal class from [`SYSTEM_TAG_KEY_MESSAGE`], which is what the repository
/// WRITERS state: there a reserved key is one more tag parameter the request may not carry,
/// while `TagResource`/`UntagResource` are asking to MUTATE a system tag.
pub const SYSTEM_TAG_MUTATION_MESSAGE: &str =
    "Caller is an end user and not allowed to mutate system tags";

/// What `TooManyTagsException` states for a write that would leave a repository over the
/// tag limit ([`MAX_TAGS_PER_REPOSITORY`]).
///
/// Fixed and request-independent, like [`SYSTEM_TAG_KEY_MESSAGE`]: it states that the
/// limit was passed and names neither the limit nor how far past it the request went, so
/// there is nothing in it to fill from the request.
pub const TOO_MANY_TAGS_MESSAGE: &str = "The number of tags exceeds the limit";

/// What a tagging WRITE is told about a `resourceArn` that is not a well-formed ECR
/// Public repository ARN: the parameter-constraint form this service words every refused
/// parameter in, naming `resourceArn` and the step that could not be completed.
///
/// The tag READ words the same member's refusal as [`INVALID_ARN_MESSAGE`]: the two paths
/// state the clause differently, so neither message is shared between them.
pub const UNPARSEABLE_ARN_MESSAGE: &str =
    "Invalid parameter at 'resourceArn' failed to satisfy constraint: 'Unable to parse ARN'";

/// The tags a request supplied, keyed by key, once every one of them is a tag a caller
/// may write.
///
/// A tag is a key-value pair whose key "acts like a category" (`Tag$Key`), so a pair with
/// no key is nothing this registry can store; a key in the namespace AWS keeps for its own
/// tags ([`RESERVED_TAG_KEY_PREFIX`]) names a system tag, which an API caller may not
/// write ([`SYSTEM_TAG_KEY_MESSAGE`]). The modelled 1..128 / 0..256 lengths are already
/// refused before a handler runs. Two tags sharing a key are one tag of that key: the
/// request's last value for it is what gets stored.
pub fn stored_tags(tags: Option<&Vec<Tag>>) -> Result<BTreeMap<String, String>, TagProblem> {
    accepted_tags(tags, SYSTEM_TAG_KEY_MESSAGE)
}

/// The tags a TAGGING WRITE supplied, keyed by key, once every one of them is a tag a caller
/// may mutate.
///
/// The same reading as [`stored_tags`] over a different refusal class: `TagResource` asks to
/// MUTATE the resource's tags, so a key in the namespace AWS keeps for its own tags is
/// refused as a system tag an end user may not touch ([`SYSTEM_TAG_MUTATION_MESSAGE`]).
pub fn mutated_tags(tags: &Vec<Tag>) -> Result<BTreeMap<String, String>, TagProblem> {
    accepted_tags(Some(tags), SYSTEM_TAG_MUTATION_MESSAGE)
}

/// [`stored_tags`] and [`mutated_tags`] over the text the caller's own class states for a
/// key AWS keeps for itself.
fn accepted_tags(
    tags: Option<&Vec<Tag>>,
    system_tag_message: &str,
) -> Result<BTreeMap<String, String>, TagProblem> {
    let mut stored = BTreeMap::new();
    for tag in tags.map(Vec::as_slice).unwrap_or_default() {
        let Some(key) = tag.key.as_deref().filter(|key| !key.is_empty()) else {
            return Err(TagProblem::InvalidTagParameter(
                "Invalid tag: a tag must specify a Key".to_string(),
            ));
        };
        if is_system_tag_key(key) {
            return Err(TagProblem::InvalidTagParameter(
                system_tag_message.to_string(),
            ));
        }
        stored.insert(key.to_string(), tag.value.clone().unwrap_or_default());
    }
    Ok(stored)
}

/// The tag keys a request asked to have removed, deduplicated, once every one of them
/// names a tag a caller may change.
///
/// The rule is the one [`mutated_tags`] applies to the keys a write supplies: a key in the
/// namespace AWS keeps for its own tags ([`RESERVED_TAG_KEY_PREFIX`]) names a system tag,
/// which an API caller may neither write nor delete ([`SYSTEM_TAG_MUTATION_MESSAGE`]). The
/// modelled 1..128 length is already refused before a handler runs. A key named twice in
/// one request is one key: removing a tag is settled by which keys were named, not by how
/// many times each was.
pub fn removed_tag_keys(tag_keys: &[String]) -> Result<BTreeSet<String>, TagProblem> {
    let mut keys = BTreeSet::new();
    for key in tag_keys {
        if is_system_tag_key(key) {
            return Err(TagProblem::InvalidTagParameter(
                SYSTEM_TAG_MUTATION_MESSAGE.to_string(),
            ));
        }
        keys.insert(key.clone());
    }
    Ok(keys)
}

/// Whether `key` names a system tag: one in the namespace AWS keeps for its own tags
/// ([`RESERVED_TAG_KEY_PREFIX`]).
///
/// The prefix is a literal, so it is matched case-sensitively: a key spelled with any
/// other casing is an ordinary key of the caller's own.
pub fn is_system_tag_key(key: &str) -> bool {
    key.starts_with(RESERVED_TAG_KEY_PREFIX)
}

/// One page of a listing, and the token that resumes after it.
#[derive(Debug, Clone)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_token: Option<String>,
}

/// The page size to serve a request that asked for `max_results`, clamped to the
/// modelled `1..1000` so a caller can neither ask for an unbounded page nor for none.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results.unwrap_or(MAX_PAGE_SIZE).clamp(1, MAX_PAGE_SIZE) as usize
}

/// The pagination key of the entry numbered `sequence` in a listing walked in creation order
/// ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::repositories_in_creation_order`]).
///
/// The number written at a FIXED width, because a page resumes by comparing keys as text
/// ([`page`]): zero-padded to the twenty digits `u64::MAX` takes, the keys compare digit by
/// digit, so their text order is their numeric order.
pub fn listing_order_key(sequence: u64) -> String {
    format!("{sequence:020}")
}

/// Whether `key` is one a listing walked in creation order could have ENDED a page on — a
/// number at the fixed width [`listing_order_key`] writes one at.
///
/// The key space of that listing, which is what a `nextToken` presented to it has to name:
/// a token is scoped to the listing that minted it, so a cursor carrying a key of some other
/// listing's key space is not one this listing issued (see
/// [`crate::ops::describe_repositories`]).
pub fn names_a_listing_order_key(key: &str) -> bool {
    key.len() == listing_order_key(0).len() && key.chars().all(|digit| digit.is_ascii_digit())
}

/// The scope [`premium_listing_order_key`] writes in front of a premium listing's keys: the
/// tier whose repositories that listing walks ([`PREMIUM_REPOSITORY_TYPE`]), and the one
/// separator no number of a key can carry.
const PREMIUM_LISTING_KEY_SCOPE: &str = "PREMIUM/";

/// The pagination key of the entry numbered `sequence` in a listing of this registry's
/// PREMIUM repositories
/// ([`ComAmazonawsEcrpublicSpencerfrontendserviceState::premium_repositories_in_creation_order`]).
///
/// The creation-order number, written the way [`listing_order_key`] writes one so the keys
/// compare in their numeric order, SCOPED by the listing that mints it
/// ([`PREMIUM_LISTING_KEY_SCOPE`]). The scope is what keeps the two repository listings'
/// cursors apart: both walk this registry's repositories by the same creation sequence, so
/// without it a cursor the free listing minted would name a page of the premium one and be
/// served as a silent page instead of being refused as a token that listing never issued
/// ([`names_a_premium_listing_order_key`]).
pub fn premium_listing_order_key(sequence: u64) -> String {
    format!(
        "{PREMIUM_LISTING_KEY_SCOPE}{key}",
        key = listing_order_key(sequence)
    )
}

/// Whether `key` is one a listing of this registry's PREMIUM repositories could have ENDED a
/// page on — this listing's own scope followed by a number at the width
/// [`listing_order_key`] writes one at.
///
/// The key space of that listing, which is what a `nextToken` presented to it has to name: a
/// token is scoped to the listing that minted it, so a cursor carrying a key of any other
/// listing's key space — a free repository listing's bare number included — is not one this
/// listing issued (see [`crate::ops::describe_premium_repositories`]).
pub fn names_a_premium_listing_order_key(key: &str) -> bool {
    key.strip_prefix(PREMIUM_LISTING_KEY_SCOPE)
        .is_some_and(names_a_listing_order_key)
}

/// Page `entries` — already in the listing's stable key order — from `resume_after`
/// onwards, taking at most `page_size` of them.
///
/// The returned token names where this page ENDED, so the next call resumes at the
/// following entry rather than restarting.
pub fn page<T>(
    entries: Vec<(String, T)>,
    resume_after: Option<&str>,
    page_size: usize,
) -> Page<T> {
    let mut remaining = entries
        .into_iter()
        .filter(|(key, _)| resume_after.is_none_or(|after| key.as_str() > after));

    let mut items = Vec::new();
    let mut last_key = None;
    for (key, item) in remaining.by_ref().take(page_size) {
        items.push(item);
        last_key = Some(key);
    }

    Page {
        next_token: match (remaining.next().is_some(), last_key) {
            (true, Some(key)) => Some(encode_page_token(&key)),
            _ => None,
        },
        items,
    }
}

/// The opaque pagination token naming the last key of a page.
pub fn encode_page_token(key: &str) -> String {
    hex::encode(key.as_bytes())
}

/// The key a `nextToken` resumes after, or the `InvalidParameterException` message for a
/// token this service did not mint.
pub fn decode_page_token(token: Option<&str>) -> Result<Option<String>, String> {
    let Some(token) = token else {
        return Ok(None);
    };
    let bytes = hex::decode(token).map_err(|_| invalid_token_message())?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| invalid_token_message())
}

/// The parameter name ECR Public states for the pagination token when it refuses one.
///
/// The WIRE member is lower-camel `nextToken` (`smithy_query(query="operation",
/// operation="DescribeImageTags")` — input member `nextToken` -> `NextToken`), but the
/// member path this service quotes in an `InvalidParameterException` is its own
/// PascalCase parameter name for the token, which is the shape name `NextToken`. The
/// same service states `PolicyText` the same way (`set_repository_policy.rs`), so the
/// path a refusal quotes is the parameter name the service publishes and not a
/// mechanical copy of the JSON key.
pub const NEXT_TOKEN_PARAMETER: &str = "NextToken";

/// What to tell a caller that presented a token this service did not mint: the service's
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the token parameter ([`NEXT_TOKEN_PARAMETER`]) and the VERDICT on the token supplied —
/// the cursor is not one this service issued — rather than a prerequisite on how the
/// caller should have come by it. The rejected token itself is never quoted back, like
/// every other clause this service renders.
pub fn invalid_token_message() -> String {
    format!(
        "Invalid parameter at '{NEXT_TOKEN_PARAMETER}' failed to satisfy constraint: \
         'Invalid next token provided'"
    )
}

/// The parameter name ECR Public states for the page size when it refuses one, spelled the
/// way [`NEXT_TOKEN_PARAMETER`] is: the shape name `MaxResults` behind the lower-camel wire
/// member `maxResults`.
pub const MAX_RESULTS_PARAMETER: &str = "MaxResults";

/// Why a paginated reader cannot serve a request that pages AND names the resources it
/// wants, or `None` when the request asks for only one of the two.
///
/// Every paginated reader of this service whose input also takes an explicit identifier
/// list documents the two as mutually exclusive — `DescribeRepositories$maxResults` and
/// `$nextToken` each end "If you specify repositories with `repositoryNames`, you can't use
/// this option", and `DescribeImages`' pair says the same of `imageIds`
/// (`smithy_query(query="doc", shape="DescribeRepositoriesRequest",
/// member="maxResults")`). A request naming the resources it wants is not a scan to page
/// through, so the combination is refused rather than served: the service's
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template over
/// the pagination parameter and the rule that it cannot be given beside the list, with
/// nothing from the request interpolated.
///
/// `list_parameter` is the identifier list as the service names it in that message
/// (`RepositoryNames`, `ImageIds`). The page size is judged before the token, so a request
/// carrying both is told about the one the clause names first.
pub fn pagination_beside_list_message(
    list_parameter: &str,
    names_resources: bool,
    max_results: Option<i32>,
    next_token: Option<&str>,
) -> Option<String> {
    if !names_resources {
        return None;
    }
    let offending = if max_results.is_some() {
        MAX_RESULTS_PARAMETER
    } else if next_token.is_some() {
        NEXT_TOKEN_PARAMETER
    } else {
        return None;
    };
    Some(format!(
        "Invalid parameter at '{offending}' failed to satisfy constraint: 'Cannot provide \
         {offending} if providing {list_parameter}'"
    ))
}

/// The `RepositoryNameList` parameter as this service names it in a refusal clause.
pub const REPOSITORY_NAMES_PARAMETER: &str = "RepositoryNames";

/// The `ImageIdentifierList` parameter as this service names it in a refusal clause.
pub const IMAGE_IDS_PARAMETER: &str = "ImageIds";
