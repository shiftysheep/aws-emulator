// SPDX-License-Identifier: CC0-1.0

//! Every constraint this endpoint holds a request's INPUT to, stated in ONE counted
//! refusal in front of the operation the request names.
//!
//! # The rule
//!
//! A value outside a constraint the model declares is refused with HTTP 400
//! `ValidationException` whose `message` is the counted envelope
//! `<N> validation error(s) detected: ` over ONE clause per violation — `Value '<the value
//! the request carried>' at '<member path>' failed to satisfy constraint: <requirement>` —
//! so one request breaking several constraints is answered ONCE, over every member at
//! fault, with the value each clause names echoed as the request sent it however long it
//! was.
//!
//! # Why a layer in front of the operation
//!
//! Three halves of that rule cannot be stated anywhere else.
//!
//! * The framework's own constraint walk elides the echoed value at a ceiling of its own —
//!   a byte-bounded prefix plus a marker naming the value's byte count — which is wire text
//!   AWS never emits, and
//!   [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
//!   handed the violations ALONE, by which point the value is gone and the request it came
//!   from is out of reach. Restoring it takes the request, so it happens here
//!   (`service_common::quoted_refusals::restored_keeping_withheld`, the tree's one home for
//!   that rule, which leaves a value the walk WITHHELD exactly as it recorded it).
//! * A constraint the model declares on a map's KEY or VALUE MEMBER is checked by no walk
//!   ahead of a handler at all. The framework's walk treats a map's key as a path segment
//!   rather than as a constrained leaf, and codegen captures a collection's element
//!   constraints off the element's TARGET SHAPE
//!   (`vendor/smithy-macros/src/codegen.rs::extract_element_constraints`), so a map whose
//!   key and value shapes are a bare `String` carrying the bounds on the MAP MEMBER itself —
//!   which is how this model declares both of its maps
//!   (`smithy_query(query="shape", shape="ConfigurationParametersMap,TagsMap")`) — reaches
//!   the handler with neither bound applied. Those bounds are applied HERE, against the map
//!   the request carried.
//! * A member whose FORM the model states other than as a `@pattern` on it ([`ValueSite`])
//!   is not checked by that walk either, and a HANDLER that checked it would answer its own
//!   refusal — one clause, counted alone — for a request the walk has already refused over
//!   another member, so the caller never learns both.
//!
//! Every clause of all three is counted in the SAME envelope, because AWS counts every
//! violation of one request together.
//!
//! The clause a map earns is stated at the MAP MEMBER — the map the request carried as the
//! value, the key or value shape's WHOLE declared set as the requirement — so one offending
//! map is one validation error however many of its entries broke it, and the sentences, the
//! bracketed sets and the envelope are the shared tree's
//! (`service_common::validation_message`) rather than this crate's.
//!
//! # What this service states, and what it does not
//!
//! The member paths, the requirement sentences, the envelope and the `@pattern` rendering
//! are the framework's and the shared tree's, so nothing about them can drift per crate.
//! What is this service's own is: the error code its constraint refusals carry, the maps
//! whose declared key and value sets it applies and the members whose form it applies
//! ([`CREATE_MANAGER_MAPS`] and its siblings), WHERE each of those clauses is stated among
//! the walk's ([`refusal`]), the fact that no clause about a `@sensitive` map quotes that
//! map ([`MapShape::sensitive`]), and the ceiling one clause quotes a map up to
//! ([`MAX_QUOTED_MAP`]).
//!
//! Authentication and routing are untouched: this wrapper declares no auth schemes of its
//! own and serves only a request the generated routing table already resolves, so it can
//! neither weaken a scheme nor answer a request no modelled operation serves.
//!
//! # Why not the shared per-operation pass
//!
//! `service_common::submitted_collections`'s wrapper states a map's key set for a service
//! whose map members are declared on the INPUT: it reads the body at the dotted path of
//! STRUCTURE members a clause names. The maps this endpoint has to hold to their declared
//! sets are declared on the elements of a LIST (`configurationDefinitions.<n>.member.…`),
//! which that reader cannot descend, and the clause count has to join the clauses of the
//! member forms as well — so the sites are read here, through the same shared SENTENCES
//! (`validation_message::{map_key_clause_quoting, collection_clause, map_value_set_requirement,
//! requirement, stated_clauses, envelope_over}`), the same shared pattern engine
//! (`unapplied_patterns::modelled_pattern_admits`) and the same shared map rendering
//! (`validation::rendered_map`). Nothing about the wording, the sets or the envelope is
//! restated.
//!
//! The cost is the one that pass states too: a request this layer does not refuse is read
//! twice, because the framework hands no already-built input to an operation. The second
//! read is skipped entirely for an operation with no map and no form to check
//! ([`submitted_document`]).

use std::collections::HashMap;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use service_common::ordered_json::Document;
use service_common::validation::{unanchored, SubmittedEcho};
use service_common::validation_message::{
    collection_clause, envelope_over, map_key_clause_quoting, map_value_set_requirement, requirement,
};
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, ErasedServiceDefinition, Operation, OperationContext, Refusal,
    Refused, ServerHttpProtocol, Service, Violation, ViolationKind,
};

/// The wire error code a constraint refusal of this endpoint carries — the one the
/// framework's own refusal channel picks for the class, and the one
/// [`crate::service::EmulatedService::override_refusal`] keeps.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The largest map one clause of this service QUOTES, past which the clause names the
/// member and the requirement alone.
///
/// A MODEL constant, so no response is sized by anything the request chooses beyond the
/// bytes it actually sent: the largest map this endpoint accepts at all is
/// `crate::state::MAX_PARAMETERS` entries of `ConfigurationParametersMap`, each its key
/// maximum and its value maximum with the `=` and the `, ` the rendering puts around them
/// (`smithy_query(query="shape", shape="ConfigurationParametersMap")`). A map is quoted in
/// FULL up to that — an elided echo is wire text AWS never emits, which is the very thing
/// this layer exists to stop, and a quoted map is no amplification: the request carried
/// those bytes. Past it the clause states no value, which is the fail-safe direction.
const MAX_QUOTED_MAP: usize = 2 + crate::state::MAX_PARAMETERS
    * (CONFIGURATION_PARAMETERS_MAP.key_max as usize
        + CONFIGURATION_PARAMETERS_MAP.value_max as usize
        + 3);

/// The most clauses this layer states OF ITS OWN, and the most list elements it reads to
/// state them.
///
/// Both halves of a refusal are bounded by a constant rather than by anything the request
/// chooses: the framework's own walk collects at most
/// `service_common::validation::MAX_VIOLATIONS` violations per request, so a layer counting
/// its clauses beside them states no more than that many either, and a caller-sized list is
/// read only as far as the clauses it may still state. Past the bound the envelope states the
/// clauses it has, which is the fail-safe direction: the request is refused, with the member
/// at fault named.
const MAX_STATED_CLAUSES: usize = ::service_common::validation::MAX_VIOLATIONS;

/// What the model declares for the KEYS and the VALUES of one map shape of this service,
/// and whether a clause about such a map may quote it.
///
/// Read off the model (`smithy_query(query="shape",
/// shape="ConfigurationParametersMap,TagsMap")`); a bound the model does not state is
/// `None`, so the bracketed set a clause nests names what the shape actually requires and
/// nothing more.
struct MapShape {
    /// The key shape's `@length` minimum.
    key_min: i64,
    /// The key shape's `@length` maximum.
    key_max: i64,
    /// The key shape's `@pattern`, as the model writes it.
    key_pattern: &'static str,
    /// The value shape's `@length` minimum. A `@length` that declares no minimum states `0`,
    /// the smallest length Smithy can bound, which is what a clause nesting the set lists.
    value_min: i64,
    /// The value shape's `@length` maximum.
    value_max: i64,
    /// The value shape's `@pattern`, as the model writes it, for a value shape that
    /// declares one.
    value_pattern: Option<&'static str>,
    /// Whether the model marks the map `@sensitive`: no clause about such a map quotes it,
    /// neither its keys nor its values, the way every other refusal of this service treats
    /// a sensitive member (`crate::state`'s `SENSITIVE_MEMBERS`).
    sensitive: bool,
}

/// `ConfigurationParametersMap`: key `@length(1, 256)` `@pattern`, value
/// `@length(max: 40960)`, not `@sensitive`.
const CONFIGURATION_PARAMETERS_MAP: MapShape = MapShape {
    key_min: 1,
    key_max: 256,
    key_pattern: r"^[A-Za-z0-9+=@_\/\s-]+$",
    value_min: 0,
    value_max: 40960,
    value_pattern: None,
    sensitive: false,
};

/// `TagsMap`: key `@length(1, 128)` `@pattern`, value `@length(max: 256)` `@pattern`, and
/// `@sensitive` on the aggregate.
const TAGS_MAP: MapShape = MapShape {
    key_min: 1,
    key_max: 128,
    key_pattern: "^[A-Za-z0-9 _=@:.+-/]+$",
    value_min: 0,
    value_max: 256,
    value_pattern: Some("^[A-Za-z0-9 _=@:.+-/]+$"),
    sensitive: true,
};

/// One member, under the two names a layer needs it by: the name the model declares it
/// under, which the request's body carries, and the lowerCamel spelling a validation clause
/// names a member by (`aws_smithy_schema_server::constraints::path`).
struct Member {
    wire: &'static str,
    clause: &'static str,
}

/// WHERE one map a request may carry lives, and what the model declares for it.
struct MapSite {
    /// The list of STRUCTURES the map is declared on, for a map nested in a list element,
    /// and `None` for a map the operation's own input declares.
    list: Option<Member>,
    /// The map member itself.
    map: Member,
    /// What that map's keys and values have to satisfy.
    shape: &'static MapShape,
}

/// WHERE one member whose FORM the model states other than as a `@pattern` on that member
/// lives, and the clause its value earns when it is outside that form.
///
/// Two of this endpoint's constraints are stated that way, so no walk ahead of a handler can
/// apply either: `IAMRoleArn`'s form, which the model states as an `@arnReference` to
/// `AWS::IAM::Role`, and a configuration VERSION's, which the model states as a `@pattern` on
/// the member of `UpdateConfigurationDefinition` alone while the create carries the same
/// value. Both are applied here, beside the modelled constraints and counted in the same
/// envelope, because AWS counts every violation of one request together. The forms and the
/// clauses are `crate::state`'s, shared with every other reader of them.
struct ValueSite {
    /// The list of STRUCTURES the member is declared on, as [`MapSite::list`] states it.
    list: Option<Member>,
    /// The member carrying the value.
    member: Member,
    /// The clause that member's value earns, or `None` when the form admits it.
    clause: ValueFormClause,
}

/// How a member's value is held to the form its own shape names: one of `crate::state`'s
/// clause builders, as a plain function pointer so this layer is one compiled body however
/// many members it holds.
type ValueFormClause = fn(&str, &str) -> Option<String>;

/// Every map this endpoint takes from a caller, by the operation that takes it.
///
/// From the model's own inputs (`smithy_query(query="digest")` and
/// `smithy_query(query="operation", operation="…")`):
/// `CreateConfigurationManager` takes a `ConfigurationParametersMap` on each element of its
/// `ConfigurationDefinitions` list and a `TagsMap` of its own, `UpdateConfigurationDefinition`
/// a `ConfigurationParametersMap` of its own, and `TagResource` a `TagsMap`. No other
/// operation of this service takes a map from the caller, so no other has a set to apply.
const CREATE_MANAGER_MAPS: &[MapSite] = &[
    MapSite {
        list: Some(Member {
            wire: "ConfigurationDefinitions",
            clause: "configurationDefinitions",
        }),
        map: Member {
            wire: "Parameters",
            clause: "parameters",
        },
        shape: &CONFIGURATION_PARAMETERS_MAP,
    },
    MapSite {
        list: None,
        map: Member {
            wire: "Tags",
            clause: "tags",
        },
        shape: &TAGS_MAP,
    },
];

/// See [`CREATE_MANAGER_MAPS`].
const DEFINITION_PARAMETER_MAPS: &[MapSite] = &[MapSite {
    list: None,
    map: Member {
        wire: "Parameters",
        clause: "parameters",
    },
    shape: &CONFIGURATION_PARAMETERS_MAP,
}];

/// See [`CREATE_MANAGER_MAPS`].
const TAG_MAPS: &[MapSite] = &[MapSite {
    list: None,
    map: Member {
        wire: "Tags",
        clause: "tags",
    },
    shape: &TAGS_MAP,
}];

/// The members of a create whose form the model states elsewhere: each definition's
/// configuration VERSION and its role ARN, in the order the definition declares them
/// (`smithy_query(query="shape", shape="ConfigurationDefinitionInput")`).
///
/// The VERSION is here on recorded behaviour, not on inference: the model constrains the
/// create's `TypeVersion` by `@length(1, 128)` alone, and the recording of a create carrying
/// a 129-character version answers TWO clauses about that one member — the length, and the
/// form `crate::state::TYPE_VERSION_FORM` states — while the recording of one carrying a
/// version inside the length bound but outside that form answers the form clause by itself.
/// A caller's version therefore has to take the form a version takes on both write paths;
/// the model only happens to state it as a `@pattern` on one of them.
const CREATE_MANAGER_VALUE_FORMS: &[ValueSite] = &[
    ValueSite {
        list: Some(Member {
            wire: "ConfigurationDefinitions",
            clause: "configurationDefinitions",
        }),
        member: Member {
            wire: "TypeVersion",
            clause: "typeVersion",
        },
        clause: crate::state::type_version_form_clause,
    },
    ValueSite {
        list: Some(Member {
            wire: "ConfigurationDefinitions",
            clause: "configurationDefinitions",
        }),
        member: Member {
            wire: "LocalDeploymentAdministrationRoleArn",
            clause: "localDeploymentAdministrationRoleArn",
        },
        clause: crate::state::iam_role_arn_clause,
    },
];

/// The same role-ARN member on `UpdateConfigurationDefinition`'s own input, where it is no
/// element of a list. Its `TypeVersion` is NOT here: the model states that member's form as a
/// `@pattern` on it, so the centralized walk applies it
/// (`smithy_query(query="operation", operation="UpdateConfigurationDefinition")`).
const DEFINITION_VALUE_FORMS: &[ValueSite] = &[ValueSite {
    list: None,
    member: Member {
        wire: "LocalDeploymentAdministrationRoleArn",
        clause: "localDeploymentAdministrationRoleArn",
    },
    clause: crate::state::iam_role_arn_clause,
}];

/// The service settings' own `IAMRoleArn` member
/// (`smithy_query(query="operation", operation="UpdateServiceSettings")`).
const SERVICE_SETTINGS_VALUE_FORMS: &[ValueSite] = &[ValueSite {
    list: None,
    member: Member {
        wire: "ExplorerEnablingRoleArn",
        clause: "explorerEnablingRoleArn",
    },
    clause: crate::state::iam_role_arn_clause,
}];

/// How ONE operation's input is read and faulted: the shared collecting walk with that
/// operation's schema and input type baked in.
type InputCheck = fn(&dyn ServerHttpProtocol, &RtRequest) -> Vec<(Violation, SubmittedEcho)>;

/// What this module needs of one operation.
struct Checked {
    /// How a request is read and faulted as that operation's input.
    refuse: InputCheck,
    /// The maps that operation takes from the caller, whose declared key and value sets no
    /// walk ahead of a handler applies.
    sites: &'static [MapSite],
    /// The members whose FORM the model states other than as a `@pattern` on them, which no
    /// walk ahead of a handler applies either ([`ValueSite`]).
    forms: &'static [ValueSite],
}

/// Every violation that refuses `req` as `O`'s input, paired with the value the request
/// carried at the member each is about.
///
/// Read exactly the way the framework's own walk reads it — the protocol's deserializer
/// over the operation's input, then `constraints::validate` over the built value — through
/// the shared collecting walk, which owns every bound on what one clause may quote, so this
/// layer cannot find a different violation set from the walk behind it. EMPTY for a request
/// that satisfies the model and for a body the codec cannot read at all, which the
/// framework's own channel answers.
fn refused_input<O: Operation>(
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<(Violation, SubmittedEcho)> {
    ::service_common::validation::refusing_violations_with_echoes::<O>(protocol, req)
}

/// One table entry: the routing key the model names `O` by, and what this module needs of
/// it. Both halves are read off the operation rather than spelled out, so an entry cannot
/// name a key the routing table does not use.
fn check<O: Operation>(
    sites: &'static [MapSite],
    forms: &'static [ValueSite],
) -> (&'static str, Checked) {
    (
        O::NAME,
        Checked {
            refuse: refused_input::<O> as InputCheck,
            sites,
            forms,
        },
    )
}

/// Every modelled operation of this service, by the routing key the model names it by.
///
/// All of them are here because all of them share the half this layer exists for: an
/// operation left out would answer its boundary refusals with the framework's own elision of
/// the value a clause quotes.
fn checks<Eng: Send + Sync + 'static>() -> HashMap<&'static str, Checked> {
    HashMap::from([
        check::<crate::ops::create_configuration_manager::CreateConfigurationManager<Eng>>(
            CREATE_MANAGER_MAPS,
            CREATE_MANAGER_VALUE_FORMS,
        ),
        check::<crate::ops::delete_configuration_manager::DeleteConfigurationManager<Eng>>(&[], &[]),
        check::<crate::ops::get_configuration::GetConfiguration<Eng>>(&[], &[]),
        check::<crate::ops::get_configuration_manager::GetConfigurationManager<Eng>>(&[], &[]),
        check::<crate::ops::get_service_settings::GetServiceSettings<Eng>>(&[], &[]),
        check::<crate::ops::list_configuration_managers::ListConfigurationManagers<Eng>>(&[], &[]),
        check::<crate::ops::list_configurations::ListConfigurations<Eng>>(&[], &[]),
        check::<crate::ops::list_quick_setup_types::ListQuickSetupTypes<Eng>>(&[], &[]),
        check::<crate::ops::list_tags_for_resource::ListTagsForResource<Eng>>(&[], &[]),
        check::<crate::ops::tag_resource::TagResource<Eng>>(TAG_MAPS, &[]),
        check::<crate::ops::untag_resource::UntagResource<Eng>>(&[], &[]),
        check::<crate::ops::update_configuration_definition::UpdateConfigurationDefinition<Eng>>(
            DEFINITION_PARAMETER_MAPS,
            DEFINITION_VALUE_FORMS,
        ),
        check::<crate::ops::update_configuration_manager::UpdateConfigurationManager<Eng>>(&[], &[]),
        check::<crate::ops::update_service_settings::UpdateServiceSettings<Eng>>(
            &[],
            SERVICE_SETTINGS_VALUE_FORMS,
        ),
    ])
}

/// Serves a modelled operation through the framework exactly as the routing table would,
/// after stating every constraint refusal its input earns in one counted envelope.
///
/// It holds no operation of its own: the one it delegates to is the one the service's
/// routing table names for the request, so the framework owns the whole request walk and
/// every answer a request that IS valid gets; this layer owns only the refusal.
pub struct RequestConstraints {
    checks: HashMap<&'static str, Checked>,
}

impl RequestConstraints {
    /// The one value a service holds, built once in its constructor: the table is
    /// per-engine (an operation is generic over the engine it was constructed from), so it
    /// is built where the engine type is known rather than per request.
    #[must_use]
    pub fn new<Eng: Send + Sync + 'static>() -> Self {
        Self {
            checks: checks::<Eng>(),
        }
    }

    /// Whether one of this service's modelled operations serves `req` — the condition under
    /// which the service claims it for this layer, so a request that addresses no operation
    /// of this service keeps the front door's own refusal.
    #[must_use]
    pub fn serves(&self, definition: &dyn ErasedServiceDefinition, req: &RtRequest) -> bool {
        self.serving_key(definition, req).is_some()
    }

    /// The routing key of the operation that serves `req`: the one the model's own routing
    /// table names for it, and which this module holds a check for.
    fn serving_key<'r>(
        &self,
        definition: &dyn ErasedServiceDefinition,
        req: &'r RtRequest,
    ) -> Option<&'r str> {
        let key = definition.protocol().routing_key(req).ok()?;
        (self.checks.contains_key(key) && definition.routing_table().get(key).is_some())
            .then_some(key)
    }
}

impl ErasedOperation for RequestConstraints {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            let definition = svc.definition();
            // The codec the request is SERVED in, resolved the way the framework's own
            // dispatch resolves it: this service's own `override_protocol` where it states
            // one, else the model-derived protocol. A layer that read the request with a
            // different codec from the operation behind it would find a different violation
            // set.
            let protocol = svc
                .override_protocol()
                .unwrap_or_else(|| definition.protocol());
            let Some(key) = self.serving_key(definition, req) else {
                // Unreachable through `Service::override_operation`, which claims a request
                // only when an operation of the table serves it; answered as the framework
                // answers an unroutable request rather than guessed at.
                return definition.routing_error_response(req);
            };
            if let Some(refused) = self.checks.get(key).and_then(|checked| {
                refusal(checked, protocol, req).map(|(violations, message)| {
                    definition.refusal_response(
                        ::aws_smithy_schema_server::ProtocolError::Invalid(violations),
                        Some(Refused {
                            code: VALIDATION_EXCEPTION.to_string(),
                            message,
                        }),
                        req,
                    )
                })
            }) {
                return refused;
            }
            // Nothing to refuse: run the generated deserialize -> validate -> handle ->
            // serialize walk. Reached through the routing table rather than through
            // `override_operation`, which would route straight back here.
            match definition.routing_table().get(key) {
                Some(operation) => operation.run(svc, req, ctx).await,
                None => definition.routing_error_response(req),
            }
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` is "defer to the modelled operation the routing key names" — the operation
        // this layer delegates to, so its model-declared schemes decide and this layer
        // cannot weaken them.
        None
    }
}

/// The violations `req` earns against one operation's constraints and the counted envelope
/// they are stated in, or `None` when the request breaks none of them.
///
/// Split out of the wrapper because NOTHING in it is about the operation's own type: the
/// per-operation read is a function pointer, so this body is compiled once for the service
/// rather than once per operation.
fn refusal(
    checked: &Checked,
    protocol: &dyn ServerHttpProtocol,
    req: &RtRequest,
) -> Option<(Vec<Violation>, String)> {
    // The modelled constraints first, in the order the framework's own walk reports them,
    // with the value half of each clause restored to the value the request carried wherever
    // that walk elided it — and left exactly as that walk recorded it wherever it WITHHELD
    // it, because quoting a `@sensitive` member's value is a claim this service does not
    // make.
    let violations: Vec<Violation> = (checked.refuse)(protocol, req)
        .into_iter()
        .map(|(violation, echo)| {
            ::service_common::quoted_refusals::restored_keeping_withheld(violation, &echo)
        })
        .collect();
    // Every clause is the framework's own sentence over the violation as stated, with a
    // `@pattern` requirement quoted the way AWS quotes one on a JSON protocol — the same
    // rendering `override_refusal` states for a refusal this layer does not answer.
    let clauses = ::service_common::validation_message::stated_clauses(
        &Refusal::Invalid(violations.clone()),
        unanchored,
        |_| false,
    );
    // Then the constraint classes no walk ahead of a handler applies, each stated where AWS
    // states it:
    //
    // * a clause about the FORM of a MEMBER is one of that member's own clauses, so it is
    //   stated with them, ahead of the clause the walk reported about the same member;
    // * a clause about a COLLECTION is stated after the walk's clauses.
    //
    // Both are counted in this one envelope, because AWS counts every violation of one
    // request together, and both are bounded by [`MAX_STATED_CLAUSES`] rather than by the
    // size of anything the request carries.
    let document = submitted_document(req, checked);
    let Some(document) = document else {
        return Some((violations, envelope_over(&clauses)?));
    };
    let stated = MAX_STATED_CLAUSES.saturating_sub(clauses.len());
    let forms = form_clauses(&document, checked, stated);
    let maps = map_clauses(&document, checked, stated.saturating_sub(forms.len()));
    // WHERE each form clause goes, decided in ONE pass over the walk's clauses rather than by
    // re-scanning them per clause: the first clause the walk stated about that member, or the
    // end of the envelope when it stated none.
    let mut at: HashMap<&str, usize> = HashMap::new();
    for (index, violation) in violations.iter().enumerate() {
        at.entry(violation.path.as_str()).or_insert(index);
    }
    let mut ahead_of: Vec<Vec<(String, String)>> = vec![Vec::new(); violations.len()];
    let mut appended: Vec<(String, String)> = Vec::new();
    for (member, clause) in forms {
        match at.get(member.as_str()).copied() {
            Some(index) if index < ahead_of.len() => ahead_of[index].push((member, clause)),
            _ => appended.push((member, clause)),
        }
    }
    let mut stated_violations: Vec<Violation> = Vec::with_capacity(violations.len());
    let mut stated_clauses: Vec<String> = Vec::with_capacity(clauses.len());
    for (index, (violation, clause)) in violations.into_iter().zip(clauses).enumerate() {
        for (member, stated) in ahead_of.get_mut(index).map(std::mem::take).unwrap_or_default() {
            stated_violations.push(member_finding(member));
            stated_clauses.push(stated);
        }
        stated_violations.push(violation);
        stated_clauses.push(clause);
    }
    for (member, clause) in appended.into_iter().chain(maps) {
        stated_violations.push(member_finding(member));
        stated_clauses.push(clause);
    }
    Some((stated_violations, envelope_over(&stated_clauses)?))
}

/// The violation a finding of this layer's own travels with: the envelope and the status come
/// from the framework's refusal channel, which reads the violation list, and a finding is
/// about a member that walk reported none for — so it travels with the same placeholder the
/// shared tree states one with
/// (`service_common::validation_message::map_key_requirements_refusal`) and the clause beside
/// it is what the message carries.
fn member_finding(member: String) -> Violation {
    Violation {
        path: member,
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    }
}

/// The request's body as the caller WROTE it, read ONCE for every check of this layer, and
/// not at all for an operation with nothing to check.
///
/// The order a clause states a map's entries in is the order the document declares them
/// (`service_common::ordered_json`, the tree's one reading of a JSON document that keeps that
/// order), and the value is the one the request carried however long it was. A body this
/// cannot read as a JSON document carries nothing to hold to a set.
fn submitted_document(req: &RtRequest, checked: &Checked) -> Option<Document> {
    if checked.sites.is_empty() && checked.forms.is_empty() {
        return None;
    }
    ::service_common::transport_decoded_body::decoded(req)
        .and_then(|body| Document::read(::std::str::from_utf8(&body).ok()?).ok())
}

/// The clause each map the request carried earns, paired with the member path it is stated
/// at — at most `stated` of them, and empty for a request whose every map key and value is
/// inside its declared set.
///
/// A caller-sized list is read only as far as the clauses this layer may still state
/// ([`MAX_STATED_CLAUSES`]), so neither the clauses nor the work of finding them is sized by
/// the request.
fn map_clauses(document: &Document, checked: &Checked, stated: usize) -> Vec<(String, String)> {
    let mut clauses: Vec<(String, String)> = Vec::new();
    for site in checked.sites {
        for (member, entries) in submitted_maps(document, site, stated) {
            if clauses.len() >= stated {
                return clauses;
            }
            clauses.extend(
                site_clauses(&member, &entries, site.shape)
                    .into_iter()
                    .map(|clause| (member.clone(), clause)),
            );
        }
    }
    clauses.truncate(stated);
    clauses
}

/// The clause each member whose FORM the model states elsewhere earns, paired with the member
/// path it is stated at — at most `stated` of them, and empty for a request whose every such
/// value takes its form. Bounded as [`map_clauses`] is, for the same reason.
fn form_clauses(document: &Document, checked: &Checked, stated: usize) -> Vec<(String, String)> {
    checked
        .forms
        .iter()
        .flat_map(|site| {
            submitted_values(document, site, stated)
                .into_iter()
                .filter_map(|(member, value)| {
                    (site.clause)(&member, &value).map(|clause| (member, clause))
                })
        })
        .take(stated)
        .collect()
}

/// Every value the request carried at `site`, paired with the member path a clause about it
/// is stated at — the element's 1-based position and the collection step for a member of a
/// list element, exactly as the framework's walk spells the path of a modelled constraint on
/// the same member. At most `stated` of them, so a caller-sized list is read only as far as
/// this layer may still state a clause.
fn submitted_values(
    document: &Document,
    site: &ValueSite,
    stated: usize,
) -> Vec<(String, String)> {
    let Some(list) = &site.list else {
        return text_of(document, &site.member)
            .map(|value| vec![(site.member.clause.to_string(), value.to_string())])
            .unwrap_or_default();
    };
    let Some(elements) = document.get(list.wire).and_then(Document::entries) else {
        return Vec::new();
    };
    elements
        .iter()
        .enumerate()
        .take(stated)
        .filter_map(|(index, element)| {
            let value = text_of(element, &site.member)?;
            Some((
                format!(
                    "{}.{}.member.{}",
                    list.clause,
                    index + 1,
                    site.member.clause
                ),
                value.to_string(),
            ))
        })
        .collect()
}

/// The text `document` holds at `member`, or `None` when it carries no string there.
fn text_of<'d>(document: &'d Document, member: &Member) -> Option<&'d str> {
    document.get(member.wire)?.text()
}

/// Every map the request carried at `site`, paired with the member path a clause about it
/// is stated at: the member's own path for a map the input declares, and the element's
/// 1-based position and the collection step for a map declared on a list element, exactly
/// as the framework's walk spells the path of a modelled constraint on the same member.
///
/// Only the entries whose value is a STRING are read: the map's value shape is a string, so
/// a value of any other kind is one the codec refuses to build the input from at all. At most
/// `stated` maps are read, so a caller-sized list is read only as far as this layer may still
/// state a clause.
fn submitted_maps<'d>(
    document: &'d Document,
    site: &MapSite,
    stated: usize,
) -> Vec<(String, Vec<(&'d str, &'d str)>)> {
    let Some(list) = &site.list else {
        return entries_of(document, &site.map)
            .map(|entries| vec![(site.map.clause.to_string(), entries)])
            .unwrap_or_default();
    };
    let Some(elements) = document.get(list.wire).and_then(Document::entries) else {
        return Vec::new();
    };
    elements
        .iter()
        .enumerate()
        .take(stated)
        .filter_map(|(index, element)| {
            let entries = entries_of(element, &site.map)?;
            Some((
                format!(
                    "{}.{}.member.{}",
                    list.clause,
                    index + 1,
                    site.map.clause
                ),
                entries,
            ))
        })
        .collect()
}

/// The entries the map at `member` holds in `document`, in the order the document declares
/// them, or `None` when it carries no object there.
fn entries_of<'d>(document: &'d Document, member: &Member) -> Option<Vec<(&'d str, &'d str)>> {
    Some(
        document
            .get(member.wire)?
            .members()?
            .iter()
            .filter_map(|(key, value)| Some((key.as_str(), value.text()?)))
            .collect(),
    )
}

/// The clauses one map earns: one for its KEYS and one for its VALUES, each stated only
/// when an entry of the map broke that half's declared set.
///
/// One clause per half however many entries broke it, and each names the half's WHOLE
/// declared set rather than the one constraint that failed: every key of one map has to
/// satisfy the same set, so one offending map is ONE validation error.
fn site_clauses(member: &str, entries: &[(&str, &str)], shape: &MapShape) -> Vec<String> {
    let quoted = quoted_map(entries, shape);
    let mut clauses = Vec::new();
    if entries.iter().any(|(key, _)| !shape.admits_key(key)) {
        clauses.push(map_key_clause_quoting(
            member,
            quoted.as_deref(),
            shape.key_min,
            shape.key_max,
            Some(&unanchored(shape.key_pattern)),
        ));
    }
    if entries.iter().any(|(_, value)| !shape.admits_value(value)) {
        clauses.push(collection_clause(
            member,
            quoted.as_deref(),
            &map_value_set_requirement(&shape.value_requirements()),
        ));
    }
    clauses
}

/// The map a clause about `entries` quotes: the entries as a map renders — `{<key>=<value>,
/// …}`, the one rendering of that form (`service_common::validation::rendered_map`) — or
/// `None` where this service states no value at all: a `@sensitive` map, whose keys and
/// values are never rendered on the wire, and a rendering past [`MAX_QUOTED_MAP`].
fn quoted_map(entries: &[(&str, &str)], shape: &MapShape) -> Option<String> {
    if shape.sensitive {
        return None;
    }
    let rendered = ::service_common::validation::rendered_map(entries);
    (rendered.len() <= MAX_QUOTED_MAP).then_some(rendered)
}

impl MapShape {
    /// Whether `key` is inside the set the model declares for this map's keys: within the
    /// `@length` bounds, counted in CHARACTERS as Smithy counts a string's length, and
    /// admitted by the key `@pattern` — decided by the engine the framework's own boundary
    /// validator decides a `@pattern` with
    /// (`service_common::unapplied_patterns::modelled_pattern_admits`), so a key and a
    /// reported member are held to one expression by one engine.
    fn admits_key(&self, key: &str) -> bool {
        self.admits(key, Some(self.key_min), self.key_max, Some(self.key_pattern))
    }

    /// Whether `value` is inside the set the model declares for this map's values, read the
    /// same way [`Self::admits_key`] reads a key's.
    fn admits_value(&self, value: &str) -> bool {
        self.admits(
            value,
            Some(self.value_min),
            self.value_max,
            self.value_pattern,
        )
    }

    /// The one reading of a map half's declared set.
    fn admits(
        &self,
        value: &str,
        min_length: Option<i64>,
        max_length: i64,
        pattern: Option<&'static str>,
    ) -> bool {
        let length = i64::try_from(value.chars().count()).unwrap_or(i64::MAX);
        if min_length.is_some_and(|min| length < min) || length > max_length {
            return false;
        }
        pattern.is_none_or(|pattern| {
            ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
        })
    }

    /// What a value of this map has to satisfy, in the order a clause states the
    /// requirements — the `@length` maximum, then its minimum, then the `@pattern` the value
    /// shape declares — each sentence the framework's own
    /// (`service_common::validation_message::requirement`), so a requirement this layer
    /// lists cannot be worded differently from the one a reported member gets.
    ///
    /// The ORDER and the stated minimum are the same ones a clause about a map's KEYS states
    /// (`service_common::validation_message::map_key_refusal_quoting`, which this layer
    /// states the key half with): a `@length` that declares no minimum states `0`.
    fn value_requirements(&self) -> Vec<String> {
        [
            Some(requirement(ViolationKind::MaxLength(self.value_max))),
            Some(requirement(ViolationKind::MinLength(self.value_min))),
            self.value_pattern
                .map(|pattern| requirement(ViolationKind::Pattern(unanchored(pattern)))),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every key the table holds is one this service's generated routing table serves, and
    /// the table covers every operation this crate serves.
    ///
    /// What pins the table to the service: a checked operation the routing table cannot
    /// serve would be one this layer validates a request for and then has nothing to
    /// delegate to, and an operation MISSING from the table would answer its own boundary
    /// refusals with the framework's elision of the value a clause quotes.
    #[test]
    fn every_operation_this_crate_serves_is_checked() {
        // The engine is a type parameter and nothing in the table reads it (each operation
        // holds its own), so the unit type stands in for one here.
        let entry = crate::ServiceDefinition::<()>::new(::std::sync::Arc::new(()));
        for key in checks::<()>().keys() {
            assert!(
                entry.routing_table().get(key).is_some(),
                "case {key:?}: the routing table must serve every checked operation"
            );
        }
        let handlers = ::std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/ops"))
            .expect("the crate holds one handler file per operation")
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.path().extension().is_some_and(|kind| kind == "rs")
                    && entry.file_name() != "mod.rs"
            })
            .count();
        assert_eq!(
            checks::<()>().len(),
            handlers,
            "case every operation: this crate serves {handlers} operations, so that many \
             state their input refusals through this layer"
        );
    }
}
