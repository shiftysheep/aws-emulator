// SPDX-License-Identifier: CC0-1.0

//! The modelled constraints this model declares at the members of a UNION, applied.
//!
//! # The rule
//!
//! A member's `@length` and `@pattern` are rules about the REQUEST: a value outside one is
//! refused with the modelled `ValidationException` (HTTP 400) in the one constraint envelope
//! this service states every such refusal in ([`crate::service::stated_refusal`]), before any
//! state this service holds is read or written. That holds for every member a model declares
//! one at, wherever in the request that member sits.
//!
//! # The gap this closes
//!
//! The framework's validating walk reads a member's constraints off that member's own SCHEMA,
//! and the schema generated for a UNION's member carries none: a union member is emitted as a
//! bare member schema with no trait map at all, where a structure member's schema carries the
//! constraint traits captured for it. So every requirement the model states at a union member
//! reaches no request: a value the real service refuses as invalid input instead travels into
//! a handler, which can only answer it from a state lookup — a different error class, a
//! different status, and a diagnostic about the state rather than about the request. (The
//! expression at this model's identifier member would go unapplied even if the schema carried
//! it: the engine the boundary compiles a `@pattern` with has no look-around, and an
//! expression it cannot compile is treated there as satisfied.)
//!
//! The same bare member schema is what a COLLECTION-typed union member is written against, so
//! neither that collection's own `@length` nor the constraints its element shape declares
//! reaches a request either — the walk reads an element's requirements off the collection
//! member it descended from, which here carries nothing.
//!
//! # What is this module's, and what is not
//!
//! Only the TABLE of what the model declares at each union member is written here, together
//! with the member names a clause's path is built from, each entry citing the model query it
//! was read from. Everything else is shared:
//!
//! * whether a value satisfies an expression is asked of the workspace's one home for an
//!   expression the boundary does not apply
//!   (`service_common::unapplied_patterns::modelled_pattern_admits`), so a value is admitted
//!   here exactly where it is admitted for every other service of this tree;
//! * the clause each violation states is the framework's own, and the envelope around it and
//!   the value half it withholds are [`crate::service::stated_refusal`]'s — the same wording a
//!   refusal the boundary DID find is stated in;
//! * the member path a clause names is spelled by the framework's own path builder
//!   (`aws_smithy_schema_server::constraints::path`), so a position under a union reads as the
//!   validating walk would have reported it; and
//! * the order two clauses about one member are stated in is the shared merge's
//!   (`service_common::unapplied_patterns::stated_together`).

use ::aws_smithy_schema::Schema;
use ::aws_smithy_schema_server::constraints::{path, Violation, ViolationKind};
use ::smithy_server_runtime::Refusal;

use crate::ops::types::{
    AuthorizerConfiguration, ClaimMatchValueType, DiscoveryConfiguration, Identifier,
    PrivateEndpoint, Provenance, SelfManagedLatticeResource, SourceDetails,
    UpdatedDiscoveryConfiguration,
};

/// What the model declares the value of one union member has to satisfy: the `@length` bounds
/// it carries and the `@pattern` expression it has to match, as the model writes it.
#[derive(Debug, Clone, Copy)]
pub struct Declared {
    /// `@length`'s inclusive minimum, in characters for a string and in elements for a
    /// collection, where the member declares one.
    pub min_length: Option<i64>,
    /// `@length`'s inclusive maximum, in the same unit, where the member declares one.
    pub max_length: Option<i64>,
    /// The `@pattern` expression, as the model writes it, where the member declares one.
    pub pattern: Option<&'static str>,
}

/// The expression `DomainName` declares, exactly as the model writes it
/// (`smithy_query(query="shape", shape="DomainName")`). Its leading look-around states the
/// value's whole size and the rest states the labels: "the name must have at least two
/// labels", the last of which is a top-level label of 2 to 63 letters.
const DOMAIN_NAME_PATTERN: &str =
    r"^(?=.{1,253}$)([a-zA-Z0-9]([a-zA-Z0-9-]{0,61}[a-zA-Z0-9])?\.)+[a-zA-Z]{2,63}$";

/// What `Identifier$domain` declares — the one member the publisher identifier union carries,
/// and the one value GA names a publisher by: `DomainName`'s `@length(1, 253)` and its
/// expression (`smithy_query(query="shape", shape="Identifier")`).
const DOMAIN_NAME: Declared = Declared {
    min_length: Some(1),
    max_length: Some(253),
    pattern: Some(DOMAIN_NAME_PATTERN),
};

/// The class of characters a claim match value is drawn from, exactly as the model writes it
/// at `ClaimMatchValueType$matchValueString`
/// (`smithy_query(query="shape", shape="ClaimMatchValueType")`).
const MATCH_VALUE_PATTERN: &str = r"^[A-Za-z0-9_.:/-]+$";

/// What `ClaimMatchValueType$matchValueString` declares: `@length(1, 255)` and
/// [`MATCH_VALUE_PATTERN`] (`smithy_query(query="shape", shape="ClaimMatchValueType")`).
const MATCH_VALUE_STRING: Declared = Declared {
    min_length: Some(1),
    max_length: Some(255),
    pattern: Some(MATCH_VALUE_PATTERN),
};

/// What `ClaimMatchValueType$matchValueStringList` declares for the LIST ITSELF: `@length(min:
/// 1)`, counted in elements — a claim matched against a list of values is matched against at
/// least one (`smithy_query(query="shape", shape="ClaimMatchValueType")`).
const MATCH_VALUE_STRING_LIST: Declared = Declared {
    min_length: Some(1),
    max_length: None,
    pattern: None,
};

/// What each ELEMENT of that list declares (`MatchValueStringList$member`, which targets
/// `MatchValueString`): the same requirements a single match value carries
/// (`smithy_query(query="shape", shape="MatchValueStringList")`).
const MATCH_VALUE_STRING_ELEMENT: Declared = MATCH_VALUE_STRING;

/// The expression `SelfManagedLatticeResource$resourceConfigurationIdentifier` declares,
/// exactly as the model writes it
/// (`smithy_query(query="shape", shape="SelfManagedLatticeResource")`): a VPC Lattice resource
/// configuration named either by its bare id or by its ARN.
const RESOURCE_CONFIGURATION_IDENTIFIER_PATTERN: &str = r"^((rcfg-[0-9a-z]{17})|(arn:[a-z0-9\-]+:vpc-lattice:[a-zA-Z0-9\-]+:\d{12}:resourceconfiguration/rcfg-[0-9a-z]{17}))$";

/// What `SelfManagedLatticeResource$resourceConfigurationIdentifier` declares: `@length(20,
/// 2048)` and [`RESOURCE_CONFIGURATION_IDENTIFIER_PATTERN`]
/// (`smithy_query(query="shape", shape="SelfManagedLatticeResource")`).
const RESOURCE_CONFIGURATION_IDENTIFIER: Declared = Declared {
    min_length: Some(20),
    max_length: Some(2048),
    pattern: Some(RESOURCE_CONFIGURATION_IDENTIFIER_PATTERN),
};

/// The greatest number of clauses one refusal states, which is also what the framework's own
/// walk stops collecting at (`service_common::validation::MAX_VIOLATIONS`): the clause count of
/// one message stays a constant of this tree rather than something a request chooses, and no
/// collection below walks further once that many are in hand, since the merge would drop them.
const MOST_CLAUSES: usize = ::service_common::validation::MAX_VIOLATIONS;

/// The whole table, by the absolute member id the model names each member with
/// (`"ns#Shape$member"`): every member of a UNION this model declares a `@length` or a
/// `@pattern` at, and the element shape of the one such member that is a collection.
///
/// It is published so one suite can re-derive it FROM the model file rather than trust it
/// (`tests/all/union_member_constraint_table.rs`): a union member the model constrains later, or
/// one whose bounds or expression change, fails there instead of silently reaching a handler
/// unapplied.
pub const DECLARED_AT_UNION_MEMBERS: &[(&str, Declared)] = &[
    (
        "com.amazonaws.agentregistrycontrol#ClaimMatchValueType$matchValueString",
        MATCH_VALUE_STRING,
    ),
    (
        "com.amazonaws.agentregistrycontrol#ClaimMatchValueType$matchValueStringList",
        MATCH_VALUE_STRING_LIST,
    ),
    (
        "com.amazonaws.agentregistrycontrol#Identifier$domain",
        DOMAIN_NAME,
    ),
    (
        "com.amazonaws.agentregistrycontrol#MatchValueStringList$member",
        MATCH_VALUE_STRING_ELEMENT,
    ),
    (
        "com.amazonaws.agentregistrycontrol#SelfManagedLatticeResource$resourceConfigurationIdentifier",
        RESOURCE_CONFIGURATION_IDENTIFIER,
    ),
];

/// The Smithy member name the publisher identifier union carries its domain at.
const DOMAIN_MEMBER: &str = "domain";

/// The Smithy member names on the way from an operation's input down to a constrained union
/// member, as the model spells them (`smithy_query(query="closure",
/// operation="CreateRegistry")` and `smithy_query(query="closure",
/// operation="CreateRegistryRecord")`). A clause's path is built from these, so it names the
/// position the validating walk would have reported the value at.
mod member {
    /// `DiscoveryConfiguration$authorizerConfiguration`, and the same member of
    /// `UpdatedDiscoveryConfiguration`, `AgentCoreRuntimeSourceDetails` and
    /// `AgentCoreGatewaySourceDetails`.
    pub const AUTHORIZER_CONFIGURATION: &str = "authorizerConfiguration";
    /// `UpdatedAuthorizerConfiguration$optionalValue` — the patch wrapper an update carries
    /// the authorizer configuration inside.
    pub const OPTIONAL_VALUE: &str = "optionalValue";
    /// `AuthorizerConfiguration$customJWTAuthorizer`.
    pub const CUSTOM_JWT_AUTHORIZER: &str = "customJWTAuthorizer";
    /// `CustomJWTAuthorizerConfiguration$customClaims`.
    pub const CUSTOM_CLAIMS: &str = "customClaims";
    /// `CustomClaimValidationType$authorizingClaimMatchValue`.
    pub const AUTHORIZING_CLAIM_MATCH_VALUE: &str = "authorizingClaimMatchValue";
    /// `AuthorizingClaimMatchValueType$claimMatchValue`.
    pub const CLAIM_MATCH_VALUE: &str = "claimMatchValue";
    /// `ClaimMatchValueType$matchValueString`.
    pub const MATCH_VALUE_STRING: &str = "matchValueString";
    /// `ClaimMatchValueType$matchValueStringList`.
    pub const MATCH_VALUE_STRING_LIST: &str = "matchValueStringList";
    /// `CustomJWTAuthorizerConfiguration$privateEndpoint`, and
    /// `PrivateEndpointOverride$privateEndpoint`.
    pub const PRIVATE_ENDPOINT: &str = "privateEndpoint";
    /// `CustomJWTAuthorizerConfiguration$privateEndpointOverrides`.
    pub const PRIVATE_ENDPOINT_OVERRIDES: &str = "privateEndpointOverrides";
    /// `PrivateEndpoint$selfManagedLatticeResource`.
    pub const SELF_MANAGED_LATTICE_RESOURCE: &str = "selfManagedLatticeResource";
    /// `SelfManagedLatticeResource$resourceConfigurationIdentifier`.
    pub const RESOURCE_CONFIGURATION_IDENTIFIER: &str = "resourceConfigurationIdentifier";
    /// `Provenance$sourceDetails`.
    pub const SOURCE_DETAILS: &str = "sourceDetails";
    /// `SourceDetails$agentcoreRuntime`.
    pub const AGENTCORE_RUNTIME: &str = "agentcoreRuntime";
    /// `SourceDetails$agentcoreGateway`.
    pub const AGENTCORE_GATEWAY: &str = "agentcoreGateway";
}

/// The whole message refusing the `Identifier` an operation's input carries at the member
/// `member`, or `None` where every constraint the model declares for the member that
/// identifier sets holds.
///
/// `input_schema` is that operation's own input schema, which the shared merge places the
/// clauses of one request by: a clause is stated where its member is declared, so a refusal
/// reads the same whichever walk found it.
pub fn identifier_refusal(
    input_schema: &'static Schema,
    member: &str,
    identifier: &Identifier,
) -> Option<String> {
    let mut violations = Vec::new();
    identifier_violations(&path::member(member), identifier, &mut violations);
    stated(input_schema, violations)
}

/// The whole message refusing the `DiscoveryConfiguration` an operation's input carries at the
/// member `member`, or `None` where every constraint the model declares under it holds.
///
/// The authorizer configuration is where this model's constrained union members sit below a
/// registry's discovery settings; see [`authorizer_configuration_violations`].
pub fn discovery_configuration_refusal(
    input_schema: &'static Schema,
    member: &str,
    configuration: &DiscoveryConfiguration,
) -> Option<String> {
    let mut violations = Vec::new();
    if let Some(authorizer) = configuration.authorizer_configuration.as_ref() {
        let at = path::join(&[
            path::member(member),
            path::member(member::AUTHORIZER_CONFIGURATION),
        ]);
        authorizer_configuration_violations(&at, authorizer, &mut violations);
    }
    stated(input_schema, violations)
}

/// [`discovery_configuration_refusal`] for the UPDATE form of that structure, whose authorizer
/// configuration sits one member deeper: a patch names the value it would set inside
/// `UpdatedAuthorizerConfiguration$optionalValue`. The configuration below that member is the
/// same shape, held to the same requirements.
pub fn updated_discovery_configuration_refusal(
    input_schema: &'static Schema,
    member: &str,
    configuration: &UpdatedDiscoveryConfiguration,
) -> Option<String> {
    let mut violations = Vec::new();
    if let Some(authorizer) = configuration
        .authorizer_configuration
        .as_ref()
        .and_then(|patch| patch.optional_value.as_ref())
    {
        let at = path::join(&[
            path::member(member),
            path::member(member::AUTHORIZER_CONFIGURATION),
            path::member(member::OPTIONAL_VALUE),
        ]);
        authorizer_configuration_violations(&at, authorizer, &mut violations);
    }
    stated(input_schema, violations)
}

/// The whole message refusing the provenance lineage an operation's input carries at the
/// member `member`, or `None` where every constraint the model declares under it holds.
///
/// A lineage entry's source details carry the authorizer configuration of the resource the
/// record was detected from, so the same constrained union members are reachable through it as
/// through a registry's discovery settings.
pub fn provenance_refusal(
    input_schema: &'static Schema,
    member: &str,
    provenance: &[Provenance],
) -> Option<String> {
    let mut violations = Vec::new();
    for (position, entry) in provenance.iter().enumerate() {
        if violations.len() >= MOST_CLAUSES {
            break;
        }
        let Some(details) = entry.source_details.as_ref() else {
            continue;
        };
        let at = path::join(&[
            path::member(member),
            path::element(position + 1),
            path::member(member::SOURCE_DETAILS),
        ]);
        source_details_violations(&at, details, &mut violations);
    }
    stated(input_schema, violations)
}

/// Every clause the identifier at the member path `at` breaks.
///
/// The union's members, each with what the model declares at it. `domain` is the only one GA
/// supports; another identifier type arrives as another member with its own entry.
fn identifier_violations(at: &str, identifier: &Identifier, out: &mut Vec<Violation>) {
    match identifier {
        Identifier::Domain(domain) => {
            let at = under(at, DOMAIN_MEMBER);
            out.extend(violations_at(&at, &DOMAIN_NAME, domain));
        }
    }
}

/// Every clause the source details at the member path `at` break.
///
/// Two of this union's members carry an authorizer configuration; the other three describe
/// their source with members the model declares no constraint at.
fn source_details_violations(at: &str, details: &SourceDetails, out: &mut Vec<Violation>) {
    let authorizer = match details {
        SourceDetails::agentcoreRuntime(runtime) => runtime
            .authorizer_configuration
            .as_ref()
            .map(|configuration| (member::AGENTCORE_RUNTIME, configuration)),
        SourceDetails::agentcoreGateway(gateway) => gateway
            .authorizer_configuration
            .as_ref()
            .map(|configuration| (member::AGENTCORE_GATEWAY, configuration)),
        SourceDetails::quickAgent(_)
        | SourceDetails::devopsAgentAgentSpace(_)
        | SourceDetails::eksDeployment(_) => None,
    };
    if let Some((source, configuration)) = authorizer {
        let at = path::join(&[
            at.to_string(),
            path::member(source),
            path::member(member::AUTHORIZER_CONFIGURATION),
        ]);
        authorizer_configuration_violations(&at, configuration, out);
    }
}

/// Every clause the authorizer configuration at the member path `at` breaks.
///
/// Two positions under a custom JWT authorizer reach a constrained union member: the value a
/// custom claim is matched against, and the private endpoint the authorizer's discovery
/// traffic takes — the latter both as the authorizer's own endpoint and as the endpoint an
/// override names for one domain.
fn authorizer_configuration_violations(
    at: &str,
    configuration: &AuthorizerConfiguration,
    out: &mut Vec<Violation>,
) {
    let AuthorizerConfiguration::customJWTAuthorizer(jwt) = configuration;
    let at = under(at, member::CUSTOM_JWT_AUTHORIZER);
    if let Some(claims) = jwt.custom_claims.as_deref() {
        let claims_at = under(&at, member::CUSTOM_CLAIMS);
        for (position, claim) in claims.iter().enumerate() {
            if out.len() >= MOST_CLAUSES {
                break;
            }
            let value_at = path::join(&[
                claims_at.clone(),
                path::element(position + 1),
                path::member(member::AUTHORIZING_CLAIM_MATCH_VALUE),
                path::member(member::CLAIM_MATCH_VALUE),
            ]);
            claim_match_value_violations(
                &value_at,
                &claim.authorizing_claim_match_value.claim_match_value,
                out,
            );
        }
    }
    if let Some(endpoint) = jwt.private_endpoint.as_ref() {
        private_endpoint_violations(&under(&at, member::PRIVATE_ENDPOINT), endpoint, out);
    }
    if let Some(overrides) = jwt.private_endpoint_overrides.as_deref() {
        let overrides_at = under(&at, member::PRIVATE_ENDPOINT_OVERRIDES);
        for (position, override_entry) in overrides.iter().enumerate() {
            if out.len() >= MOST_CLAUSES {
                break;
            }
            let endpoint_at = path::join(&[
                overrides_at.clone(),
                path::element(position + 1),
                path::member(member::PRIVATE_ENDPOINT),
            ]);
            private_endpoint_violations(&endpoint_at, &override_entry.private_endpoint, out);
        }
    }
}

/// Every clause the claim match value at the member path `at` breaks.
///
/// A single value is held to what the member declares for it; a LIST of values is held to the
/// member's own bound, counted in elements, and each of its elements to what the list's element
/// shape declares — the two requirements the walk reads off a collection member it descended
/// from, which under a union carries neither.
fn claim_match_value_violations(at: &str, value: &ClaimMatchValueType, out: &mut Vec<Violation>) {
    match value {
        ClaimMatchValueType::matchValueString(single) => {
            let at = under(at, member::MATCH_VALUE_STRING);
            out.extend(violations_at(&at, &MATCH_VALUE_STRING, single));
        }
        ClaimMatchValueType::matchValueStringList(values) => {
            let at = under(at, member::MATCH_VALUE_STRING_LIST);
            out.extend(collection_violations_at(
                &at,
                &MATCH_VALUE_STRING_LIST,
                values.len(),
            ));
            for (position, value) in values.iter().enumerate() {
                if out.len() >= MOST_CLAUSES {
                    break;
                }
                let element_at = path::join(&[at.clone(), path::element(position + 1)]);
                out.extend(violations_at(
                    &element_at,
                    &MATCH_VALUE_STRING_ELEMENT,
                    value,
                ));
            }
        }
    }
}

/// Every clause the private endpoint at the member path `at` breaks.
///
/// A self-managed endpoint names a VPC Lattice resource configuration, the one member of that
/// union and the one the model constrains; a service-managed endpoint is a structure whose own
/// members the framework's walk reaches.
fn private_endpoint_violations(at: &str, endpoint: &PrivateEndpoint, out: &mut Vec<Violation>) {
    match endpoint {
        PrivateEndpoint::selfManagedLatticeResource(lattice) => {
            let SelfManagedLatticeResource::resourceConfigurationIdentifier(identifier) = lattice;
            let at = path::join(&[
                at.to_string(),
                path::member(member::SELF_MANAGED_LATTICE_RESOURCE),
                path::member(member::RESOURCE_CONFIGURATION_IDENTIFIER),
            ]);
            out.extend(violations_at(
                &at,
                &RESOURCE_CONFIGURATION_IDENTIFIER,
                identifier,
            ));
        }
        PrivateEndpoint::managedVpcResource(_) => {}
    }
}

/// The member path one step below `at`, for the Smithy member named `segment`.
fn under(at: &str, segment: &str) -> String {
    path::join(&[at.to_string(), path::member(segment)])
}

/// Every constraint of `declared` the value `value` at the member path `at` breaks, as the
/// violations a refusal is stated over.
///
/// A `@length` counts a string's CHARACTERS, which is what the framework's own check counts;
/// the expression is a model constant and is evaluated by the shared home for one the boundary
/// does not apply, which leaves a value admitted where no engine it reaches can decide the
/// expression at all — the framework's own treatment.
fn violations_at(at: &str, declared: &Declared, value: &str) -> Vec<Violation> {
    let mut violations = bounds_at(at, declared, value.chars().count() as i64, value);
    if let Some(pattern) = declared.pattern.filter(|pattern| {
        !::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
    }) {
        violations.push(violation(
            at,
            ViolationKind::Pattern(pattern.to_string()),
            value,
        ));
    }
    violations
}

/// Every `@length` bound of `declared` the COLLECTION of `count` elements at the member path
/// `at` breaks.
///
/// A collection's `@length` counts its ELEMENTS, and the framework's own check shows the
/// collection by that count rather than by its contents, which is the rendering reused here so
/// a clause reads the same whichever walk found it.
fn collection_violations_at(at: &str, declared: &Declared, count: usize) -> Vec<Violation> {
    bounds_at(at, declared, count as i64, &format!("{count} items"))
}

/// Every `@length` bound of `declared` a value of size `length` at the member path `at`
/// breaks, with `shown` the rendering of the value a clause would echo.
///
/// The two bounds are mutually exclusive, so at most one clause comes back.
fn bounds_at(at: &str, declared: &Declared, length: i64, shown: &str) -> Vec<Violation> {
    let mut violations = Vec::new();
    if let Some(min) = declared.min_length.filter(|min| length < *min) {
        violations.push(violation(at, ViolationKind::MinLength(min), shown));
    }
    if let Some(max) = declared.max_length.filter(|max| length > *max) {
        violations.push(violation(at, ViolationKind::MaxLength(max), shown));
    }
    violations
}

/// One violation of `kind` at the member path `at`, for the value the request submitted.
///
/// The value travels on the violation as the framework's own walk records it, elided to the
/// framework's echo bound; whether a clause STATES it is
/// [`crate::service::stated_refusal`]'s choice, which is how a clause stated here and a clause
/// stated at the boundary say the same thing.
fn violation(at: &str, kind: ViolationKind, value: &str) -> Violation {
    Violation {
        path: at.to_string(),
        kind,
        value: Some(::service_common::validation::quoted_echo(value).into_owned()),
        sensitive: false,
    }
}

/// The whole message a refusal over `violations` states, and `None` for a request that breaks
/// nothing.
///
/// The clauses are placed by the shared merge — each where its member is declared in
/// `input_schema`, and a member's `@pattern` requirement before its bounds, which is the order
/// a request breaking both is reported in — and worded by this service's one constraint
/// envelope.
fn stated(input_schema: &'static Schema, violations: Vec<Violation>) -> Option<String> {
    if violations.is_empty() {
        return None;
    }
    let stated =
        ::service_common::unapplied_patterns::stated_together(input_schema, Vec::new(), violations);
    crate::service::stated_refusal(&Refusal::Invalid(stated)).map(|refused| refused.message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        AuthorizingClaimMatchValueType, CustomClaimValidationType,
        CustomJWTAuthorizerConfiguration,
    };

    /// RULE: a value outside what the model declares at a union member is refused, and the
    /// clause names the member path and the requirement and states no value.
    ///
    /// The rows differ along what the expression generalises over — how many labels the domain
    /// has, the characters each label holds, where a hyphen sits, and the length of the
    /// top-level label — and along the bound: the empty value, and a value one character past
    /// the member's declared ceiling.
    #[test]
    fn a_domain_outside_the_declared_class_is_the_clause_stated() {
        let longest_label = "a".repeat(63);
        // (case, the domain, the requirements stated for it)
        let rows: Vec<(&str, String, Vec<&str>)> = vec![
            ("an apex domain", "acme.example".to_string(), vec![]),
            ("a subdomain", "tools.acme.example".to_string(), vec![]),
            (
                "digits and hyphens inside a label",
                "probe-7-agents2.example.com".to_string(),
                vec![],
            ),
            (
                "the longest top-level label the expression admits",
                format!("acme.{longest_label}"),
                vec![],
            ),
            (
                "a single label, which has no top-level label",
                "localhost".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a trailing dot, which leaves no top-level label",
                "acme.example.".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a one-character top-level label, shorter than the expression admits",
                "acme.e".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a digit-only top-level label, which is no top-level label",
                "acme.123".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "a label opening with a hyphen",
                "-acme.example".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "an underscore, outside every label's class",
                "acme_tools.example".to_string(),
                vec!["Member must satisfy regular expression pattern"],
            ),
            (
                "the empty value, which is under the declared minimum",
                String::new(),
                vec![
                    "Member must satisfy regular expression pattern",
                    "Member must have length greater than or equal to 1",
                ],
            ),
            (
                "a value one character past the declared ceiling",
                format!("{}.example", "a".repeat(247)),
                vec![
                    "Member must satisfy regular expression pattern",
                    "Member must have length less than or equal to 253",
                ],
            ),
        ];

        for (case, domain, requirements) in rows {
            let stated = identifier_refusal(
                crate::ops::types::CREATE_PUBLISHER_INPUT_SCHEMA,
                "value",
                &Identifier::Domain(domain.clone()),
            );
            assert_clauses(case, &stated, "value.domain", &requirements, &domain);
        }
    }

    /// RULE: the same holds for every OTHER member this model declares a constraint at — the
    /// value a custom claim is matched against and the resource configuration a self-managed
    /// private endpoint names — wherever in the request that member sits.
    ///
    /// The rows differ along which member carries the value, along what the member declares
    /// (a character class, a two-branch expression, each bound of a `@length`) and along what
    /// about the value breaks it, so the refusal follows from the declared requirements rather
    /// than from one request.
    #[test]
    fn a_value_outside_what_another_union_member_declares_is_the_clause_stated() {
        let claim_value_at =
            "discoveryConfiguration.authorizerConfiguration.customJWTAuthorizer.customClaims.1.\
             member.authorizingClaimMatchValue.claimMatchValue";
        let string_at = format!("{claim_value_at}.matchValueString");
        let list_at = format!("{claim_value_at}.matchValueStringList");
        let endpoint_at = "discoveryConfiguration.authorizerConfiguration.customJWTAuthorizer.\
                           privateEndpoint.selfManagedLatticeResource.\
                           resourceConfigurationIdentifier"
            .to_string();
        // A resource configuration id the expression admits: `rcfg-` and 17 lowercase
        // alphanumerics, which is also 22 characters — past the declared minimum of 20.
        let configuration_id = "rcfg-0a1b2c3d4e5f60718";
        // (case, the configuration under test, the member path a clause names, the
        //  requirements stated for it, the value a clause must not echo)
        let rows: Vec<(&str, DiscoveryConfiguration, String, Vec<&str>, String)> = vec![
            (
                "a match value drawn from the declared class",
                claim_matching(ClaimMatchValueType::matchValueString(
                    "engineering_dept-7".to_string(),
                )),
                string_at.clone(),
                vec![],
                String::new(),
            ),
            (
                "a match value holding a character outside the declared class",
                claim_matching(ClaimMatchValueType::matchValueString(
                    "has spaces & punctuation".to_string(),
                )),
                string_at.clone(),
                vec!["Member must satisfy regular expression pattern"],
                "has spaces & punctuation".to_string(),
            ),
            (
                "the empty match value, which is under the declared minimum",
                claim_matching(ClaimMatchValueType::matchValueString(String::new())),
                string_at.clone(),
                vec![
                    "Member must satisfy regular expression pattern",
                    "Member must have length greater than or equal to 1",
                ],
                String::new(),
            ),
            (
                "a match value one character past the declared ceiling",
                claim_matching(ClaimMatchValueType::matchValueString("a".repeat(256))),
                string_at.clone(),
                vec!["Member must have length less than or equal to 255"],
                "a".repeat(256),
            ),
            (
                "a list of match values the model admits",
                claim_matching(ClaimMatchValueType::matchValueStringList(vec![
                    "dept".to_string(),
                    "finance/eu".to_string(),
                ])),
                list_at.clone(),
                vec![],
                String::new(),
            ),
            (
                "the empty list, which is under the list's declared minimum",
                claim_matching(ClaimMatchValueType::matchValueStringList(Vec::new())),
                list_at.clone(),
                vec!["Member must have length greater than or equal to 1"],
                String::new(),
            ),
            (
                "a resource configuration id the expression admits",
                self_managed_endpoint(configuration_id),
                endpoint_at.clone(),
                vec![],
                String::new(),
            ),
            (
                "a resource configuration ARN the expression admits",
                self_managed_endpoint(&format!(
                    "arn:aws:vpc-lattice:us-west-2:012345678901:resourceconfiguration/\
                     {configuration_id}"
                )),
                endpoint_at.clone(),
                vec![],
                String::new(),
            ),
            (
                "an identifier that is neither an id nor an ARN",
                self_managed_endpoint("not-an-rcfg-identifier"),
                endpoint_at.clone(),
                vec!["Member must satisfy regular expression pattern"],
                "not-an-rcfg-identifier".to_string(),
            ),
            (
                "an identifier under the declared minimum",
                self_managed_endpoint("rcfg-0a1b2c3d4"),
                endpoint_at.clone(),
                vec![
                    "Member must satisfy regular expression pattern",
                    "Member must have length greater than or equal to 20",
                ],
                "rcfg-0a1b2c3d4".to_string(),
            ),
        ];

        for (case, configuration, at, requirements, value) in rows {
            let stated = discovery_configuration_refusal(
                crate::ops::types::CREATE_REGISTRY_INPUT_SCHEMA,
                "discoveryConfiguration",
                &configuration,
            );
            assert_clauses(case, &stated, &at, &requirements, &value);
        }
    }

    /// RULE: a constrained union member is held to the same requirements WHEREVER it sits, so
    /// the clause names the position the value was given at.
    ///
    /// The rows differ along the position: the element of a list of claims, the endpoint an
    /// override names for one domain, the patch wrapper an update carries the configuration
    /// inside, and the source details of a provenance entry.
    #[test]
    fn the_clause_names_the_position_the_value_was_given_at() {
        let outside = "has spaces";
        let claims = vec![
            claim(ClaimMatchValueType::matchValueString("dept".to_string())),
            claim(ClaimMatchValueType::matchValueString(outside.to_string())),
        ];
        let jwt = CustomJWTAuthorizerConfiguration {
            discovery_url: "https://idp.example.com/.well-known/openid-configuration".to_string(),
            custom_claims: Some(claims),
            ..CustomJWTAuthorizerConfiguration::default()
        };
        let configuration = DiscoveryConfiguration {
            authorizer_configuration: Some(AuthorizerConfiguration::customJWTAuthorizer(jwt)),
            authorizer_type: Some("CUSTOM_JWT".to_string()),
        };
        let stated = discovery_configuration_refusal(
            crate::ops::types::CREATE_REGISTRY_INPUT_SCHEMA,
            "discoveryConfiguration",
            &configuration,
        );
        assert_clauses(
            "the second claim of a list of claims",
            &stated,
            "discoveryConfiguration.authorizerConfiguration.customJWTAuthorizer.customClaims.2.\
             member.authorizingClaimMatchValue.claimMatchValue.matchValueString",
            &["Member must satisfy regular expression pattern"],
            outside,
        );

        // The same value given as the endpoint an override names for one domain.
        let overrides = vec![crate::ops::types::PrivateEndpointOverride {
            domain: "tools.acme.example".to_string(),
            private_endpoint: PrivateEndpoint::selfManagedLatticeResource(
                SelfManagedLatticeResource::resourceConfigurationIdentifier(
                    "not-an-rcfg-identifier".to_string(),
                ),
            ),
        }];
        let jwt = CustomJWTAuthorizerConfiguration {
            discovery_url: "https://idp.example.com/.well-known/openid-configuration".to_string(),
            private_endpoint_overrides: Some(overrides),
            ..CustomJWTAuthorizerConfiguration::default()
        };
        let updated = UpdatedDiscoveryConfiguration {
            authorizer_configuration: Some(crate::ops::types::UpdatedAuthorizerConfiguration {
                optional_value: Some(AuthorizerConfiguration::customJWTAuthorizer(jwt.clone())),
            }),
        };
        let stated = updated_discovery_configuration_refusal(
            crate::ops::types::UPDATE_REGISTRY_INPUT_SCHEMA,
            "discoveryConfiguration",
            &updated,
        );
        assert_clauses(
            "an endpoint override inside an update's patch wrapper",
            &stated,
            "discoveryConfiguration.authorizerConfiguration.optionalValue.customJWTAuthorizer.\
             privateEndpointOverrides.1.member.privateEndpoint.selfManagedLatticeResource.\
             resourceConfigurationIdentifier",
            &["Member must satisfy regular expression pattern"],
            "not-an-rcfg-identifier",
        );

        // And the same configuration carried on a provenance entry's source details.
        let provenance = vec![Provenance {
            relation: "DETECTED_FROM".to_string(),
            source_id: "arn:aws:bedrock-agentcore:us-west-2:012345678901:runtime/r-1".to_string(),
            source_type: Some("AWS::BedrockAgentCore::Runtime".to_string()),
            source_details: Some(SourceDetails::agentcoreRuntime(
                crate::ops::types::AgentCoreRuntimeSourceDetails {
                    authorizer_configuration: Some(
                        AuthorizerConfiguration::customJWTAuthorizer(jwt),
                    ),
                    ..crate::ops::types::AgentCoreRuntimeSourceDetails::default()
                },
            )),
        }];
        let stated = provenance_refusal(
            crate::ops::types::CREATE_REGISTRY_RECORD_INPUT_SCHEMA,
            "provenance",
            &provenance,
        );
        assert_clauses(
            "a provenance entry's source details",
            &stated,
            "provenance.1.member.sourceDetails.agentcoreRuntime.authorizerConfiguration.\
             customJWTAuthorizer.privateEndpointOverrides.1.member.privateEndpoint.\
             selfManagedLatticeResource.resourceConfigurationIdentifier",
            &["Member must satisfy regular expression pattern"],
            "not-an-rcfg-identifier",
        );
    }

    /// RULE: each element of a list-valued union member is held to what the list's element
    /// shape declares, at the element's own position.
    #[test]
    fn each_element_of_a_list_of_match_values_is_held_to_the_element_shape() {
        let configuration = claim_matching(ClaimMatchValueType::matchValueStringList(vec![
            "dept".to_string(),
            "has spaces".to_string(),
            String::new(),
        ]));
        let stated = discovery_configuration_refusal(
            crate::ops::types::CREATE_REGISTRY_INPUT_SCHEMA,
            "discoveryConfiguration",
            &configuration,
        )
        .expect("a list holding values outside the element shape is refused");
        let list_at = "discoveryConfiguration.authorizerConfiguration.customJWTAuthorizer.\
                       customClaims.1.member.authorizingClaimMatchValue.claimMatchValue.\
                       matchValueStringList";
        for (case, clause) in [
            (
                "the second element, outside the declared class",
                format!(
                    "Value at '{list_at}.2.member' failed to satisfy constraint: Member must \
                     satisfy regular expression pattern"
                ),
            ),
            (
                "the third element, under the declared minimum",
                format!(
                    "Value at '{list_at}.3.member' failed to satisfy constraint: Member must have \
                     length greater than or equal to 1"
                ),
            ),
        ] {
            assert!(
                stated.contains(&clause),
                "case {case:?}: expected a clause naming the element's own position, got \
                 {stated:?}"
            );
        }
        assert!(
            !stated.contains(&format!("'{list_at}' failed")),
            "case {:?}: a list of three elements breaks no bound of the list itself, got \
             {stated:?}",
            "the list's own bound"
        );
    }

    /// RULE: the expression a clause quotes is the model's own text as this service advertises
    /// it — without the pair of whole-value anchors the model wraps it in, the rendering the
    /// shared envelope applies to every clause of this service.
    ///
    /// One row per expression the table states, each driven through the member that declares
    /// it, so a member added to the table is quoted the same way as the ones before it.
    #[test]
    fn a_clause_quotes_the_expression_without_the_models_outer_anchors() {
        let rows: Vec<(&str, &str, Option<String>)> = vec![
            (
                "the publisher identifier's domain",
                DOMAIN_NAME_PATTERN,
                identifier_refusal(
                    crate::ops::types::CREATE_PUBLISHER_INPUT_SCHEMA,
                    "value",
                    &Identifier::Domain("localhost".to_string()),
                ),
            ),
            (
                "a custom claim's match value",
                MATCH_VALUE_PATTERN,
                discovery_configuration_refusal(
                    crate::ops::types::CREATE_REGISTRY_INPUT_SCHEMA,
                    "discoveryConfiguration",
                    &claim_matching(ClaimMatchValueType::matchValueString(
                        "has spaces".to_string(),
                    )),
                ),
            ),
            (
                "a self-managed endpoint's resource configuration",
                RESOURCE_CONFIGURATION_IDENTIFIER_PATTERN,
                discovery_configuration_refusal(
                    crate::ops::types::CREATE_REGISTRY_INPUT_SCHEMA,
                    "discoveryConfiguration",
                    &self_managed_endpoint("not-an-rcfg-identifier"),
                ),
            ),
        ];

        for (case, pattern, stated) in rows {
            let message = stated
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal naming {pattern:?}"));
            let quoted = ::service_common::validation::unanchored(pattern);
            assert!(
                message.contains(&quoted),
                "case {case:?}: expected the expression quoted as {quoted:?}, got {message:?}"
            );
        }
    }

    /// A discovery configuration whose custom JWT authorizer matches one claim against
    /// `value`.
    fn claim_matching(value: ClaimMatchValueType) -> DiscoveryConfiguration {
        DiscoveryConfiguration {
            authorizer_configuration: Some(AuthorizerConfiguration::customJWTAuthorizer(
                CustomJWTAuthorizerConfiguration {
                    discovery_url: "https://idp.example.com/.well-known/openid-configuration"
                        .to_string(),
                    custom_claims: Some(vec![claim(value)]),
                    ..CustomJWTAuthorizerConfiguration::default()
                },
            )),
            authorizer_type: Some("CUSTOM_JWT".to_string()),
        }
    }

    /// A discovery configuration whose custom JWT authorizer reaches its identity provider
    /// through the self-managed lattice resource `identifier`.
    fn self_managed_endpoint(identifier: &str) -> DiscoveryConfiguration {
        DiscoveryConfiguration {
            authorizer_configuration: Some(AuthorizerConfiguration::customJWTAuthorizer(
                CustomJWTAuthorizerConfiguration {
                    discovery_url: "https://idp.example.com/.well-known/openid-configuration"
                        .to_string(),
                    private_endpoint: Some(PrivateEndpoint::selfManagedLatticeResource(
                        SelfManagedLatticeResource::resourceConfigurationIdentifier(
                            identifier.to_string(),
                        ),
                    )),
                    ..CustomJWTAuthorizerConfiguration::default()
                },
            )),
            authorizer_type: Some("CUSTOM_JWT".to_string()),
        }
    }

    /// One custom claim matched against `value`.
    fn claim(value: ClaimMatchValueType) -> CustomClaimValidationType {
        CustomClaimValidationType {
            inbound_token_claim_name: "dept".to_string(),
            inbound_token_claim_value_type: "STRING".to_string(),
            authorizing_claim_match_value: AuthorizingClaimMatchValueType {
                claim_match_value: value,
                claim_match_operator: "EQUALS".to_string(),
            },
        }
    }

    /// Assert that `stated` is the refusal `requirements` describes: one clause per
    /// requirement, each naming a member path that begins at `at`, counted in the envelope, in
    /// the order they were given, and echoing no value.
    fn assert_clauses(
        case: &str,
        stated: &Option<String>,
        at: &str,
        requirements: &[&str],
        value: &str,
    ) {
        if requirements.is_empty() {
            assert_eq!(
                stated, &None,
                "case {case:?}: a value the model admits is not refused, got {stated:?}"
            );
            return;
        }
        let message = stated
            .clone()
            .unwrap_or_else(|| panic!("case {case:?}: expected a refusal for {value:?}"));
        let expected_count = requirements.len();
        assert!(
            message.starts_with(&format!(
                "{expected_count} validation error{} detected: ",
                if expected_count == 1 { "" } else { "s" }
            )),
            "case {case:?}: expected {expected_count} clause(s) counted in the envelope, got \
             {message:?}"
        );
        // Each requirement is stated at the member the value sat at, in the order the clauses
        // are placed: a member's expression requirement before its bound.
        let mut stated_at = 0usize;
        for requirement in requirements {
            let clause = format!("Value at '{at}' failed to satisfy constraint: {requirement}");
            let found = message.find(&clause).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a clause naming {at:?} and {requirement:?}, got \
                     {message:?}"
                )
            });
            assert!(
                found >= stated_at,
                "case {case:?}: expected {requirement:?} stated after the clause before it, got \
                 {message:?}"
            );
            stated_at = found;
        }
        assert!(
            value.is_empty() || !message.contains(&format!("Value '{value}'")),
            "case {case:?}: a clause of this service states no value, got {message:?}"
        );
    }
}
