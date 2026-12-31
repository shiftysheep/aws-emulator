// SPDX-License-Identifier: CC0-1.0

//! What a held identity provider reports BESIDE the document or the URL it was registered
//! with: the instant a SAML provider stops being valid, its encryption setting, the hashes
//! of the signing keys its metadata publishes, and whether a provider of either kind is
//! enabled for trusted identity propagation.
//!
//! Every value here is DERIVED — from the metadata document the request carried, from the
//! instant the provider was created, or from the operations this service models — so the
//! create, the update and both reads cannot describe one provider differently: each states
//! the rule once, here.

#[allow(unused_imports)]
use super::*;

/// How long a SAML provider whose metadata document states no expiration stays valid,
/// counted from the instant it was created.
///
/// A provider always HAS an expiration: `GetSAMLProvider`'s own example answer (IAM API
/// Reference / AWS CLI reference for `get-saml-provider`) reports a `ValidUntil` exactly
/// 36500 days after the `CreateDate` beside it, to the second, for a document that states
/// none — so a document carrying no `validUntil` leaves the provider with this default
/// lifetime rather than with no expiration at all.
pub const DEFAULT_SAML_PROVIDER_VALIDITY_DAYS: i64 = 36_500;

/// The encryption setting a SAML provider carries when no call has chosen one.
///
/// `assertionEncryptionModeType` admits `Allowed` and `Required`
/// (`smithy_query(query="shape", shape="assertionEncryptionModeType")`), and a provider
/// always reports one of them: a create or update that names no mode leaves the provider
/// with the permissive member, under which an encrypted assertion is accepted but not
/// demanded, which is the only value that cannot change how assertions already in flight
/// are treated.
pub const DEFAULT_ASSERTION_ENCRYPTION_MODE: &str = "Allowed";

/// The encryption setting under which a SAML provider DEMANDS encrypted assertions: the
/// strict member of `assertionEncryptionModeType`
/// (`crate::ops::types::ASSERTION_ENCRYPTION_MODE_TYPE_VALUES`).
///
/// A provider under it can serve nothing without a key to DECRYPT an assertion with: "the
/// private key must be a .pem file that uses AES-GCM or AES-CBC encryption algorithm to
/// decrypt SAML assertions" (`CreateSAMLProvider$AddPrivateKey`), and that key is the only
/// thing a provider holds that can. So a call that would leave a provider demanding
/// encrypted assertions with no private key on file supplied "an invalid … value … for an
/// input parameter" across its members, refused with
/// [`ASSERTION_ENCRYPTION_REQUIRES_PRIVATE_KEY`] — the rule both the create and the update
/// of a provider apply, because either can reach that state.
pub const REQUIRED_ASSERTION_ENCRYPTION_MODE: &str = "Required";

/// The message IAM refuses a call that would leave a SAML provider demanding encrypted
/// assertions with no private key to decrypt them with.
///
/// Recorded behaviour, and entirely fixed text: the sentence names the MODE the call asked
/// for and the key that is missing, and quotes nothing of the request back — what it
/// reports is that the setting could not be put in force, which is why it opens with
/// `Failed to set`.
pub const ASSERTION_ENCRYPTION_REQUIRES_PRIVATE_KEY: &str =
    "Failed to set assertion encryption mode to Required because no private key is present.";

/// The message IAM refuses a SAML provider write whose `AddPrivateKey` is not a private key
/// it can decrypt assertions with.
///
/// Recorded behaviour, and entirely fixed text: the sentence names the member's SUBJECT and
/// quotes nothing of what the request carried, which is the only form a refusal of a
/// `@sensitive` member can take — echoing the value would put key material in a response.
pub const INVALID_PRIVATE_KEY: &str = "Invalid private key.";

/// The PEM labels RFC 7468 frames an unencrypted private key with (sections 10, 11 and 13),
/// which are the labels this crate already reads an uploaded private key under
/// (`crate::ops::upload_server_certificate`).
///
/// A key framed under any other label — `ENCRYPTED PRIVATE KEY` above all — is not a key the
/// provider could decrypt an assertion with: its structure cannot be read without the
/// passphrase it was sealed with, which no request carries.
const UNENCRYPTED_PRIVATE_KEY_LABELS: &[&str] =
    &["PRIVATE KEY", "RSA PRIVATE KEY", "EC PRIVATE KEY"];

/// The refusal of a value supplied in `AddPrivateKey` that is not a private key, and `None`
/// for one that is.
///
/// "The private key must be a .pem file that uses AES-GCM or AES-CBC encryption algorithm to
/// decrypt SAML assertions" (`CreateSAMLProvider$AddPrivateKey`): what the member takes is a
/// PEM document framing an unencrypted private key, so the value is READ as one — the PEM
/// framing and its base64 body through the same decoder this crate reads an uploaded server
/// certificate's key with, and the structure the label names through that label's own type.
/// A value the decoder cannot read is "an invalid … value … for an input parameter"
/// (`InvalidInputException`), refused before anything is written so a refused call leaves the
/// account as it was.
///
/// Nothing here derives, stores or reports any key material: the value is read for whether it
/// is a key at all and dropped.
///
/// The rule belongs to the MEMBER rather than to one operation, so the create of a provider
/// and the update that adds a key to one both ask it.
///
/// Args:
///     add_private_key: the value the request supplied in `AddPrivateKey`, if any.
///
/// Returns:
///     [`INVALID_PRIVATE_KEY`] for a value that is not a readable private key, or `None`.
pub fn invalid_private_key_refusal(add_private_key: Option<&str>) -> Option<&'static str> {
    let key = add_private_key?;
    let Ok((label, document)) = ::pkcs8::SecretDocument::from_pem(key) else {
        return Some(INVALID_PRIVATE_KEY);
    };
    if !UNENCRYPTED_PRIVATE_KEY_LABELS.contains(&label) {
        return Some(INVALID_PRIVATE_KEY);
    }
    // The one label whose structure this crate names a type for: a PKCS#8 `PrivateKeyInfo`
    // (RFC 5958). The other two frame the algorithm-specific structures the label itself
    // names, which the decoder above already read as one ASN.1 document.
    if label == "PRIVATE KEY" && ::pkcs8::PrivateKeyInfo::try_from(document.as_bytes()).is_err() {
        return Some(INVALID_PRIVATE_KEY);
    }
    None
}

/// Whether a held identity provider is enabled for trusted identity propagation.
///
/// Reported on every entry of `ListSAMLProviders` and `ListOpenIDConnectProviders`, so a
/// caller enumerating providers can tell without a per-provider read. It is DERIVED rather
/// than stored, from the two settings a provider carries FOR trusted identity propagation: the
/// context provider that "defines how the subject is derived and how keys from the external
/// identity provider's assertion or token are mapped into trusted context keys"
/// (`ContextProvider`), and the IAM Identity Center instance the provider is associated with. A
/// provider carrying either is configured for trusted identity propagation, which is what the
/// flag reports — measured behaviour, and wider than the documented sentence that the flag "is
/// `true` when an IAM Identity Center instance is associated with the provider"
/// (`SAMLProviderListEntry$IsTrustedIdentityPropagationEnabled`,
/// `OpenIDConnectProviderListEntry$IsTrustedIdentityPropagationEnabled`): a provider a call gave
/// a context provider and no instance is reported as propagating too. Both settings are what
/// the create and the update of a provider supply and the read of it reports, so one provider
/// cannot be listed as propagating and read as carrying neither.
///
/// Args:
///     identity_center_instance_arn: the provider's `IdentityCenterInstanceArn`, as the
///         record holds it.
///     context_provider: the provider's `ContextProvider`, as the record holds it.
pub fn trusted_identity_propagation_enabled(
    identity_center_instance_arn: Option<&str>,
    context_provider: Option<&ContextProvider>,
) -> bool {
    identity_center_instance_arn.is_some() || context_provider.is_some()
}

/// The identity store a provider's associated IAM Identity Center instance resolves to,
/// which is `GetSAMLProvider$IdentityStoreArn` and
/// `GetOpenIDConnectProvider$IdentityStoreArn`.
///
/// Always absent, and absent for a reason rather than for want of plumbing: the member is
/// "the Amazon Resource Name (ARN) of the identity store that is RESOLVED from the
/// associated IAM Identity Center instance", so its value belongs to IAM Identity Center and
/// is read out of the instance the provider names. Nothing in this emulator owns an Identity
/// Center instance or the store behind one, so there is no instance to resolve a store from,
/// and minting an identity-store ARN here would report a resource no component holds. The
/// member is optional, so a read of a provider reports the instance it was associated with
/// and leaves this one out.
///
/// Args:
///     identity_center_instance_arn: the provider's `IdentityCenterInstanceArn`, as the
///         record holds it — taken so no caller can report a store without naming the
///         instance it would be resolved from.
pub fn resolved_identity_store_arn(identity_center_instance_arn: Option<&str>) -> Option<String> {
    let _ = identity_center_instance_arn;
    None
}

/// The member a request supplies a provider's context provider configuration in, as a
/// refusal about the pair names it: the name the model gives it, which is the name the
/// request spells on the wire.
pub const CONTEXT_PROVIDER_MEMBER: &str = "ContextProvider";

/// The member a request asks for that configuration's removal in, named the same way.
pub const REMOVE_CONTEXT_PROVIDER_MEMBER: &str = "RemoveContextProvider";

/// The member a request supplies a provider's IAM Identity Center instance in, named the
/// same way.
pub const IDENTITY_CENTER_INSTANCE_ARN_MEMBER: &str = "IdentityCenterInstanceArn";

/// The member a request asks for that instance's disassociation in, named the same way.
pub const REMOVE_IDENTITY_CENTER_INSTANCE_MEMBER: &str = "RemoveIdentityCenterInstance";

/// How an update's `ContextProvider` and `RemoveContextProvider` read together, or the
/// refusal when they contradict each other.
///
/// The shared reading of a clearable setting ([`setting_update`]), bound to this setting's
/// member names so every update of a provider's context provider names them the same way in
/// a refusal.
///
/// Args:
///     context_provider: the request's `ContextProvider`.
///     remove: the request's `RemoveContextProvider`.
pub fn context_provider_update(
    context_provider: Option<ContextProvider>,
    remove: Option<bool>,
) -> Result<SettingUpdate<ContextProvider>, String> {
    setting_update(
        context_provider,
        remove,
        CONTEXT_PROVIDER_MEMBER,
        REMOVE_CONTEXT_PROVIDER_MEMBER,
    )
}

/// How an update's `IdentityCenterInstanceArn` and `RemoveIdentityCenterInstance` read
/// together, or the refusal when they contradict each other.
///
/// The shared reading of a clearable setting ([`setting_update`]), bound to this setting's
/// member names.
///
/// Args:
///     identity_center_instance_arn: the request's `IdentityCenterInstanceArn`.
///     remove: the request's `RemoveIdentityCenterInstance`.
pub fn identity_center_instance_update(
    identity_center_instance_arn: Option<String>,
    remove: Option<bool>,
) -> Result<SettingUpdate<String>, String> {
    setting_update(
        identity_center_instance_arn,
        remove,
        IDENTITY_CENTER_INSTANCE_ARN_MEMBER,
        REMOVE_IDENTITY_CENTER_INSTANCE_MEMBER,
    )
}

/// How this service words the refusal of an UPDATE of an OIDC provider that both supplies one
/// of its clearable settings and asks for that setting's removal.
///
/// Measured behaviour for this class, and entirely fixed text around the two MEMBERS the
/// request carried: the conflict is between the members being there at all rather than between
/// the values they hold, so the sentence names them — the REMOVAL flag first, then the member
/// the value is supplied in — and quotes nothing of what they carried. Its variable parts are
/// those two member names, taken from the pair that was read, so the setting the request
/// contradicted itself about is the setting the refusal names.
///
/// A refusal of this class is answered with the error code `ValidationError`, the code IAM
/// answers a value it cannot accept with, rather than the operation's modelled
/// `InvalidInputException` — the code is what a client branches on, and the two render
/// different `<Code>` elements (`crate::scaffolded::Scaffolded::validation_error`).
pub fn conflicting_update_setting_message(value_member: &str, remove_member: &str) -> String {
    format!("Cannot specify both {remove_member} and {value_member} in the same update request.")
}

/// How an OIDC provider update's `ContextProvider` and `RemoveContextProvider` read together,
/// or the refusal when they contradict each other.
///
/// The shared reading of a clearable setting ([`setting_update_refused_with`]), bound to this
/// setting's member names and worded as this operation answers the contradiction
/// ([`conflicting_update_setting_message`]).
///
/// Args:
///     context_provider: the request's `ContextProvider`.
///     remove: the request's `RemoveContextProvider`.
pub fn open_id_connect_context_provider_update(
    context_provider: Option<ContextProvider>,
    remove: Option<bool>,
) -> Result<SettingUpdate<ContextProvider>, String> {
    setting_update_refused_with(context_provider, remove, || {
        conflicting_update_setting_message(CONTEXT_PROVIDER_MEMBER, REMOVE_CONTEXT_PROVIDER_MEMBER)
    })
}

/// How an OIDC provider update's `IdentityCenterInstanceArn` and
/// `RemoveIdentityCenterInstance` read together, or the refusal when they contradict each
/// other: the same reading and the same wording as the pair above, over the other clearable
/// setting the operation takes.
///
/// Args:
///     identity_center_instance_arn: the request's `IdentityCenterInstanceArn`.
///     remove: the request's `RemoveIdentityCenterInstance`.
pub fn open_id_connect_identity_center_instance_update(
    identity_center_instance_arn: Option<String>,
    remove: Option<bool>,
) -> Result<SettingUpdate<String>, String> {
    setting_update_refused_with(identity_center_instance_arn, remove, || {
        conflicting_update_setting_message(
            IDENTITY_CENTER_INSTANCE_ARN_MEMBER,
            REMOVE_IDENTITY_CENTER_INSTANCE_MEMBER,
        )
    })
}

/// The member a context provider's STATIC subject type is supplied in, as a refusal about
/// the pair names it: the name the model gives it, which is the name the request spells on
/// the wire.
pub const SUBJECT_TYPE_VALUE_MEMBER: &str = "SubjectTypeValue";

/// The member the KEY that supplies that subject type is named in, named the same way.
pub const SUBJECT_TYPE_SOURCE_KEY_MEMBER: &str = "SubjectTypeSourceKey";

/// How a context provider configuration's two subject-type members read together: the
/// refusal when the request asks for the subject type BOTH ways, and nothing when it asks
/// for it one way or not at all.
///
/// A context provider derives the subject type of the trusted context it injects from
/// exactly one place: "this parameter is optional and is mutually exclusive with
/// `SubjectTypeSourceKey`. Specify either `SubjectTypeValue` or `SubjectTypeSourceKey`, but
/// not both" (`ContextProvider$SubjectTypeValue`, and the same sentence on
/// `ContextProvider$SubjectTypeSourceKey`). A configuration naming both asks for a static
/// type and for a derived one at once, which is "an invalid … or out-of-range value … for an
/// input parameter" (`InvalidInputException`) — the same reading this service already gives
/// every other pair of members that cannot hold together ([`super::clearable_setting`]), and
/// taken before anything is written so a refused call leaves the account as it was.
///
/// An EMPTY static value is not an answer to that question: `subjectTypeValueType` admits a
/// value "from 0 to 128 characters in length. An empty value indicates that no static subject
/// type is set", so a configuration carrying the empty string beside a source key names one
/// derivation, not two, and is served.
///
/// Args:
///     context_provider: the configuration the request supplied, whichever operation took it.
///
/// Returns:
///     The sentence refusing a configuration that names both, or `None`.
#[must_use]
pub fn context_provider_subject_type_refusal(context_provider: &ContextProvider) -> Option<String> {
    let names_static_type = context_provider
        .subject_type_value
        .as_ref()
        .is_some_and(|value| !value.is_empty());
    let names_source_key = context_provider.subject_type_source_key.is_some();
    (names_static_type && names_source_key).then(conflicting_subject_type_message)
}

/// The `ContextProvider` a READ of a provider reports: the configuration the account holds,
/// with its key-mapping list reported as the EMPTY list when the configuration carries no
/// mapping.
///
/// "A list of source-to-target key mappings that define how keys from the external identity
/// provider's assertion or token are mapped into trusted context keys. You can specify from 0
/// to 10 mappings" (`ContextProvider$KeyDefinitionList`): zero mappings is a VALUE the member
/// admits, so a configuration that maps nothing reports an empty list rather than leaving the
/// member out — a client reading how an assertion's keys are mapped cannot tell "no mappings"
/// from "the list was withheld", and what applies to a configuration carrying none is that
/// nothing is mapped.
///
/// What the account HOLDS is still the configuration as it was supplied, so nothing here
/// changes what an update reads or writes.
///
/// Args:
///     held: the configuration the provider's record holds, if any.
#[must_use]
pub fn reported_context_provider(held: Option<&ContextProvider>) -> Option<ContextProvider> {
    held.map(|configuration| ContextProvider {
        key_definition_list: Some(configuration.key_definition_list.clone().unwrap_or_default()),
        ..configuration.clone()
    })
}

/// The trusted context key one key definition writes into: its `TargetKey`, or — for a
/// definition that names none — its `SourceKey`.
///
/// "The trusted context key to map the source value into"
/// (`ContextProviderKeyDefinition$TargetKey`) is optional, while the source key it reads from
/// is required (`ContextProviderKeyDefinition$SourceKey`), so a mapping that names no target
/// carries the source value into the context key of the SAME name — there is no other key it
/// could be written under.
fn mapped_context_key(definition: &ContextProviderKeyDefinition) -> &str {
    definition
        .target_key
        .as_deref()
        .unwrap_or(definition.source_key.as_str())
}

/// How this service words the refusal of a configuration whose key mappings would write two
/// source values into ONE trusted context key.
///
/// Measured behaviour for this class: entirely FIXED text, naming neither the colliding key nor
/// any other value of the request — what it reports is that the mapping list defines one
/// trusted context key twice, which a caller fixes by reading its own list. A sentence carrying
/// the key would be text AWS never emits, which a client comparing the refusal against AWS's
/// reads as a different refusal.
pub const DUPLICATE_CONTEXT_KEY_MESSAGE: &str =
    "Duplicate target key found in session context provider key definition.";

/// The refusal of a context provider configuration whose key mappings collide, and nothing
/// for one whose mappings each write a different trusted context key.
///
/// A mapping list "defines how keys from the external identity provider's assertion or token
/// are mapped into trusted context keys" (`ContextProvider`), which is a FUNCTION onto those
/// keys: two mappings naming one target ask for a single context key to carry two source
/// values at once, so the injected context is not defined by the configuration at all. That
/// is "an invalid … value … supplied for an input parameter" (`InvalidInputException`), read
/// off the request before anything is written. The key a mapping writes is read through the
/// one reading of it this crate holds ([`mapped_context_key`]), so a mapping that names its
/// target explicitly and one that leaves the target to its source key collide the same way.
fn duplicate_context_key_refusal(context_provider: &ContextProvider) -> Option<String> {
    let mut mapped = ::std::collections::BTreeSet::new();
    let collides = context_provider
        .key_definition_list
        .as_deref()
        .unwrap_or_default()
        .iter()
        .any(|definition| !mapped.insert(mapped_context_key(definition)));
    collides.then(|| DUPLICATE_CONTEXT_KEY_MESSAGE.to_string())
}

/// The configuration a provider HOLDS when a request supplies `configuration`: every key
/// mapping with the trusted context key it writes spelled out.
///
/// A mapping that names no `TargetKey` writes the context key its source is named by
/// ([`mapped_context_key`]), so the key it writes is a property of the MAPPING rather than of
/// the request that supplied it: the provider holds — and every read of it reports — the
/// resolved mapping, which is what a client reading how an assertion's keys are mapped needs in
/// order to tell which trusted context key carries which claim. ONE rule for every write that
/// stores a configuration, so a create and an update cannot describe one mapping differently.
///
/// Args:
///     configuration: the configuration the request supplied, already read and accepted
///         ([`context_provider_refusal`]).
#[must_use]
pub fn stored_context_provider(configuration: ContextProvider) -> ContextProvider {
    let key_definition_list = configuration.key_definition_list.map(|definitions| {
        definitions
            .into_iter()
            .map(|definition| ContextProviderKeyDefinition {
                target_key: Some(mapped_context_key(&definition).to_string()),
                ..definition
            })
            .collect()
    });
    ContextProvider {
        key_definition_list,
        ..configuration
    }
}

/// The refusal of a context provider configuration this service cannot put in force, or
/// nothing for one it can.
///
/// ONE reading of a supplied configuration, shared by every operation that takes one — the
/// create and the update of either kind of identity provider — so a configuration refused by
/// one of them is refused by all of them and for the same reason: the subject type named both
/// ways ([`context_provider_subject_type_refusal`]) and key mappings that collide on one
/// trusted context key ([`duplicate_context_key_refusal`]). Taken before anything is written,
/// so a refused call leaves the account exactly as it was.
///
/// Args:
///     context_provider: the configuration the request supplied, whichever operation took it.
#[must_use]
pub fn context_provider_refusal(context_provider: &ContextProvider) -> Option<String> {
    context_provider_subject_type_refusal(context_provider)
        .or_else(|| duplicate_context_key_refusal(context_provider))
}

/// The SETTING both of those members supply a form of: each member's name is this setting
/// followed by the form it carries (`Value`, `SourceKey`), which is how a refusal of the pair
/// names them.
pub const SUBJECT_TYPE_SETTING: &str = "SubjectType";

/// The form a member supplies, as a refusal names it: the member's name with the setting it
/// belongs to stripped off, so the two forms come from the model's own member names.
fn subject_type_form(member: &str) -> &str {
    member.strip_prefix(SUBJECT_TYPE_SETTING).unwrap_or(member)
}

/// How this service words the refusal of a context provider that names its subject type both
/// ways.
///
/// Fixed text about the SETTING and the two forms it can be supplied in — the conflict is
/// between those forms being supplied at all rather than between the values they carry, so the
/// sentence quotes nothing of the request. Its variable parts are the setting and the two
/// forms, taken from the names the model gives the pair of members
/// ([`SUBJECT_TYPE_VALUE_MEMBER`], [`SUBJECT_TYPE_SOURCE_KEY_MEMBER`]).
fn conflicting_subject_type_message() -> String {
    format!(
        "{SUBJECT_TYPE_SETTING} must have exactly one of {} or {}, not both.",
        subject_type_form(SUBJECT_TYPE_VALUE_MEMBER),
        subject_type_form(SUBJECT_TYPE_SOURCE_KEY_MEMBER)
    )
}

/// How this service refuses one request that would change a provider's CONTEXT PROVIDER and
/// its provider metadata at once.
///
/// "A single request can change either the context provider or the provider metadata, but
/// not both. Provider metadata includes the SAML metadata document, assertion encryption
/// mode, private keys, and IAM Identity Center association. To change both, make separate
/// `UpdateSAMLProvider` requests" — so a request asking for both is "an invalid … value …
/// supplied for an input parameter". Fixed text, and the documented rule read back as the
/// sentence that reports it: the conflict is between two GROUPS of members being asked for
/// at once, not between the values any of them carries.
pub const CONTEXT_PROVIDER_AND_METADATA_IN_ONE_REQUEST: &str =
    "A single request can change either the context provider or the provider metadata, but \
     not both.";

/// How this service refuses one request that would change an OIDC provider's CONTEXT PROVIDER
/// and its IAM Identity Center association at once.
///
/// "A single request can change either the context provider or the IAM Identity Center
/// association, but not both. To change both, make separate `UpdateOpenIDConnectProvider`
/// requests" — the same restriction [`CONTEXT_PROVIDER_AND_METADATA_IN_ONE_REQUEST`] states
/// for a SAML provider, over the settings an OIDC provider carries: the association is all an
/// OIDC provider holds beside the context provider, since its thumbprints are "managed only by
/// the `UpdateOpenIDConnectProviderThumbprint` operation". Fixed text, and the documented rule
/// read back as the sentence that reports it: the conflict is between two GROUPS of members
/// being asked for at once, not between the values any of them carries.
pub const CONTEXT_PROVIDER_AND_IDENTITY_CENTER_IN_ONE_REQUEST: &str =
    "A single request can change either the context provider or the IAM Identity Center \
     association, but not both.";

/// How this service refuses the removal of a context provider from a provider that is still
/// associated with an IAM Identity Center instance.
///
/// "To remove the context provider, first remove the IAM Identity Center association in a
/// separate request" (`UpdateSAMLProvider`): the association is what the context provider
/// injects trusted context for, so the order is part of the rule rather than of any one
/// request. Fixed text — the instruction the documentation gives, which names no value of
/// the request.
pub const CONTEXT_PROVIDER_REMOVAL_NEEDS_NO_INSTANCE: &str =
    "To remove the context provider, first remove the IAM Identity Center association in a \
     separate request.";

/// When a SAML provider created at `created`, from the document `metadata` was read out of,
/// stops being valid.
///
/// "That document includes the issuer's name, expiration information, and keys"
/// (`CreateSAMLProvider`), so the document's own `validUntil` is the provider's expiration
/// whenever it states one; a document that states none leaves the provider with the default
/// lifetime every provider gets ([`DEFAULT_SAML_PROVIDER_VALIDITY_DAYS`]). Either way the
/// provider HAS an expiration, so `GetSAMLProvider$ValidUntil` and every list entry report
/// one, and it is a property of the provider rather than of the moment it is read.
pub fn saml_provider_valid_until(
    created: ::aws_smithy_types::DateTime,
    metadata: &SamlMetadata,
) -> ::aws_smithy_types::DateTime {
    metadata.valid_until.unwrap_or_else(|| {
        ::aws_smithy_types::DateTime::from_secs(
            created
                .secs()
                .saturating_add(DEFAULT_SAML_PROVIDER_VALIDITY_DAYS.saturating_mul(SECONDS_PER_DAY)),
        )
    })
}

/// The refusal of an OIDC provider `Url` that is not of the published form — one that does
/// not begin with the scheme `Url` requires, that carries query parameters, or that names no
/// host.
///
/// "An invalid or out-of-range value was supplied for an input parameter"
/// (`InvalidInputException`), answered as the CODE ALONE: recorded behaviour for this class
/// is a refusal carrying no `Message` member at all, so there is nothing to word here. A
/// sentence written in its place would be text AWS never emits, which is a divergence a
/// client comparing refusals sees — and one shared constant is what keeps every reading of
/// the `Url`'s form answering the same way.
pub const OPEN_ID_CONNECT_URL_FORM_REFUSAL: crate::ops::types::InvalidInputException =
    crate::ops::types::InvalidInputException { message: None };

/// The server-certificate thumbprint an OIDC provider registered for `issuer` is PINNED
/// with when the request named none.
///
/// "This parameter is optional. If it is not included, IAM will retrieve and use the top
/// intermediate certificate authority (CA) thumbprint of the OpenID Connect identity
/// provider server certificate" (`CreateOpenIDConnectProvider$ThumbprintList`), so a
/// provider is never registered unpinned: the thumbprint belongs to the provider, which is
/// why one read of it is every read of it. Its FORM is published too — "the hex-encoded
/// SHA-1 hash value of the X.509 certificate" (`thumbprintType`), exactly 40 characters —
/// and that is what this derives: the SHA-1 of the endpoint the certificate would be
/// presented for, hex, since this emulator opens no connection to the IdP and so has no
/// fetched chain to hash. `issuer` is the provider's URL as the record holds it (its host
/// and path, without the scheme), so the thumbprint is a property of the provider named
/// rather than of the request or the moment, and two providers never share one.
///
/// The hex is [`data_encoding`]'s HEXLOWER, the one coding this crate spells a digest with
/// ([`key_hash`]).
///
/// What it is NOT: a claim about a certificate the IdP presented. No chain is fetched here —
/// this emulator opens no outbound connection, and a provider URL it cannot reach has no
/// chain to read — so what the provider is pinned to is the identifier THIS service derives
/// for the endpoint, of the published form and stable for it. A caller that needs the
/// thumbprint of a particular certificate supplies it on the request, which is stored as
/// written ([`stored_open_id_connect_thumbprints`]).
pub fn derived_open_id_connect_thumbprint(issuer: &str) -> String {
    let mut hasher = <::sha1::Sha1 as ::sha1::Digest>::new();
    ::sha1::Digest::update(&mut hasher, issuer.as_bytes());
    ::data_encoding::HEXLOWER.encode(&::sha1::Digest::finalize(hasher))
}

/// The thumbprint list a provider registered for `issuer` is STORED with when the request
/// carried `supplied`.
///
/// ONE rule for every write that registers a provider: the thumbprints the request named,
/// or — for a request that named none — the single derived one
/// ([`derived_open_id_connect_thumbprint`]), because IAM pins a certificate for the provider
/// either way.
pub fn stored_open_id_connect_thumbprints(issuer: &str, supplied: Vec<String>) -> Vec<String> {
    if supplied.is_empty() {
        return vec![derived_open_id_connect_thumbprint(issuer)];
    }
    supplied
}

/// The hashes of the signing keys `metadata` publishes, paired with the issuer it names.
///
/// A reader of a provider's metadata checks a message from that provider against the keys
/// the document publishes, so what names one of those KEYS without carrying it is the digest
/// of the key itself ([`key_hash`]) — a property of the key rather than of the certificate
/// around it, so a certificate renewed over one key keeps the key's hash. The issuer is the
/// entity descriptor's `entityID`, which is the name that provider's own messages carry as
/// their `Issuer`.
///
/// A document publishing no readable key (none at all, a body that is not the base64 of a
/// DER certificate, or one that is not an X.509 certificate) pairs nothing: there is no key
/// to identify, so the list is empty.
pub fn saml_key_hashes(metadata: &SamlMetadata) -> Vec<SAMLKeyHashEntry> {
    let key_hashes: Vec<String> = metadata
        .signing_certificates
        .iter()
        .filter_map(|certificate| ::data_encoding::BASE64.decode(certificate.as_bytes()).ok())
        .filter_map(|der| {
            use ::x509_cert::der::{Decode, Encode};
            let certificate = ::x509_cert::Certificate::from_der(&der).ok()?;
            let key = certificate
                .tbs_certificate
                .subject_public_key_info
                .to_der()
                .ok()?;
            Some(key_hash(&key))
        })
        .collect();
    if key_hashes.is_empty() {
        return Vec::new();
    }
    vec![SAMLKeyHashEntry {
        issuer_url: Some(metadata.entity_id.clone()),
        key_hashes: Some(key_hashes),
    }]
}

/// The hash that names the public key whose `SubjectPublicKeyInfo` DER is `key_der`: the
/// SHA-384 of that structure, hex.
///
/// Recorded behaviour fixes the digest: a key hash is 96 lowercase hex characters, a 384-bit
/// digest, and it is derived from the key material the metadata document publishes rather
/// than from the call that reads it — so one document always reports the same hash, and a
/// client comparing a fingerprint of that family against it compares strings of the one
/// width. What is hashed is the published key in the one encoding every reader of the
/// document already has for it: the `SubjectPublicKeyInfo` of the certificate that carries
/// it, algorithm and all, which is the structure a public-key fingerprint is taken over. The
/// hex is [`data_encoding`]'s HEXLOWER, the one coding this crate spells a digest with.
fn key_hash(key_der: &[u8]) -> String {
    let mut hasher = <::sha2::Sha384 as ::sha2::Digest>::new();
    ::sha2::Digest::update(&mut hasher, key_der);
    ::data_encoding::HEXLOWER.encode(&::sha2::Digest::finalize(hasher))
}
