// SPDX-License-Identifier: CC0-1.0

//! The `com-amazonaws-ecrpublic-spencerfrontendservice` service: how it claims requests and how it words the
//! failures the framework hands back.
//!
//! EDIT THIS FILE. It is emitted once with working defaults and is never
//! regenerated, so a choice made here survives adding another service or
//! re-running the generator.
//!
//! `EmulatedService` is what the router mounts (`EmulatedService::new(engine)`).
//! It wraps the generated [`ServiceDefinition`], which carries the model-derived half
//! of this service — its identity, its wire protocol, and its operation routing
//! table — built from the Smithy model at compile time. You do not edit the
//! entry; you edit the behavioral seams below.
//!
//! Five opt-in seams are yours to change; every one defaults to the framework's
//! own behaviour, so an unedited service still routes and answers correctly:
//!
//! - `can_handle` — which requests this service claims. The default matches the
//!   request's resolved route key against this service's signing name. Edit it
//!   for anything the model does not express: a signing name shared by several
//!   services, or routing that keys on the access-key id.
//! - `override_operation` — serve a request the model's routing key cannot name
//!   correctly. The default returns `None`, so every request resolves through the
//!   generated routing table. Return `Some(op)` to route one yourself.
//! - `override_refusal` — how this service words a request the framework refused
//!   before any handler ran. The default returns `None`, keeping the framework's
//!   wording. See the inline note on that method for how to reword.
//! - `override_routing_error` — how this service words a request that reached it
//!   but named no modeled operation. The default returns `None`, so the entry
//!   renders the protocol-correct default (query -> 400 InvalidAction, awsJson ->
//!   404, …). Return `Some(resp)` to answer in your own envelope if desired.
//! - `override_framework_error` — how this service words a transport-level
//!   failure the orchestrator detects up front (e.g. a malformed `aws-chunked`
//!   body). The default returns `None`, keeping the entry's protocol-correct
//!   rendering. Return `Some(resp)` to reword it if desired.
//!
//! The model-derived half of this service — its identity, wire protocol, routing
//! table, and the default error renderers — lives in the generated `ServiceDefinition`
//! and is reached, not edited, through the one `definition` method below. You
//! do not write it; editing the entry would let this file drift from the model.

use smithy_server_runtime::{
    http, ErasedOperation, Refusal, Refused, Service, Violation, ViolationKind,
};
use std::sync::Arc;

/// `service/registry_v2.rs`: the gallery's registry API at the emulator's OWN endpoint — which
/// requests the front door claims for it, and how they are answered from the gallery's own
/// plane. The address this registry PUBLISHES is a socket of the gallery's own
/// (`crate::state::gallery_socket`), which answers the same plane.
mod registry_v2;

/// `service/region_gate.rs`: the Region admission every modelled request passes through,
/// ahead of the model's own input validation and of every handler.
mod region_gate;

/// `service/upload_addressing.rs`: which of a layer-upload request's names is resolved
/// first — the registry it addresses, ahead of the request being read at all.
mod upload_addressing;

/// `service/list_entry_count_clauses.rs`: WHICH parameter a refusal of a list member's
/// entry count names, driven through this service's own front door — the member the request
/// spelled, over every length-constrained list member of this model and both of the bounds
/// one declares.
#[cfg(test)]
mod list_entry_count_clauses;

/// The `com-amazonaws-ecrpublic-spencerfrontendservice` emulated service: the generated [`ServiceDefinition`] plus
/// the behavioral seams this file owns.
///
/// Generic over the engine type `Eng` so this file names no concrete engine; the
/// router builds one shared engine and hands it to `new`.
pub struct EmulatedService<Eng: Send + Sync + 'static> {
    entry: crate::ServiceDefinition<Eng>,
    /// The shared engine, kept so the non-modelled asset route below reaches this
    /// service's own store ([`crate::state::service_state`]) — that route is answered by
    /// this service rather than by an operation, so it has no `OperationContext` to
    /// reach state through.
    engine: Arc<Eng>,
    /// The dispatch [`Service::override_operation`] hands the router for every modelled
    /// request: the operation the generated routing table names, behind the Region
    /// admission this API's actions are owed ([`region_gate`]).
    region_admitted: region_gate::RegionAdmitted<Eng>,
}

impl EmulatedService<::engine::InMemoryEngine> {
    /// Build this service from the shared engine. The engine is threaded into the
    /// generated [`ServiceDefinition`], which constructs each operation from it; the
    /// operation's behaviour lives in that operation's own `impl Operation`.
    pub fn new(engine: Arc<::engine::InMemoryEngine>) -> Self {
        Self {
            entry: crate::ServiceDefinition::new(Arc::clone(&engine)),
            region_admitted: region_gate::RegionAdmitted::new(Arc::clone(&engine)),
            engine,
        }
    }
}

/// Every INPUT shape of this service, as the generated schema statics.
///
/// What they are read for: a constraint this service's model declares on the ELEMENTS of a
/// collection member is stated against that MEMBER, carrying the element shape's WHOLE
/// declared constraint set — and that set is a property of the MODEL, not of the request,
/// because a refusal carries only the constraints a value actually broke. Codegen attaches a
/// collection member's element constraints to that member's own schema, so the sets are read
/// off these shapes; the same shapes also say whether a member is a LIST at all, which a
/// violation path cannot (the validating walk spells a map entry's key exactly where a list
/// element's position goes).
///
/// ALL of them, not the ones one refusal happens to name: the rule holds for every
/// constrained collection of every operation. `grep -h 'const INPUT_SCHEMA' src/ops/*.rs`
/// names exactly these statics; one missing from this list is not a wrong clause, only a
/// clause stating the constraint that failed rather than the element shape's whole set.
const INPUT_SCHEMAS: &[&::aws_smithy_schema::Schema] = &[
    crate::ops::types::ASSOCIATE_REPOSITORIES_INPUT_SCHEMA,
    crate::ops::types::BATCH_CHECK_LAYER_AVAILABILITY_INPUT_SCHEMA,
    crate::ops::types::BATCH_DELETE_IMAGE_INPUT_SCHEMA,
    crate::ops::types::COMPLETE_LAYER_UPLOAD_INPUT_SCHEMA,
    crate::ops::types::CREATE_PREMIUM_REPOSITORY_INPUT_SCHEMA,
    crate::ops::types::CREATE_REPOSITORY_INPUT_SCHEMA,
    crate::ops::types::DELETE_PREMIUM_REPOSITORY_INPUT_SCHEMA,
    crate::ops::types::DELETE_PREMIUM_REPOSITORY_POLICY_INPUT_SCHEMA,
    crate::ops::types::DELETE_REPOSITORY_INPUT_SCHEMA,
    crate::ops::types::DELETE_REPOSITORY_POLICY_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_ENTITLED_IMAGES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_ENTITLED_IMAGE_TAGS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_ENTITLED_REPOSITORIES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_IMAGES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_IMAGE_SCAN_FINDINGS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_IMAGE_TAGS_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_PREMIUM_REPOSITORIES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_REGISTRIES_INPUT_SCHEMA,
    crate::ops::types::DESCRIBE_REPOSITORIES_INPUT_SCHEMA,
    crate::ops::types::DISASSOCIATE_REPOSITORIES_INPUT_SCHEMA,
    crate::ops::types::GET_AUTHORIZATION_TOKEN_INPUT_SCHEMA,
    crate::ops::types::GET_DOWNLOAD_URL_FOR_PUBLISHER_REPORT_INPUT_SCHEMA,
    crate::ops::types::GET_PREMIUM_REPOSITORY_CATALOG_DATA_INPUT_SCHEMA,
    crate::ops::types::GET_PREMIUM_REPOSITORY_POLICY_INPUT_SCHEMA,
    crate::ops::types::GET_REGISTRY_CATALOG_DATA_INPUT_SCHEMA,
    crate::ops::types::GET_REPOSITORY_CATALOG_DATA_INPUT_SCHEMA,
    crate::ops::types::GET_REPOSITORY_POLICY_INPUT_SCHEMA,
    crate::ops::types::INITIATE_LAYER_UPLOAD_INPUT_SCHEMA,
    crate::ops::types::LIST_PUBLISHER_REPORTS_INPUT_SCHEMA,
    crate::ops::types::LIST_TAGS_FOR_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::PUT_IMAGE_INPUT_SCHEMA,
    crate::ops::types::PUT_PREMIUM_REPOSITORY_CATALOG_DATA_INPUT_SCHEMA,
    crate::ops::types::PUT_PREMIUM_REPOSITORY_PRODUCTS_INPUT_SCHEMA,
    crate::ops::types::PUT_REGISTRY_CATALOG_DATA_INPUT_SCHEMA,
    crate::ops::types::PUT_REPOSITORY_CATALOG_DATA_INPUT_SCHEMA,
    crate::ops::types::SET_IMAGE_STATUS_INPUT_SCHEMA,
    crate::ops::types::SET_PREMIUM_REPOSITORY_POLICY_INPUT_SCHEMA,
    crate::ops::types::SET_REPOSITORY_POLICY_INPUT_SCHEMA,
    crate::ops::types::SET_REPOSITORY_STATE_INPUT_SCHEMA,
    crate::ops::types::TAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UNTAG_RESOURCE_INPUT_SCHEMA,
    crate::ops::types::UPLOAD_LAYER_PART_INPUT_SCHEMA,
];

/// The `$.message` ECR Public answers a refused request with.
///
/// WHICH refusals one message states is decided by WHICH validation refused the request, the
/// same split [`clause`] words the two halves of:
///
/// * the service's OWN parameter validation refuses the request by itself — it reads one
///   parameter, finds it unusable and answers about that one — so a request it refuses is
///   stated as that single clause, whatever modelled constraint some other member of the
///   same request also broke;
/// * the MODELLED constraints are collected by one validating walk, so every one of them is
///   stated, as its own clause, joined with `; ` — including two requirements of the SAME
///   member, with that member's expression stated before its bounds
///   (`service_common::validation_message::in_pattern_first_order`, the shared home of that
///   order).
///
/// A refusal that named no violation has no member to name, so it answers the modelled code
/// with the error shape's own documented sentence.
fn refusal_message(violations: &[Violation]) -> String {
    if violations.is_empty() {
        return "The specified parameter is invalid. Review the available parameters for the \
                API request."
            .to_string();
    }
    if let Some(refused) = violations.iter().find_map(own_clause) {
        return refused;
    }
    let mut stated: Vec<String> = Vec::with_capacity(violations.len());
    for violation in ::service_common::validation_message::in_pattern_first_order(violations) {
        let clause = clause(violation);
        // One requirement is stated once: a collection whose ELEMENTS broke two of the
        // element shape's constraints, and two offending elements of one collection, are the
        // one clause about that member — it states the whole set either way.
        if !stated.contains(&clause) {
            stated.push(clause);
        }
    }
    stated.join("; ")
}

/// The clause the service's OWN validation states for `violation`, or `None` when that
/// validation is not what refused this value ([`own_requirement`]).
fn own_clause(violation: &Violation) -> Option<String> {
    let parameter = validated_parameter(&violation.path);
    Some(stated(parameter, &own_requirement(parameter, violation)?))
}

/// The clause ECR Public states for one refused input member: the member at fault and
/// the constraint it failed, and NEITHER the rejected value nor a count of its bytes.
///
/// ECR words a parameter it will not accept as `Invalid parameter at '<member path>'
/// failed to satisfy constraint: '<requirement>'`, and for a `@pattern` failure the
/// requirement names the regular expression the member declares. Both halves are built
/// from the request and the model — the member's dotted path, and the constraint the
/// validating walk found the value outside of — so they are reproduced from the violation
/// here rather than written out per member or per operation, with one substitution each
/// side: the service states some members under the path IT publishes rather than the wire
/// member name ([`published_path`]), and states a `@pattern` the way the service writes an
/// expression rather than the way the model spells it ([`as_stated`]).
/// The rejected value is left out because the service does not state it: a `policyText` is
/// modelled up to 10 KiB and an `imageManifest` up to 4 MiB, so echoing one back makes an
/// error body as large as the request that caused it.
///
/// TWO validators answer a bad request, and each has its own vocabulary:
///
/// * the service's OWN parameter validation ([`own_requirement`]) — the repository name, the
///   registry id or alias — which states the PARAMETER it validates
///   (the singular name, even when the value arrived as an entry of a list) and its own
///   sentence, in which `must …` carries no leading `Member`. It is stated in preference
///   to the modelled constraint a value also broke, because it is the check that refused
///   the value;
/// * the MODELLED constraints, which the framework's validating walk reports and which
///   keep the framework's `Member must …` sentences at the path that walk builds — a
///   nested member and a member inside a list element included
///   (`tags.1.member.key`). The one position stated elsewhere is a SCALAR ELEMENT of a
///   list ([`element_collection`]): that is stated at the LIST MEMBER, carrying the whole
///   set of constraints the element shape declares inside
///   `Member must satisfy constraint: [ … ]` ([`element_set`]) rather than the one
///   constraint this value happened to break, so a caller is told what EVERY entry of
///   that member has to satisfy. The set is read off the model (the element constraints
///   codegen attaches to the collection member's schema, [`INPUT_SCHEMAS`]), because a
///   refusal carries only the constraints that failed.
///
/// A violation kind this list does not know ([`ViolationKind`] is `#[non_exhaustive]`)
/// keeps the framework's own clause, which states the same two facts in its own words.
/// Same rule, same wording, and the same reasoning as the sibling ECR service
/// (`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/service.rs`);
/// neither service's private helper is reachable from the other.
fn clause(violation: &Violation) -> String {
    // What the service validates ITSELF is answered by that validation, whatever modelled
    // constraint the same value also broke.
    if let Some(refused) = own_clause(violation) {
        return refused;
    }
    // A modelled constraint one ELEMENT of a list broke belongs to the list member, with
    // the element shape's whole declared set — whatever class the walk reported it under.
    if let Some(collection) = element_collection(&violation.path) {
        if let Some(requirement) = element_set(collection, &violation.kind) {
            return stated(collection, &requirement);
        }
    }
    let member = published_path(&violation.path);
    // How many entries a collection this service polices ITSELF may carry is published under
    // the name the service documents that collection by, and stated as a sentence of its own
    // ([`ENTRY_COUNTS_PUBLISHED_AS`]): the ceiling as the count it may not pass, and a floor
    // of one entry as the requirement that the collection carry something at all — which is
    // what that floor says, so it is what the sentence says.
    if let Some(published) = entry_count_published_as(&violation.path) {
        match &violation.kind {
            ViolationKind::MaxLength(max) => {
                return stated(
                    published,
                    &format!("Must have length less than or equal to {max}"),
                )
            }
            ViolationKind::MinLength(1) => return stated(published, "Must not be empty"),
            _ => {}
        }
    }
    // The members whose length rule the service states bare — see [`BARE_RULE_PATHS`],
    // keyed on the WIRE member the request carried rather than on the path the service
    // publishes it under.
    let length_rule = |bound: &str, limit: &dyn std::fmt::Display| {
        if BARE_RULE_PATHS.contains(&violation.path.as_str()) {
            format!("Must have length {bound} than or equal to {limit}")
        } else {
            format!("Member must have length {bound} than or equal to {limit}")
        }
    };
    let requirement = match &violation.kind {
        ViolationKind::MissingRequiredMember => "Member must not be null".to_string(),
        ViolationKind::MinLength(min) => length_rule("greater", min),
        ViolationKind::MaxLength(max) => length_rule("less", max),
        ViolationKind::MinValue(min) => {
            format!("Member must have value greater than or equal to {min}")
        }
        ViolationKind::MaxValue(max) => {
            format!("Member must have value less than or equal to {max}")
        }
        // The modelled `@pattern`, stated as the framework states one: the expression the
        // model declares, without the anchoring that makes its match total. The parameters
        // whose expression this SERVICE checks are stated in that validation's own words
        // instead ([`own_requirement`]).
        ViolationKind::Pattern(pattern) => ::service_common::validation_message::requirement(
            ViolationKind::Pattern(::service_common::validation::unanchored(pattern)),
        ),
        ViolationKind::EnumValue(allowed) => {
            format!("Member must satisfy enum value set: [{}]", allowed.join(", "))
        }
        ViolationKind::UniqueItems => "Member must have unique values".to_string(),
        _ => return violation.message(),
    };
    stated(member, &requirement)
}

/// One clause in ECR Public's own template: the parameter at fault and the requirement it
/// did not satisfy.
fn stated(member: &str, requirement: &str) -> String {
    format!("Invalid parameter at '{member}' failed to satisfy constraint: '{requirement}'")
}

/// The PATH a request addresses, whatever URI form it carried.
///
/// A registry client may address this endpoint in origin form (`/v2/…`) or in absolute form
/// (`https://host/v2/…`), and what names the route is the path either way; a query is no part
/// of it.
fn path_of(req: &aws_smithy_runtime_api::http::Request) -> &str {
    let uri = req.uri();
    let after_scheme = uri.split_once("://").map_or(uri, |(_scheme, rest)| rest);
    let path = match after_scheme.starts_with('/') {
        true => after_scheme,
        false => after_scheme
            .find('/')
            .map_or("/", |at| &after_scheme[at..]),
    };
    path.split('?').next().unwrap_or(path)
}

/// The member paths ECR Public publishes under a different spelling from the wire member
/// name, and the spelling it publishes.
///
/// A refusal names the member the way the SERVICE documents that parameter, which for most
/// members is the wire name the request carried; the repository policy document is the one
/// member of this API whose published path is capitalised. Keyed on the member path, so the
/// substitution holds for every operation that takes that member and for every value of it.
const PUBLISHED_PATHS: &[(&str, &str)] = &[("policyText", "PolicyText")];

/// The member paths whose length rule ECR Public states without the leading `Member`.
///
/// The same member as [`PUBLISHED_PATHS`]: the service states the policy document's size
/// rule as `Must have length …`, where it states every other member's as
/// `Member must have length …`.
const BARE_RULE_PATHS: &[&str] = &["policyText"];

/// `path` under the spelling the service publishes for it ([`PUBLISHED_PATHS`]).
fn published_path(path: &str) -> &str {
    PUBLISHED_PATHS
        .iter()
        .find(|(member, _)| *member == path)
        .map_or(path, |(_, published)| *published)
}

/// The collection members whose ENTRY COUNT the service publishes under the name of the LIST
/// they carry rather than under the wire member name, and that name.
///
/// How much one request may carry is a limit the service polices in its own code before it
/// does the work the request asks for, so it states that bound about the value it polices
/// — the list of repository names a reader takes — rather than about the position the request
/// spelled it at, and states it as a sentence of its own, with no leading `Member`. The
/// sibling private ECR service answers the same ceiling the same way
/// (`services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/service.rs`,
/// `SIZE_CEILINGS_ECR_POLICES_ITSELF`); neither service's private helper is reachable from
/// the other.
///
/// BOTH bounds of such a member are that code's to state: the maximum is the count a request
/// may not pass, and a minimum of one entry is the requirement that the list carry an entry at
/// all, which that code states as the emptiness it is rather than as a length. Every other
/// collection's entry count keeps the walk's own clause at the member the request spells,
/// which is where every modelled bound of a member is stated ([`clause`]).
const ENTRY_COUNTS_PUBLISHED_AS: &[(&str, &str)] = &[("repositoryNames", "RepositoryNameList")];

/// The name the service publishes `path`'s entry count at, or `None` when that member's
/// entry-count bounds are stated at the member itself ([`ENTRY_COUNTS_PUBLISHED_AS`]).
fn entry_count_published_as(path: &str) -> Option<&'static str> {
    ENTRY_COUNTS_PUBLISHED_AS
        .iter()
        .find(|(member, _)| *member == path)
        .map(|(_, published)| *published)
}

/// The PARAMETER a violation's path names, as the service's own validation names it: the
/// last member of the path, with an entry of a collection resolved to the singular parameter
/// that collection carries ([`ELEMENT_PARAMETERS`]) and a member carrying a repository NAME
/// resolved to the one parameter those names are validated as
/// ([`REPOSITORY_NAME_PARAMETERS`]).
///
/// The service's own validation is of a VALUE, not of a position: a repository name is
/// validated as a repository name whether the request carried one, a list of them, or the
/// far end of an association. So the parameter it states is the value's own — the singular
/// name that validation is written about — and neither the walk's path to it nor the wire
/// member it arrived on is part of the sentence. (A path whose value the service validates
/// ITSELF nowhere falls through to the modelled clause, which keeps the walk's whole path.)
fn validated_parameter(path: &str) -> &str {
    if let Some(collection) = ::service_common::validation::list_of_element(path) {
        if let Some((_, parameter)) = ELEMENT_PARAMETERS
            .iter()
            .find(|(member, _)| *member == collection)
        {
            return parameter;
        }
    }
    let member = path.rsplit_once('.').map_or(path, |(_, member)| member);
    if REPOSITORY_NAME_PARAMETERS.contains(&member) {
        return REPOSITORY_NAME_PARAMETER;
    }
    member
}

/// The collections whose ENTRY the service's own validation names after the singular
/// parameter that collection carries.
///
/// A repository name is validated as a repository name wherever it is carried: a reader
/// taking a list of them (`DescribeRepositories$repositoryNames`) refuses a name under the
/// length floor or outside the naming grammar exactly as the writer taking one does, naming
/// `repositoryName`. Keyed on the collection member, so every entry of it states the one
/// parameter. A collection NOT listed here carries no value this service validates itself,
/// and its entries keep the modelled clause.
const ELEMENT_PARAMETERS: &[(&str, &str)] = &[("repositoryNames", REPOSITORY_NAME_PARAMETER)];

/// The parameter the repository naming rules are stated at.
const REPOSITORY_NAME_PARAMETER: &str = "repositoryName";

/// The parameters that carry a repository NAME, which the service validates itself whatever
/// member the request carried it under — and which it therefore STATES at the one parameter
/// those names are validated as ([`REPOSITORY_NAME_PARAMETER`], the resolution
/// [`validated_parameter`] applies).
const REPOSITORY_NAME_PARAMETERS: &[&str] = &[
    REPOSITORY_NAME_PARAMETER,
    // `AssociateRepositories$associatedRepositoryName` / `Disassociate…` — the other end of
    // an association, which is a repository name too.
    "associatedRepositoryName",
];

/// The parameter carrying the registry a request addressed, by id or by alias.
const REGISTRY_PARAMETER: &str = "registryId";

/// The requirement the service's OWN validation of `parameter` states for `violation`, or
/// `None` where this parameter's value is not one the service validates itself in that class
/// — which leaves the modelled constraint its own clause.
///
/// Each sentence is that validator's, not the framework's: `must …` with no leading `Member`,
/// the article the validator itself writes, and the delimiters it writes around an expression.
/// What each validator checks is its own too — the repository naming rules are the length
/// FLOOR and the grammar (a name past the ceiling is refused by the modelled constraint, which
/// states that one), and the registry parameter's are both bounds of an id-or-alias and the
/// shape of an account id.
///
/// The two validators word an EXPRESSION differently, and each is reproduced as it words it:
/// the registry-addressing validator states the expression bare, where the name validator
/// quotes the one it states. Neither is the framework's `Member must satisfy regular
/// expression pattern: <expression>`, which every pattern-constrained member NEITHER validator
/// reads keeps ([`clause`]) — the registry ALIAS, a layer digest, and the opaque identifiers
/// this service MINTS (an upload session, a publisher report): an identifier the service issued
/// carries no naming rule of the service's own, only the shape the model declares for it, so
/// what refuses it is that modelled `@pattern` and the clause says so.
///
/// The image TAG is one of them, for the positions that validation is handed a tag AT
/// ([`tag_stated_by_the_service`]): the character set a tag is composed of
/// ([`crate::state::image_tag`]) is the EXPRESSION the service holds such a tag to, and that
/// expression admits no empty value (its `+` requires a character) — so a tag the walk reported
/// under the modelled `@length` FLOOR is a tag outside the service's own expression, and the
/// service states it as one, at the tag parameter and in the quoted form. The tag's CEILING is
/// not the grammar's business: a long tag of admitted characters is one the expression accepts
/// and the modelled constraint refuses, so that bound keeps the modelled clause, at the whole
/// path the walk built to the member.
fn own_requirement(parameter: &str, violation: &Violation) -> Option<String> {
    match &violation.kind {
        ViolationKind::MinLength(min) if parameter == REPOSITORY_NAME_PARAMETER => {
            Some(format!("must have length greater than or equal to {min}"))
        }
        ViolationKind::MinLength(min) if parameter == REGISTRY_PARAMETER => {
            Some(format!("must have a length greater than or equal to {min}"))
        }
        ViolationKind::MaxLength(max) if parameter == REGISTRY_PARAMETER => {
            Some(format!("must have a length less than or equal to {max}"))
        }
        ViolationKind::MinLength(_)
            if parameter == crate::state::image_tag::IMAGE_TAG_PARAMETER
                && tag_stated_by_the_service(&violation.path) =>
        {
            Some(crate::state::image_tag::tag_grammar_requirement())
        }
        // The registry a request addresses — the validator that states both of its length
        // bounds above — states an expression BARE: the sentence ends in the expression
        // itself, with nothing delimiting it.
        ViolationKind::Pattern(pattern) if parameter == REGISTRY_PARAMETER => Some(format!(
            "must satisfy regular expression {}",
            as_stated(pattern)
        )),
        // The naming grammar, stated by the validator that reads a repository NAME, which
        // delimits the expression it states with quotes.
        ViolationKind::Pattern(pattern) if parameter == REPOSITORY_NAME_PARAMETER => {
            Some(format!(
                "must satisfy regular expression '{}'",
                as_stated(pattern)
            ))
        }
        _ => None,
    }
}

/// Whether a tag the walk reported at `path` is one the service's OWN tag validation reads,
/// and so states in its own words at the tag parameter.
///
/// That validation is handed a TAG, not a position: the tag a push applies
/// (`PutImageRequest$imageTag`, a parameter of the request's own) and each entry of an
/// identifier LIST (`ImageIdentifierList`, which the service walks entry by entry before it
/// does the work a batch asks for) are values it reads itself, so it names the tag parameter
/// alone whatever position the request carried them at.
///
/// A tag nested in the single `imageId` STRUCTURE a request names ONE image by is not: nothing
/// takes that identifier apart ahead of the modelled walk, so the walk is what reports a value
/// outside the member's modelled `@length`, and its clause is the one the refusal carries — the
/// modelled requirement, at the whole dotted path the walk built to the member
/// (`imageId.imageTag`). Keyed on the shape of the CARRIER the model declares, so every
/// operation that takes a single identifier states it the one way and every operation that
/// takes a list of them states it the other.
fn tag_stated_by_the_service(path: &str) -> bool {
    match path.rsplit_once('.') {
        // A parameter of the request's own.
        None => true,
        // An entry of a collection the model declares as a list of identifiers.
        Some((carrier, _)) => element_collection(carrier).is_some(),
    }
}

/// The LIST member whose ELEMENT `path` addresses, when it addresses one and that member is
/// a list this model declares element constraints for.
///
/// A path alone cannot decide it: the walk gives a list element its 1-based position and a
/// map entry the KEY the caller chose, then the same collection step after either, so a key
/// written in digits is spelled exactly like a position. Which of the two a member is, is a
/// property of the MODEL ([`INPUT_SCHEMAS`]), so that is what is read — otherwise the shape of
/// a caller's own key would decide the shape of the refusal.
fn element_collection(path: &str) -> Option<&str> {
    let collection = ::service_common::validation::list_of_element(path)?;
    (!::service_common::validation_message::declares_map_member(INPUT_SCHEMAS, collection))
        .then_some(collection)
}

/// The requirement a clause states at a collection member for a constraint its ELEMENTS
/// broke: every constraint the element shape declares, in the order AWS lists them (the
/// `@length` ceiling, its floor, the numeric bounds, the `@pattern`, an enumerated set),
/// nested inside `Member must satisfy constraint: [ … ]`.
///
/// Read off the model rather than off the refusal, which carries only the constraints the
/// value actually broke, and rendered by the shared validation-message home
/// (`service_common::validation_message`) so the set and its wrapper cannot drift from the
/// services that state the same set.
///
/// `broken` is the constraint the walk DID report, and it is what picks the set when two
/// operations declare the same member name over different element shapes — `layerDigests`
/// is a length-bounded digest on the availability batch and a pattern-constrained one on an
/// upload's completion. A refusal does not say which operation it came from, so the set
/// stated is the one that DECLARES the constraint this value broke; where the candidates
/// agree, that is the same set either way. `None` when no handed-over shape declares element
/// constraints for that member, or when the candidates that declare the broken constraint
/// still disagree, which leaves the violation its own clause rather than a guessed set.
///
/// A `@pattern` is stated the way AWS states an expression inside this set: the model's own
/// text without the anchors that make its match total (`service_common::validation::
/// unanchored`), and with every escape the model writes kept — which is NOT the rendering a
/// clause about a SCALAR member uses ([`as_stated`], which also writes a slash bare). The
/// CHECK is untouched either way: the validating walk keeps applying the model's expression
/// as written.
fn element_set(collection: &str, broken: &ViolationKind) -> Option<String> {
    let declaring = INPUT_SCHEMAS.iter().filter_map(|schema| {
        ::service_common::validation_message::element_constraint_set(
            ::std::slice::from_ref(schema),
            collection,
        )
    });
    // The sets that declare the constraint this value broke; a member only one shape
    // declares has exactly one candidate either way.
    let mut candidates = declaring.filter(|declared| declared.contains(broken));
    let declared = candidates.next()?;
    if !candidates.all(|other| other == declared) {
        return None;
    }
    let requirements: Vec<String> = declared
        .into_iter()
        .map(|kind| match kind {
            ViolationKind::Pattern(pattern) => ::service_common::validation_message::requirement(
                ViolationKind::Pattern(::service_common::validation::unanchored(&pattern)),
            ),
            other => ::service_common::validation_message::requirement(other),
        })
        .collect();
    Some(::service_common::validation_message::element_set_requirement(
        &requirements,
    ))
}

/// A `@pattern` expression as ECR Public's OWN validation states it, which differs from the
/// way the model spells the same expression in two ways — both of them about spelling,
/// neither about what the expression matches:
///
/// * the `^` / `$` the model anchors with are dropped ([`unanchored`]): the service states
///   the expression a value has to satisfy, not the anchoring that makes the match total;
/// * a `/` carries no backslash. A slash is not a regular-expression metacharacter, so
///   `\/` and `/` match the same character and the service states the bare one. Every
///   other escape is kept — `\.`, `\w` and `\\` included — because dropping one WOULD
///   change what the expression matches.
///
/// Keyed on NOTHING: this is a rendering of whatever expression the violating member
/// declares, so every member of every operation — a repository name on a writer, an entry
/// of a reader's name list, an upload id, a layer digest, a registry alias, a publisher
/// report id — is stated by the one rule, and no expression is written out per member.
/// What a value is ADMITTED by is untouched: the validating walk keeps applying the model's
/// `@pattern` as written.
///
/// (Same rule, and the same reasoning, as the sibling ECR service's own `as_stated`;
/// neither service's private helper is reachable from the other.)
fn as_stated(pattern: &str) -> String {
    let body = unanchored(pattern);
    let mut stated = String::with_capacity(body.len());
    let mut characters = body.chars();
    while let Some(character) = characters.next() {
        if character != '\\' {
            stated.push(character);
            continue;
        }
        match characters.next() {
            // The one escape that is not part of the expression the service states.
            Some('/') => stated.push('/'),
            // Every other escape is: keep the pair exactly as the model spells it.
            Some(escaped) => {
                stated.push('\\');
                stated.push(escaped);
            }
            // A trailing backslash escapes nothing; it stands as it is.
            None => stated.push('\\'),
        }
    }
    stated
}

/// A `@pattern` expression without the anchors a model may spell it with: AWS states the
/// expression a value has to satisfy, not the anchoring the model uses to make the match
/// total. A `$` escaped by a backslash is a literal dollar sign inside the expression,
/// not the end anchor, so it stays. (Same rule, and the same reasoning, as the sibling ECR
/// service's own `unanchored`; neither service's private helper is reachable from the
/// other.)
fn unanchored(pattern: &str) -> &str {
    let body = pattern.strip_prefix('^').unwrap_or(pattern);
    match body.strip_suffix('$') {
        Some(trimmed) => {
            let backslashes = trimmed.len() - trimmed.trim_end_matches('\\').len();
            if backslashes % 2 == 0 {
                trimmed
            } else {
                body
            }
        }
        None => body,
    }
}

/// This service, built for the one engine every crate that mounts it shares: compiled once
/// here, so each of those crates links this copy instead of compiling the operation set again.
pub fn emulated_service(
    engine: Arc<::engine::InMemoryEngine>,
) -> EmulatedService<::engine::InMemoryEngine> {
    EmulatedService::new(engine)
}

impl<Eng: Send + Sync + 'static> Service for EmulatedService<Eng> {
    fn definition(&self) -> &dyn smithy_server_runtime::ErasedServiceDefinition {
        // The model-derived half of this service — identity, protocol, routing
        // table, and the default error renderers — lives in the generated entry.
        // The router reads it through this one accessor. Do not edit the entry.
        &self.entry
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        // Claim a request whose resolved route key is this service's signing
        // name. Edit this for anything the model does not express — a signing
        // name shared by several services, or access-key-id-based routing.
        match smithy_server_runtime::resolve_route_key(parts) {
            Some(key) => key == self.entry.identity().signing_name(),
            None => {
                // The repository logo a catalog write published
                // (`RepositoryCatalogData$logoUrl`) is fetched by whatever browser,
                // gallery preview or publish pipeline holds that URL: anonymously, with
                // no credential scope and no `X-Amz-Target` to name this service by —
                // only the path this service itself minted, which carries the registry
                // the asset is read in. A GET (or a HEAD, which asks what that asset is)
                // of exactly that path is therefore claimed here, so the logo is
                // reachable at the URL this service reported; every other path still
                // needs the routing key above. What this claim does and does NOT open up
                // is set out at [`Service::override_routing_error`] below, which is where
                // the claimed request is answered.
                if (parts.method == http::Method::GET || parts.method == http::Method::HEAD)
                    && crate::state::logo_asset_route(&parts.uri.to_string()).is_some()
                {
                    return true;
                }
                // The gallery's own registry API, for the same reason: a `docker pull` of a
                // public repository presents a bearer token rather than a credential scope,
                // and the path it asks for is the one composed on the `repositoryUri` this
                // service published. See `service/registry_v2.rs` for how narrowly the claim
                // is drawn — the `/v2` path space is not this gallery's alone.
                registry_v2::claims_gallery_v2(&*self.engine, parts)
            }
        }
    }

    fn override_operation(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<&dyn ErasedOperation> {
        // The routing DECISION is not overridden: the key is resolved by the model's own
        // protocol, and a request the generated table cannot serve is declined here, so the
        // framework's routing-error path stays exactly as it was. What this returns is the
        // same operation that table names, behind the Region admission every action of this
        // API is owed — which has to sit here rather than in a handler, because the
        // framework reads and validates a request's input before any handler runs and AWS
        // refuses a call for its Region ahead of both (`region_gate`).
        let operation = self.definition().protocol().routing_key(req).ok()?;
        self.definition().routing_table().get(operation)?;
        Some(&self.region_admitted as &dyn ErasedOperation)
    }

    fn override_refusal(&self, refusal: &Refusal) -> Option<Refused> {
        // ECR Public states an input it will not accept as `InvalidParameterException`
        // ("The specified parameter is invalid. Review the available parameters for the
        // API request.") — the one client-input error every operation in this model
        // declares; the model carries no `ValidationException` at all. So a request the
        // framework refuses before a handler runs (an absent `repositoryName`, a name
        // outside 2..205 or the naming grammar `RepositoryName` declares,
        // a `catalogData.description` over 1024, a `policyText` over 10240, a
        // `maxResults` outside 1..1000, an `imageIds` list longer than 100, a
        // `displayName` longer than 100) is reworded to that code, and its message to the
        // `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'`
        // template ECR Public fills from the request (see [`clause`]) — NOT the
        // framework's `N validation error(s) detected: Value '<the value>' …` envelope,
        // which states a count ECR Public does not state and quotes the rejected value
        // back. The status stays with the protocol: awsJson1_1 renders a refusal as HTTP
        // 400, which is `InvalidParameterException`'s modelled status.
        match refusal {
            Refusal::Invalid(violations) => Some(Refused {
                code: "InvalidParameterException".to_string(),
                message: refusal_message(violations),
            }),
            // Authentication is not this service's concern; the framework's 403 wording
            // is already what a caller needs.
            _ => None,
        }
    }

    fn override_routing_error(
        &self,
        req: &aws_smithy_runtime_api::http::Request,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this when a request reached this service but named no
        // modeled operation — neither `override_operation` nor the generated
        // routing table resolved it. This endpoint serves TWO such routes, neither of which the
        // Smithy model describes, and both of which a container client or a browser reaches with
        // no SigV4 credential scope and no target field:
        //
        // 1. the gallery's own REGISTRY API, the routes a `docker pull` or `docker push` of a
        //    published `repositoryUri` asks for (answered first, below);
        // 2. the repository logo asset a catalog write published, which
        //    `RepositoryCatalogData$logoUrl` locates for an anonymous client to fetch
        //    (`logoImageBlob` is input-only, so fetching that URL is the only way the
        //    uploaded bytes are observable).
        //
        // WHAT AUTHENTICATES EACH, since the router consults this seam before it authenticates
        // anything and this service verifies no SigV4 signature itself:
        //
        // * the REGISTRY API authenticates its own caller, against credentials this emulator
        //   itself minted. Every request of it but the token exchange carries a bearer token,
        //   and that token is not merely PRESENT: it is looked up in this registry's own ledger
        //   of tokens its token endpoint minted and is honoured only while its window is open
        //   (`crate::state::gallery_plane::answer` over
        //   `gallery_credentials::honoured_gallery_token`); anything else is answered the `401`
        //   challenge. A PUSH takes more than that again — a token minted against the
        //   `docker login` credential `GetAuthorizationToken` issued, which is recorded by the
        //   content digest of its password — so a corrupted credential reaches no write. What
        //   is deliberately open is the PULL, because a public registry's whole point is that
        //   anybody may pull from it: the token endpoint mints a read-only token for a client
        //   that presents nothing, exactly as `public.ecr.aws` does, and the same plane is
        //   served at the address this registry publishes on a core-owned listener of its own
        //   (`crate::state::gallery_socket`);
        // * the ASSET plane is anonymous, and that is as narrow as it looks:
        //   - it is the asset plane of a PUBLIC registry's gallery. The client that fetches a
        //     `logoUrl` is a browser `<img>`, a gallery preview or a publish pipeline holding
        //     the URL — it carries no credential scope and no target field, so a plane that
        //     demanded a signature would serve nobody and the published `logoUrl` would name
        //     an address no client can read;
        //   - the plane has an ADDRESS OF ITS OWN, opened on demand rather than bolted onto
        //     the signed endpoint: the first catalog write that publishes a payload opens a
        //     core-owned listener for it (`state::logo_socket`, same bind interface, caps,
        //     deadlines and teardown as every other emulated data plane), and the URL that
        //     write mints names THAT listener. This seam answers the same path when a fetch
        //     arrives at the front door because one route decides both addresses' answers, and
        //     because an emulator that can open no listener of its own publishes the endpoint
        //     the write arrived at instead;
        //   - the path is NOT a key into the store. An asset resolves only in the registry
        //     that stored it, under the repository that published it, and under its own
        //     content digest — the asset id IS the sha256 of exactly those bytes
        //     (`state::logo_asset`) — so a path naming a registry, a repository or an asset
        //     this store did not publish resolves to nothing rather than to whatever the
        //     store happens to hold, and no value a caller can choose widens what is read;
        //   - nothing else is reachable through it: only `GET` and `HEAD`, only a path of that
        //     one minted shape, and only stored asset bytes.
        //
        // Every modelled operation, every other path and every other method keeps the signed
        // front door and the framework's own authentication.
        //
        // Every other unrouted request keeps the protocol-correct default for this
        // service's envelope (awsJson -> 404) — including a path of this shape that names
        // no stored asset, so nothing is answered for a logo this registry does not hold.
        //
        // `HEAD` is answered exactly as `GET` is, with no body: a client that asks only
        // what the asset IS — its media type and its size — is asking about the same
        // asset, and an HTTP asset host answers both methods.
        //
        // The registry API first: its paths name this registry's own alias (or the token
        // endpoint), so they cannot be mistaken for the asset route's one minted shape. See
        // `service/registry_v2.rs` for how narrowly the claim is drawn.
        if let Some(answered) = self.serve_gallery_v2(req) {
            return Some(answered);
        }
        let body_wanted = match req.method() {
            "GET" => true,
            "HEAD" => false,
            _ => return None,
        };
        let (registry_id, repository_name, asset_id) =
            crate::state::logo_asset_route(req.uri())?;
        let state = crate::state::service_state(&*self.engine)?;
        // The registry the path names is CHECKED against the one registry this process
        // serves before anything is read, rather than taken as the registry to read in.
        // What scope can be applied here at all is set by where this seam sits: the router
        // consults it BEFORE it authenticates anything, so no principal is available to this
        // method — only the core could hand one over — and the asset plane is anonymous by        // design because the published `logoUrl` is fetched by a browser `<img>`, a gallery
        // preview or a publish pipeline that carries no credential, exactly as the public
        // gallery serves it. So the narrowing this service CAN apply is applied: the one
        // registry it serves, the repository that published the asset, and the asset's own
        // content digest, with a path naming any other registry resolving to nothing without
        // a lookup.
        //
        // Rendering the STORED bytes is a pure read: nothing about the registry changes.
        let logo = {
            let store = state.lock();
            if store.is_this_registry(registry_id) {
                store
                    .logo_asset(registry_id, repository_name, asset_id)
                    .cloned()
            } else {
                None
            }
        };
        // An asset-hosting answer, not a modelled API one: the bytes when this registry
        // holds them, and 404 when it does not — a logo it never stored, one a later
        // catalog write replaced, or a repository that does not exist. Nothing is
        // invented for an asset that is not there.
        let status = if logo.is_some() { 200u16 } else { 404 };
        // The only request this service answers with no operation behind it, so also the
        // only one with no operation-level record: what was addressed and what was answered
        // are recorded here. Metadata only — the asset's bytes are never logged.
        ::tracing::debug!(
            method = req.method(),
            registry_id,
            repository_name,
            asset_id,
            status,
            "answered a published repository logo asset"
        );
        let body = match (&logo, body_wanted) {
            (Some(logo), true) => logo.bytes.clone(),
            _ => Vec::new(),
        };
        let mut response = aws_smithy_runtime_api::http::Response::new(
            aws_smithy_runtime_api::http::StatusCode::try_from(status).ok()?,
            ::aws_smithy_types::body::SdkBody::from(body),
        );
        let headers = response.headers_mut();
        if let Some(logo) = logo.as_ref() {
            // What the asset IS: the media type its own bytes announce, and the size of
            // the asset itself — which a `HEAD` reports with no body, as HTTP defines it.
            headers.insert("content-type", logo.media_type());
            headers.insert("content-length", logo.bytes.len().to_string());
            // The bytes are a caller's upload served back from this emulator's own
            // origin, so the type this response announces is the only type a browser may
            // treat them as: nothing is re-sniffed into a type the service did not state.
            headers.insert("x-content-type-options", "nosniff");
        }
        Some(response)
    }

    fn override_framework_error(
        &self,
        error: &aws_smithy_schema_server::ProtocolError,
    ) -> Option<aws_smithy_runtime_api::http::Response> {
        // The router calls this on a transport-level failure it detects up front —
        // before (or instead of) naming an operation — such as a malformed
        // `aws-chunked` body. Returning `None` keeps the entry's protocol-correct
        // rendering. Return `Some(resp)` to reword that failure in your own
        // envelope. The error is borrowed, so the default renderer can still
        // consume it on `None`.
        let _ = error;
        None
    }
}
