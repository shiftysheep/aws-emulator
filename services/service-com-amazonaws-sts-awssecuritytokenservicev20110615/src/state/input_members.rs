// SPDX-License-Identifier: CC0-1.0

//! The input members the credential-vending operations SHARE, each read on its own terms,
//! and the sentence STS refuses each with.
//!
//! One concern, in one file, because the same member appears on several operations and AWS
//! answers one refusal class per member wherever it appears: `PolicyArns` on `AssumeRole`,
//! `AssumeRoleWithSAML`, `AssumeRoleWithWebIdentity` and `GetFederationToken`, the two ARN
//! members of the SAML exchange, the `ProvidedContexts` pair, and the `ProviderId` of the
//! web identity exchange. Each rule is a reading of what the model constrains that member
//! to, so a value outside it earns the error class and the fixed sentence AWS words for
//! THAT member rather than a class borrowed from a neighbouring member's failure.
//!
//! The constraints on a member nested inside a list of structures (`PolicyDescriptorType$arn`,
//! `ProvidedContext$ProviderArn`) sit below the boundary walk, which does not descend into
//! them, so they are read here before anything is minted — the same place
//! [`super::invalid_session_tag`] reads the session-tag pair's.

/// The shortest value `arnType` admits (`@length` 20..2048, this service's model), the type
/// every ARN-valued member of these operations targets.
pub const ARN_MIN_CHARS: usize = 20;

/// The longest value `arnType` admits; see [`ARN_MIN_CHARS`].
pub const ARN_MAX_CHARS: usize = 2048;

/// Whether `value` is inside what `arnType` itself admits: [`ARN_MIN_CHARS`] to
/// [`ARN_MAX_CHARS`] characters of the type's own character class.
///
/// Lengths are counted in CHARACTERS, the way the model's length constraint is applied, and
/// the class is the type's `@pattern` — the printable range plus the three whitespace
/// characters it names, so a value carrying a control character is outside it. WHICH resource
/// an admitted value names is a separate question, asked per member
/// ([`is_managed_policy_arn`]).
#[must_use]
pub fn within_arn_type(value: &str) -> bool {
    let characters = value.chars().count();
    (ARN_MIN_CHARS..=ARN_MAX_CHARS).contains(&characters) && value.chars().all(arn_type_character)
}

/// One character of `arnType`'s own `@pattern`
/// (`^[\u0009\u000A\u000D\u0020-\u007E\u0085\u00A0-\uD7FF\uE000-\uFFFD\u10000-\u10FFFF]+$`):
/// tab, line feed and carriage return, the printable ASCII range, and the non-ASCII ranges
/// that exclude the remaining C0/C1 control characters and the surrogates.
fn arn_type_character(character: char) -> bool {
    matches!(
        character,
        '\u{9}'
            | '\u{A}'
            | '\u{D}'
            | '\u{20}'..='\u{7E}'
            | '\u{85}'
            | '\u{A0}'..='\u{D7FF}'
            | '\u{E000}'..='\u{FFFD}'
            | '\u{10000}'..='\u{10FFFF}'
    )
}

/// How AWS refuses a `PolicyArns` entry that names something other than an IAM managed
/// policy.
///
/// Fixed text for the class: the sentence names no request value, so a refusal never echoes
/// the ARNs the caller sent, and it says "at least one" because the whole list is judged at
/// once.
pub const NOT_A_MANAGED_POLICY_ARN_MESSAGE: &str =
    "At least one ARN in the request is not an IAM Managed Policy ARN.";

/// The longest friendly NAME an IAM managed policy has, and the longest PATH it can be filed
/// under: `policyNameType` is `@length` 1..128 and `policyPathType` 1..512 in IAM's own model
/// (`smithy_query(query="shape",shape="policyNameType,policyPathType"` against that service's
/// model), so a value past either names no policy IAM could hold.
const MAX_POLICY_NAME_CHARS: usize = 128;
const MAX_POLICY_PATH_CHARS: usize = 512;

/// The character class IAM's `policyNameType` admits, and the one its `policyPathType` admits
/// — both as those shapes declare them.
const POLICY_NAME_PATTERN: &str = r"^[\w+=,.@-]+$";
const POLICY_PATH_PATTERN: &str = r"^((/[A-Za-z0-9\.,\+@=_-]+)*)/$";

/// The compiled policy-name and policy-path patterns, compiled once for the process.
fn policy_name_regex() -> &'static ::regex::Regex {
    static COMPILED: ::std::sync::OnceLock<::regex::Regex> = ::std::sync::OnceLock::new();
    COMPILED.get_or_init(|| {
        ::regex::Regex::new(POLICY_NAME_PATTERN).expect("the modelled policy name pattern compiles")
    })
}

fn policy_path_regex() -> &'static ::regex::Regex {
    static COMPILED: ::std::sync::OnceLock<::regex::Regex> = ::std::sync::OnceLock::new();
    COMPILED.get_or_init(|| {
        ::regex::Regex::new(POLICY_PATH_PATTERN).expect("the modelled policy path pattern compiles")
    })
}

/// Whether `arn` is the ARN of an IAM managed policy — "the Amazon Resource Name (ARN) of the
/// IAM managed policy to use as a session policy for the role"
/// (`PolicyDescriptorType$arn`, this service's model).
///
/// Read through IAM's own reading of that ARN form
/// ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::parse_policy_arn`]),
/// so this service and the service that MINTS managed policies cannot disagree about what a
/// managed-policy ARN is: `arn:<partition>:iam::<account>:policy/<path><name>`, where the
/// account is an account id or the AWS-owned namespace a published policy lives in
/// ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::AWS_MANAGED_POLICY_ACCOUNT`]).
///
/// The path and the friendly name are held to IAM's OWN bounds for them
/// ([`MAX_POLICY_NAME_CHARS`]): a value past them names no policy that service could hold, so
/// it names no managed session policy either, however well formed the rest of the ARN is.
#[must_use]
pub fn is_managed_policy_arn(arn: &str) -> bool {
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

    let Some(parsed) = iam::parse_policy_arn(arn) else {
        return false;
    };
    if parsed.account != iam::AWS_MANAGED_POLICY_ACCOUNT
        && !::service_common::arn::is_account_id(&parsed.account)
    {
        return false;
    }
    let name_chars = parsed.policy_name.chars().count();
    if name_chars > MAX_POLICY_NAME_CHARS || !policy_name_regex().is_match(&parsed.policy_name) {
        return false;
    }
    parsed.path.chars().count() <= MAX_POLICY_PATH_CHARS
        && policy_path_regex().is_match(&parsed.path)
}

/// Whether `arns` names anything that is not an IAM managed policy
/// ([`is_managed_policy_arn`]) — the condition a `PolicyArns` refusal is answered for
/// ([`policy_arn_defect`] says which of AWS's two sentences it states).
///
/// A session policy is "a managed policy ARN to use as a managed session policy", so an ARN
/// that names any other resource scopes nothing: the mint is refused rather than served under
/// a permission boundary that was never applied. Asked by every operation whose input carries
/// `PolicyArns`, so no two of them differ on it.
#[must_use]
pub fn names_a_non_managed_policy(arns: &[String]) -> bool {
    arns.iter().any(|arn| !is_managed_policy_arn(arn))
}

/// Why a `PolicyArns` entry names no IAM managed policy, which decides which of AWS's two
/// sentences the refusal states.
///
/// AWS tells a value that is TOO LONG to name a policy from one that names something else: an
/// ARN that addresses a policy of an account and carries a path or a friendly name past the
/// length IAM holds one to names no policy that could exist, and is reported as an ARN of the
/// parameter that is not valid — the one refusal of this member that quotes the value — while
/// every other value is reported as not being a managed policy ARN at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyArnDefect<'a> {
    /// The value names no IAM managed policy: not an ARN, an ARN of another vendor or Region,
    /// one addressing another resource, one whose account segment is no account, or one whose
    /// name is outside IAM's own character class for a policy name.
    NotAManagedPolicy,
    /// The value addresses a policy of an account, and its path or friendly name is LONGER
    /// than IAM holds one to ([`MAX_POLICY_NAME_CHARS`], [`MAX_POLICY_PATH_CHARS`]), so no
    /// policy of that ARN can exist. The sentence for this class quotes the ARN, which is why
    /// the class carries it — bounded by `arnType`'s own `@length` ceiling
    /// ([`ARN_MAX_CHARS`]), which the boundary walk applies to this member before any handler
    /// is asked, so the quoted value can never be longer than the model admits.
    TooLongToNameAPolicy(&'a str),
}

impl PolicyArnDefect<'_> {
    /// The sentence AWS refuses this class with.
    ///
    /// The class that quotes the value states its fixed text, the ARN the request carried, and
    /// the full stop that closes the sentence; the other names nothing of the request at all.
    #[must_use]
    pub fn message(self) -> String {
        match self {
            Self::NotAManagedPolicy => NOT_A_MANAGED_POLICY_ARN_MESSAGE.to_string(),
            Self::TooLongToNameAPolicy(arn) => {
                format!("The specified ARN in the PolicyArns parameter is not valid: {arn}.")
            }
        }
    }
}

/// Why the `PolicyArns` a request names are refused, or `None` when every entry names an IAM
/// managed policy.
///
/// The whole list is judged at once and the FIRST entry that names no managed policy decides
/// the class, which is why one sentence says "at least one". Asked by every operation whose
/// input carries `PolicyArns`, so no two of them word one entry's refusal differently.
#[must_use]
pub fn policy_arn_defect(arns: &[String]) -> Option<PolicyArnDefect<'_>> {
    let offending = arns
        .iter()
        .find(|arn| !is_managed_policy_arn(arn))?
        .as_str();
    Some(if too_long_to_name_a_policy(offending) {
        PolicyArnDefect::TooLongToNameAPolicy(offending)
    } else {
        PolicyArnDefect::NotAManagedPolicy
    })
}

/// Whether `arn` addresses a policy of an account and is too long to name one: the ARN form is
/// there and the path or the friendly name it carries is past IAM's own bound for it
/// ([`MAX_POLICY_NAME_CHARS`], [`MAX_POLICY_PATH_CHARS`]).
fn too_long_to_name_a_policy(arn: &str) -> bool {
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam;

    let Some(parsed) = iam::parse_policy_arn(arn) else {
        return false;
    };
    if parsed.account != iam::AWS_MANAGED_POLICY_ACCOUNT
        && !::service_common::arn::is_account_id(&parsed.account)
    {
        return false;
    }
    parsed.policy_name.chars().count() > MAX_POLICY_NAME_CHARS
        || parsed.path.chars().count() > MAX_POLICY_PATH_CHARS
}

/// Why a value set on the ROLE ARN of a mint names no role, which decides which of AWS's two
/// sentences the refusal states.
///
/// The member is "the Amazon Resource Name (ARN) of the role that the caller is assuming", and
/// AWS tells a value that is TOO LONG to name a role from every other value that names none:
/// an ARN that addresses a role of an account whose role name is past the length IAM holds one
/// to names no role that could exist and is reported as the ROLE's ARN being invalid, while a
/// value that is no role ARN at all — including one whose role name carries a character no IAM
/// role name may carry — is reported as the REQUEST's ARN being invalid. Neither sentence
/// interpolates anything: not the member the value was carried on, not the value and not the
/// reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleArnDefect {
    /// The value is not an IAM role ARN of an account: not an ARN, an ARN of another vendor or
    /// Region, one whose resource addresses something other than a role, one outside what
    /// `arnType` itself admits ([`within_arn_type`]), or one whose role name is outside IAM's
    /// own character class for a role name.
    NotARoleArn,
    /// The value addresses a role, and the role NAME is LONGER than IAM holds a role name to
    /// ([`MAX_ROLE_NAME_CHARS`]), so no role of that name can exist.
    UnusableRoleName,
}

impl RoleArnDefect {
    /// The sentence AWS refuses this class with — fixed text either way, quoting nothing of
    /// the request.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::NotARoleArn => INVALID_REQUEST_ARN_MESSAGE,
            Self::UnusableRoleName => "Role ARN is invalid",
        }
    }
}

/// Why `arn` names no IAM role a mint can be a session of, or `None` when it names one.
///
/// Read in the two steps AWS states differently ([`RoleArnDefect`]): the ARN form
/// ([`super::parse_role_arn`], the one reading of a role ARN this service has), what `arnType`
/// itself admits ([`within_arn_type`]) and the role name's own character class first, and the
/// role name's LENGTH after.
#[must_use]
pub fn role_arn_defect(arn: &str) -> Option<RoleArnDefect> {
    let Some(role) = super::parse_role_arn(arn) else {
        return Some(RoleArnDefect::NotARoleArn);
    };
    if !within_arn_type(arn) || !role_name_regex().is_match(&role.name) {
        return Some(RoleArnDefect::NotARoleArn);
    }
    (role.name.chars().count() > MAX_ROLE_NAME_CHARS).then_some(RoleArnDefect::UnusableRoleName)
}

/// How AWS refuses a value on an ARN-valued member of a mint that names no resource of that
/// member's form: fixed text about the ARN the REQUEST carried, interpolating nothing.
pub const INVALID_REQUEST_ARN_MESSAGE: &str = "Request ARN is invalid";

/// How AWS refuses a malformed `PrincipalArn` — "the Amazon Resource Name (ARN) of the SAML
/// provider in IAM that describes the IdP" (`AssumeRoleWithSAMLRequest$PrincipalArn`). Fixed
/// text: one sentence for the member, whichever way the value fails to name a provider.
pub const INVALID_PRINCIPAL_ARN_MESSAGE: &str = "Principal ARN is invalid";

/// The bounds and character class IAM holds a ROLE's name and a SAML PROVIDER's name to:
/// `roleNameType` is `@length` 1..64 over `^[\w+=,.@-]+$` and `SAMLProviderNameType` 1..128
/// over `^[\w._-]+$` in IAM's own model
/// (`smithy_query(query="shape",shape="roleNameType,SAMLProviderNameType"` against that
/// service's model) — so an ARN whose trailing name is outside them names no resource IAM
/// could hold, and therefore none this service can act on.
const MAX_ROLE_NAME_CHARS: usize = 64;
const ROLE_NAME_PATTERN: &str = r"^[\w+=,.@-]+$";
const MAX_SAML_PROVIDER_NAME_CHARS: usize = 128;
const SAML_PROVIDER_NAME_PATTERN: &str = r"^[\w._-]+$";

/// A modelled name pattern, each compiled once for the process.
fn role_name_regex() -> &'static ::regex::Regex {
    static COMPILED: ::std::sync::OnceLock<::regex::Regex> = ::std::sync::OnceLock::new();
    COMPILED.get_or_init(|| {
        ::regex::Regex::new(ROLE_NAME_PATTERN).expect("the modelled role name pattern compiles")
    })
}

fn saml_provider_name_regex() -> &'static ::regex::Regex {
    static COMPILED: ::std::sync::OnceLock<::regex::Regex> = ::std::sync::OnceLock::new();
    COMPILED.get_or_init(|| {
        ::regex::Regex::new(SAML_PROVIDER_NAME_PATTERN)
            .expect("the modelled SAML provider name pattern compiles")
    })
}

/// Whether `arn` names an IAM ROLE a mint can be a session of: a value inside what `arnType`
/// itself admits ([`within_arn_type`]) that is an IAM role ARN of an account
/// ([`super::parse_role_arn`]) whose role name is one IAM could hold
/// ([`MAX_ROLE_NAME_CHARS`]). [`role_arn_defect`] says WHY a value does not.
#[must_use]
pub fn names_an_iam_role(arn: &str) -> bool {
    role_arn_defect(arn).is_none()
}

/// Whether `arn` names an IAM SAML identity provider: a SAML provider ARN
/// ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::parse_saml_provider_arn`])
/// of an ACCOUNT ([`super::is_account_id`]) whose provider name is one IAM could hold
/// ([`MAX_SAML_PROVIDER_NAME_CHARS`]).
///
/// The account segment is read here because a SAML provider is a resource an account REGISTERS
/// — "the ARN of the SAML provider in IAM that describes the IdP"
/// (`AssumeRoleWithSAMLRequest$PrincipalArn`) — so its ARN carries an account id, never the
/// AWS-owned namespace a published resource lives in that IAM's own parse of the envelope also
/// admits. Reading it is what keeps a value whose account field is no account id — the class a
/// character that is no part of an account id puts it in — a defect of the REQUEST rather than
/// a lookup of a provider no account could hold.
///
/// WHETHER the account registered that provider is a separate question, answered from IAM's own
/// records (`crate::state::saml::registered_provider`): a value that is no provider ARN at all
/// is a defect of the REQUEST, while a well-formed one the account holds no record of is a
/// federation the caller has to establish.
#[must_use]
pub fn names_an_iam_saml_provider(arn: &str) -> bool {
    let names_an_account = ::service_common::arn::parse(arn)
        .is_some_and(|parsed| super::is_account_id(parsed.account));
    names_an_account
        && ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::parse_saml_provider_arn(
            arn,
        )
        .is_some_and(|name| {
            name.chars().count() <= MAX_SAML_PROVIDER_NAME_CHARS
                && saml_provider_name_regex().is_match(name)
        })
}

/// The CONTEXT PROVIDERS a `ProvidedContexts` entry can name, which is what makes a provider
/// ARN one an assertion could have been generated by.
///
/// "The context provider ARN from which the trusted context assertion was generated"
/// (`ProvidedContext$ProviderArn`, this service's model), so the ARN has to name a provider
/// that EXISTS. AWS publishes the trusted identity propagation provider in its own namespace,
/// under the `contextProvider` resource type; the other kind of context an `AssumeRole` can
/// carry is issued by a workload identity provider (`IssueWorkloadIdentityContext`, whose
/// output's `ProviderArn` "is the ARN of the workload identity provider that issued the
/// context"), and that operation is not served here, so no account holds one.
const CONTEXT_PROVIDER_RESOURCE_TYPE: &str = "contextProvider";

/// The context providers published under [`CONTEXT_PROVIDER_RESOURCE_TYPE`]: the Identity
/// Center provider trusted identity propagation issues its context assertions from (AWS *IAM
/// Identity Center* trusted identity propagation, which names
/// `arn:aws:iam::aws:contextProvider/IdentityCenter`).
pub const PUBLISHED_CONTEXT_PROVIDERS: &[&str] = &["IdentityCenter"];

/// Whether `arn` names a context provider that exists: an ARN in the IAM namespace, Region-less
/// as every IAM resource's is, owned by the AWS namespace a published resource lives in, of the
/// context-provider resource type and naming one of the published providers
/// ([`PUBLISHED_CONTEXT_PROVIDERS`]).
///
/// Read through the one ARN parse ([`::service_common::arn`]), so a value that is no ARN, an
/// ARN of another vendor, an ARN of another IAM resource and an ARN of a context provider
/// nobody published are alike: none of them names a provider an assertion could have been
/// generated by.
#[must_use]
pub fn is_context_provider_arn(arn: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse(arn) else {
        return false;
    };
    if parsed.vendor != "iam"
        || !parsed.region.is_empty()
        || parsed.account
            != ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::AWS_MANAGED_POLICY_ACCOUNT
    {
        return false;
    }
    ::service_common::arn::resource_id_of_type(arn, CONTEXT_PROVIDER_RESOURCE_TYPE)
        .is_some_and(|name| PUBLISHED_CONTEXT_PROVIDERS.contains(&name))
}

/// Why a request's `ProvidedContexts` is refused: WHICH member of the pair was wrong, which
/// decides both the error class and the sentence.
///
/// "A list of previously acquired trusted context assertions in the format of a JSON array"
/// (`AssumeRoleRequest$ProvidedContexts`) whose entries carry two members, each with its own
/// modelled constraints — so a malformed provider ARN and an assertion STS will not act on are
/// different refusals, and a caller branching on the class is told whether to fix the request
/// or to acquire another assertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProvidedContextDefect {
    /// A `ProviderArn` that names no context provider: a value outside what `arnType`
    /// admits ([`within_arn_type`]), or one that names any other resource
    /// ([`is_context_provider_arn`]). A request-shape defect of that member, which STS
    /// answers `ValidationError` / HTTP 400.
    ProviderArn,
    /// The assertion itself is one STS will not act on — outside `contextAssertionType`'s own
    /// bounds, or matching no trusted context provider — which is the condition the modelled
    /// `InvalidContextAssertionException` / HTTP 400 is answered for.
    Assertion,
}

impl ProvidedContextDefect {
    /// The sentence AWS refuses this class with: fixed text either way, naming nothing of the
    /// request — an assertion is credential material STS signed, and the provider ARN is not
    /// quoted back any more than any other ARN is ([`INVALID_REQUEST_ARN_MESSAGE`]).
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::ProviderArn => "Invalid ProviderArn.",
            Self::Assertion => "Invalid context assertion.",
        }
    }
}

/// Why the `ProvidedContexts` a request carries is refused, or `None` when it carries none.
///
/// Each half of a `ProvidedContext` is read on its own terms. The provider ARN is read first,
/// against `arnType`'s own constraints ([`within_arn_type`]) and the resource form a context
/// provider's ARN takes ([`is_context_provider_arn`]), because a value that names no context
/// provider is a defect of the REQUEST whichever assertion accompanies it — re-minting an
/// assertion never fixes it. Past that, the assertion decides: a trusted context assertion is
/// "signed and encrypted by Amazon Web Services STS"
/// (`ProvidedContext$ContextAssertion`), this emulator issues none, so every assertion presented
/// to it matches no trusted context provider — the condition the modelled error is answered for
/// — and the mint is refused rather than served under a context this service never granted.
/// `contextAssertionType`'s own length bounds need no separate reading for the same reason: a
/// value outside them earns that very class.
#[must_use]
pub fn provided_context_defect(
    contexts: Option<&[crate::ops::types::ProvidedContext]>,
) -> Option<ProvidedContextDefect> {
    let contexts = contexts.unwrap_or(&[]);
    if contexts.is_empty() {
        return None;
    }
    let malformed_provider = contexts.iter().any(|context| {
        context
            .provider_arn
            .as_deref()
            .is_some_and(|arn| !within_arn_type(arn) || !is_context_provider_arn(arn))
    });
    Some(if malformed_provider {
        ProvidedContextDefect::ProviderArn
    } else {
        ProvidedContextDefect::Assertion
    })
}

/// The OAuth 2.0 identity providers `ProviderId` may name: "currently `www.amazon.com` and
/// `graph.facebook.com` are the only supported identity providers for OAuth 2.0 access tokens"
/// (`AssumeRoleWithWebIdentityRequest$ProviderId`, this service's model), written as the
/// member is — "the fully qualified host component of the domain name", with no URL scheme and
/// no port.
pub const OAUTH_IDENTITY_PROVIDER_HOSTS: &[&str] = &["www.amazon.com", "graph.facebook.com"];

/// How AWS refuses a `ProviderId` it does not recognize, and a `ProviderId` presented with an
/// OpenID Connect ID token: one sentence for the class, which also states what the caller has
/// to change. Fixed text, naming nothing of the request.
pub const UNRECOGNIZED_OAUTH_PROVIDER_MESSAGE: &str =
    "Unrecognized OAuth provider. Do not include a provider parameter when submitting \
     OpenIDConnect ID tokens";

/// Whether an exchange's `ProviderId` is one this operation can act on at all, given the token
/// presented beside it.
///
/// `ProviderId` names the host of an OAUTH 2.0 identity provider, and "do not specify this
/// value for OpenID Connect ID tokens" / "do not specify this value for an OpenID Connect
/// identity provider" (`AssumeRoleWithWebIdentityRequest$ProviderId`) — so the member is
/// refused on two counts: a host that is none of the supported OAuth 2.0 providers
/// ([`OAUTH_IDENTITY_PROVIDER_HOSTS`]) is not a provider this exchange recognizes, and a host
/// named BESIDE an OpenID Connect ID token is a parameter the request may not carry at all.
/// Both are the one class AWS words [`UNRECOGNIZED_OAUTH_PROVIDER_MESSAGE`] for, and both are
/// decided about the PARAMETER rather than about the token, so they are asked before the token
/// is read.
///
/// An OpenID Connect ID token is a JSON Web Token, which is what [`::service_common::jwt`]
/// reads; a request carrying no `ProviderId` names no OAuth provider and is unaffected.
#[must_use]
pub fn unrecognized_oauth_provider(provider_id: Option<&str>, web_identity_token: &str) -> bool {
    let Some(provider_id) = provider_id else {
        return false;
    };
    !OAUTH_IDENTITY_PROVIDER_HOSTS.contains(&provider_id)
        || ::service_common::jwt::read_unsecured(web_identity_token).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a `PolicyArns` entry has to name an IAM managed policy; every other ARN, and
    /// every value that is no ARN, is not one.
    #[test]
    fn only_an_iam_managed_policy_arn_names_a_managed_session_policy() {
        // (case, the ARN, whether it names a managed policy)
        let rows: Vec<(&str, String, bool)> = vec![
            (
                "an AWS-managed policy",
                "arn:aws:iam::aws:policy/ReadOnlyAccess".to_string(),
                true,
            ),
            (
                "an AWS-managed policy under a path",
                "arn:aws:iam::aws:policy/job-function/SystemAdministrator".to_string(),
                true,
            ),
            (
                "an account's own policy",
                "arn:aws:iam::123456789012:policy/session-scope".to_string(),
                true,
            ),
            (
                "an account's own policy under a path",
                "arn:aws:iam::123456789012:policy/team/session-scope".to_string(),
                true,
            ),
            (
                "a policy of another partition",
                "arn:aws-us-gov:iam::123456789012:policy/session-scope".to_string(),
                true,
            ),
            (
                "a policy name at IAM's own maximum",
                format!(
                    "arn:aws:iam::aws:policy/{}",
                    "N".repeat(MAX_POLICY_NAME_CHARS)
                ),
                true,
            ),
            (
                "a policy name one character past IAM's own maximum",
                format!(
                    "arn:aws:iam::aws:policy/{}",
                    "N".repeat(MAX_POLICY_NAME_CHARS + 1)
                ),
                false,
            ),
            (
                "a policy path at IAM's own maximum",
                format!(
                    "arn:aws:iam::aws:policy/{}/Scope",
                    "P".repeat(MAX_POLICY_PATH_CHARS - 2)
                ),
                true,
            ),
            (
                "a policy path one character past IAM's own maximum",
                format!(
                    "arn:aws:iam::aws:policy/{}/Scope",
                    "P".repeat(MAX_POLICY_PATH_CHARS - 1)
                ),
                false,
            ),
            (
                "a policy name outside IAM's own character class",
                "arn:aws:iam::aws:policy/session scope".to_string(),
                false,
            ),
            (
                "an account segment that is no account",
                "arn:aws:iam::nobody:policy/session-scope".to_string(),
                false,
            ),
            (
                "an IAM role",
                "arn:aws:iam::123456789012:role/demo".to_string(),
                false,
            ),
            (
                "an IAM user",
                "arn:aws:iam::123456789012:user/emulator".to_string(),
                false,
            ),
            (
                "a policy ARN of another vendor",
                "arn:aws:s3:::policy/session-scope".to_string(),
                false,
            ),
            (
                "a policy ARN carrying a region",
                "arn:aws:iam:us-east-1:123456789012:policy/session-scope".to_string(),
                false,
            ),
            (
                "a policy ARN naming no policy",
                "arn:aws:iam::aws:policy/".to_string(),
                false,
            ),
            (
                "an ARN truncated at the length floor",
                "arn:aws:iam::aws:pol".to_string(),
                false,
            ),
            ("no ARN at all", "ReadOnlyAccess".to_string(), false),
            ("nothing", String::new(), false),
        ];

        for (case, arn, expected) in rows {
            let managed = is_managed_policy_arn(&arn);
            assert_eq!(
                managed, expected,
                "case {case:?}: expected is_managed_policy_arn to be {expected}, got {managed}"
            );
            let named = [arn.clone()];
            assert_eq!(
                names_a_non_managed_policy(&named),
                !expected,
                "case {case:?}: the list reading must agree with the entry's"
            );
        }
        assert!(
            !names_a_non_managed_policy(&[]),
            "case \"no managed policies named\": a request naming none names no bad one"
        );
    }

    /// RULE: `arnType` admits 20..2048 characters of its own class — so each published bound,
    /// and one past it, decide.
    #[test]
    fn arn_type_admits_its_published_length_range() {
        let body = |characters: usize| "a".repeat(characters);
        // (case, the value, admitted)
        let rows = [
            ("one below the floor", body(ARN_MIN_CHARS - 1), false),
            ("at the floor", body(ARN_MIN_CHARS), true),
            ("one above the floor", body(ARN_MIN_CHARS + 1), true),
            ("at the ceiling", body(ARN_MAX_CHARS), true),
            ("one above the ceiling", body(ARN_MAX_CHARS + 1), false),
            ("nothing at all", String::new(), false),
            (
                "the floor counted in CHARACTERS, not bytes",
                "é".repeat(ARN_MIN_CHARS),
                true,
            ),
            (
                "a control character inside the bounds",
                "arn:aws:iam::aws:p\u{1}li".to_string(),
                false,
            ),
            (
                "the whitespace the pattern names",
                "arn:aws:iam::aws:\t\n\r".to_string(),
                true,
            ),
        ];

        for (case, value, expected) in rows {
            let admitted = within_arn_type(&value);
            assert_eq!(
                admitted, expected,
                "case {case:?}: expected within_arn_type to be {expected}, got {admitted}"
            );
        }
    }

    /// RULE: each half of a `ProvidedContext` is judged on its own terms — a provider ARN
    /// outside `arnType` is the request's defect, and every assertion this service did not
    /// issue is the assertion's.
    #[test]
    fn a_provided_context_is_judged_by_the_member_that_is_wrong() {
        let context = |provider_arn: Option<&str>, assertion: Option<&str>| {
            crate::ops::types::ProvidedContext {
                provider_arn: provider_arn.map(str::to_string),
                context_assertion: assertion.map(str::to_string),
            }
        };
        let identity_center = "arn:aws:iam::aws:contextProvider/IdentityCenter";
        // (case, the contexts, the defect expected)
        let rows: [(&str, Vec<crate::ops::types::ProvidedContext>, Option<ProvidedContextDefect>); 11] = [
            ("no contexts at all", Vec::new(), None),
            (
                "the published Identity Center provider and an assertion",
                vec![context(Some(identity_center), Some("trusted-assertion"))],
                Some(ProvidedContextDefect::Assertion),
            ),
            (
                "an assertion at its own length floor",
                vec![context(Some(identity_center), Some("abcd"))],
                Some(ProvidedContextDefect::Assertion),
            ),
            (
                "a context carrying only an assertion",
                vec![context(None, Some("assertion-without-a-provider"))],
                Some(ProvidedContextDefect::Assertion),
            ),
            (
                "a provider ARN below the length floor",
                vec![context(Some("arn:aws:iam::aws:p"), Some("trusted-assertion"))],
                Some(ProvidedContextDefect::ProviderArn),
            ),
            (
                "a provider ARN naming another IAM resource",
                vec![context(
                    Some("arn:aws:iam::123456789012:role/demo"),
                    Some("trusted-assertion"),
                )],
                Some(ProvidedContextDefect::ProviderArn),
            ),
            (
                "a workload identity provider, which no account holds here",
                vec![context(
                    Some("arn:aws:iam::123456789012:workload-identity-provider/payments"),
                    Some("trusted-assertion"),
                )],
                Some(ProvidedContextDefect::ProviderArn),
            ),
            (
                "a context provider nobody published",
                vec![context(
                    Some("arn:aws:iam::aws:contextProvider/Invented"),
                    Some("trusted-assertion"),
                )],
                Some(ProvidedContextDefect::ProviderArn),
            ),
            (
                "the published provider padded to the length ceiling",
                vec![context(
                    Some(&format!(
                        "{identity_center}{}",
                        "A".repeat(ARN_MAX_CHARS - identity_center.len())
                    )),
                    Some("trusted-assertion"),
                )],
                Some(ProvidedContextDefect::ProviderArn),
            ),
            (
                "a provider ARN above the length ceiling",
                vec![context(
                    Some(&"a".repeat(ARN_MAX_CHARS + 1)),
                    Some("trusted-assertion"),
                )],
                Some(ProvidedContextDefect::ProviderArn),
            ),
            (
                "the second of two contexts naming a malformed provider",
                vec![
                    context(Some(identity_center), Some("first-assertion")),
                    context(Some("arn:aws:iam::aws:p"), Some("second-assertion")),
                ],
                Some(ProvidedContextDefect::ProviderArn),
            ),
        ];

        for (case, contexts, expected) in rows {
            let defect = provided_context_defect(Some(&contexts));
            assert_eq!(
                defect, expected,
                "case {case:?}: expected {expected:?}, got {defect:?}"
            );
        }
    }

    /// RULE: an ARN-valued member tells ONE class of value apart from the rest — a value that
    /// addresses a resource of the member's form and is TOO LONG to name one is refused as a
    /// defect of THAT resource, and every other value that names no such resource as a defect
    /// of the request's ARN.
    ///
    /// The rows span what the rule generalises over: which MEMBER carries the value (the role
    /// ARN of a mint, a managed session policy's ARN), which side of the name's length bound
    /// the value sits on, and every other way a value fails to name the resource (no ARN,
    /// another vendor, another resource type, a Region where the form carries none, an account
    /// segment that is no account, a character the name's own class excludes).
    #[test]
    fn an_arn_too_long_to_name_its_resource_is_the_resources_own_defect() {
        let account = "123456789012";
        let role_prefix = format!("arn:aws:iam::{account}:role/");
        // (case, the role ARN, the defect expected)
        let role_rows: Vec<(&str, String, Option<RoleArnDefect>)> = vec![
            (
                "a role ARN of this account",
                format!("{role_prefix}demo"),
                None,
            ),
            (
                "a role name at IAM's own maximum",
                format!("{role_prefix}{}", "R".repeat(MAX_ROLE_NAME_CHARS)),
                None,
            ),
            (
                "a role name one character past IAM's own maximum",
                format!("{role_prefix}{}", "R".repeat(MAX_ROLE_NAME_CHARS + 1)),
                Some(RoleArnDefect::UnusableRoleName),
            ),
            (
                "a role ARN padded to `arnType`'s own ceiling",
                format!(
                    "{role_prefix}{}",
                    "R".repeat(ARN_MAX_CHARS - role_prefix.chars().count())
                ),
                Some(RoleArnDefect::UnusableRoleName),
            ),
            (
                "a role name outside IAM's own character class",
                format!("{role_prefix}a role"),
                Some(RoleArnDefect::NotARoleArn),
            ),
            (
                "a role name carrying a character a name may not",
                format!("{role_prefix}demo\u{7F}"),
                Some(RoleArnDefect::NotARoleArn),
            ),
            (
                "an ARN truncated at the length floor",
                "arn:aws:iam::aws:rol".to_string(),
                Some(RoleArnDefect::NotARoleArn),
            ),
            (
                "an IAM user",
                format!("arn:aws:iam::{account}:user/emulator"),
                Some(RoleArnDefect::NotARoleArn),
            ),
            (
                "a role ARN carrying a Region",
                format!("arn:aws:iam:us-east-1:{account}:role/demo"),
                Some(RoleArnDefect::NotARoleArn),
            ),
            (
                "no ARN at all",
                "r".repeat(ARN_MIN_CHARS),
                Some(RoleArnDefect::NotARoleArn),
            ),
            ("nothing", String::new(), Some(RoleArnDefect::NotARoleArn)),
        ];
        for (case, arn, expected) in role_rows {
            let defect = role_arn_defect(&arn);
            assert_eq!(
                defect, expected,
                "case {case:?}: expected {expected:?}, got {defect:?}"
            );
            assert_eq!(
                names_an_iam_role(&arn),
                expected.is_none(),
                "case {case:?}: the two readings of the member must agree"
            );
        }

        let quoting = |arn: &str| {
            format!("The specified ARN in the PolicyArns parameter is not valid: {arn}.")
        };
        let managed = "arn:aws:iam::aws:policy/ReadOnlyAccess".to_string();
        let over_the_name_bound = format!(
            "arn:aws:iam::{account}:policy/{}",
            "N".repeat(MAX_POLICY_NAME_CHARS + 1)
        );
        let over_the_path_bound = format!(
            "arn:aws:iam::{account}:policy/{}/scope",
            "p".repeat(MAX_POLICY_PATH_CHARS)
        );
        // (case, the ARNs named as managed session policies, the sentence expected)
        let policy_rows: Vec<(&str, Vec<String>, Option<String>)> = vec![
            ("none named", Vec::new(), None),
            ("a managed policy", vec![managed.clone()], None),
            (
                "a policy name at IAM's own maximum",
                vec![format!(
                    "arn:aws:iam::{account}:policy/{}",
                    "N".repeat(MAX_POLICY_NAME_CHARS)
                )],
                None,
            ),
            (
                "a policy name one character past IAM's own maximum",
                vec![over_the_name_bound.clone()],
                Some(quoting(&over_the_name_bound)),
            ),
            (
                "a policy path past IAM's own maximum",
                vec![over_the_path_bound.clone()],
                Some(quoting(&over_the_path_bound)),
            ),
            (
                "a policy name outside IAM's own character class",
                vec![format!("arn:aws:iam::{account}:policy/session scope")],
                Some(NOT_A_MANAGED_POLICY_ARN_MESSAGE.to_string()),
            ),
            (
                "an IAM role",
                vec![format!("arn:aws:iam::{account}:role/demo")],
                Some(NOT_A_MANAGED_POLICY_ARN_MESSAGE.to_string()),
            ),
            (
                "an account segment that is no account",
                vec!["arn:aws:iam::nobody:policy/session-scope".to_string()],
                Some(NOT_A_MANAGED_POLICY_ARN_MESSAGE.to_string()),
            ),
            (
                "an ARN truncated at the length floor",
                vec!["arn:aws:iam::aws:pol".to_string()],
                Some(NOT_A_MANAGED_POLICY_ARN_MESSAGE.to_string()),
            ),
            (
                "a managed policy beside one too long to name a policy",
                vec![managed.clone(), over_the_name_bound.clone()],
                Some(quoting(&over_the_name_bound)),
            ),
        ];
        for (case, arns, expected) in policy_rows {
            let stated = policy_arn_defect(&arns).map(PolicyArnDefect::message);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
            assert_eq!(
                names_a_non_managed_policy(&arns),
                expected.is_some(),
                "case {case:?}: the two readings of the member must agree"
            );
        }
    }

    /// RULE: `ProviderId` names one of the supported OAuth 2.0 provider hosts, and is not
    /// carried at all beside an OpenID Connect ID token.
    #[test]
    fn a_provider_id_is_recognized_only_for_an_oauth_access_token() {
        // A readable JSON Web Token: an OpenID Connect ID token's form, built from the
        // segments `jwt::read_unsecured` reads rather than from a recorded value.
        let header = ::service_common::jwt::encode_base64url(br#"{"alg":"RS256"}"#);
        let claims = ::service_common::jwt::encode_base64url(br#"{"iss":"https://idp.example"}"#);
        let id_token = format!("{header}.{claims}.c2lnbmF0dXJl");
        let access_token = "Atza|IQEBLjAsAhQ5zvEMpcJtest";
        // (case, the ProviderId, the token presented, refused)
        let rows = [
            ("no provider named", None, access_token, false),
            (
                "no provider named beside an ID token",
                None,
                id_token.as_str(),
                false,
            ),
            (
                "a supported provider with an access token",
                Some("www.amazon.com"),
                access_token,
                false,
            ),
            (
                "the other supported provider with an access token",
                Some("graph.facebook.com"),
                access_token,
                false,
            ),
            (
                "a supported provider beside an ID token",
                Some("www.amazon.com"),
                id_token.as_str(),
                true,
            ),
            (
                "an OpenID Connect issuer host",
                Some("accounts.google.com"),
                access_token,
                true,
            ),
            (
                "a supported provider spelled as a URL",
                Some("https://www.amazon.com"),
                access_token,
                true,
            ),
            (
                "a supported provider carrying a port",
                Some("www.amazon.com:443"),
                access_token,
                true,
            ),
            ("a host of nobody", Some("idp.example"), access_token, true),
        ];

        for (case, provider_id, token, expected) in rows {
            let refused = unrecognized_oauth_provider(provider_id, token);
            assert_eq!(
                refused, expected,
                "case {case:?}: expected unrecognized_oauth_provider to be {expected}, got \
                 {refused}"
            );
        }
    }
}
