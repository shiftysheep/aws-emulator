// SPDX-License-Identifier: CC0-1.0

//! A refusal whose clause QUOTES the value the request carried, as a wrapper any service
//! can serve its operations behind.
//!
//! # The rule
//!
//! An AWS constraint clause states the value that broke the constraint as the request
//! carried it — `Value '<the submitted value>' at '<member>' failed to satisfy
//! constraint: …` — however long that value was. The framework's own constraint walk
//! does not: it renders the value into the clause through a ceiling of its own (a
//! byte-bounded prefix plus `... [<n> bytes]`,
//! `vendor/smithy-schema-server/src/constraints.rs`), which is wire text AWS never
//! emits. A caller comparing the echo against what it sent then cannot find its own
//! value in it, and a caller that fixes the parameter from the clause is shown a value
//! it never submitted.
//!
//! # Why this cannot live in `Service::override_refusal`
//!
//! That seam is handed the violations ALONE — by then the value the framework elided is
//! gone, and the request it came from is out of reach. Restoring it takes the request, so
//! it has to happen where the request still is: around the operation. [`QuotedRefusals`]
//! is that wrapper. It re-reads the request through the framework's OWN machinery
//! ([`crate::validation::refusing_violations`] — the protocol's deserializer and
//! `constraints::validate` over the built input), so it cannot find a different set of
//! violations from the walk that follows it, and every bound on what one clause may quote
//! is that module's.
//!
//! The wording itself is NOT this wrapper's: the refusal is rendered through the service's
//! own [`Service::override_refusal`] and its generated envelope, exactly as the walk would
//! have rendered it. Only the clause's value half changes, and only where the framework
//! elided it.
//!
//! WHICH clauses have that value half restored is the service's own choice, because what AWS
//! quotes at a position is each operation's recorded fact: [`QuotedRefusals::new`] states the
//! submitted value at every position the walk can render one for, a collection included, and
//! [`QuotedRefusals::restoring_elided_values`] restores only the clause whose stored text is
//! the framework's elision of a value and leaves every other clause the framework's own text.
//! A service whose recorded clause names the member and the requirement ALONE where the
//! validating walk WITHHELD the value — a `@sensitive` member's — restores the elided value
//! and nothing else
//! ([`QuotedRefusals::over_restoring_elided_values_keeping_withheld`]), because putting a
//! withheld value back is a second, independent claim about that service.
//!
//! # Services still carrying their own copy
//!
//! The restoring rule predates this wrapper and is inlined in the service crates that
//! needed it before there was anywhere shared to put the wrapper itself
//! (`grep -rln 'quoting_the_whole_submitted_value' services/*/src` lists them). Those
//! copies are to be MIGRATED onto this module; nothing new should inline it again.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema_server::ProtocolError;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, Refusal, Service, Violation,
};

/// One modelled operation, served with every constraint clause of its refusals quoting the
/// value the request carried.
///
/// Nothing else is re-implemented: a request this wrapper does not refuse is handed to the
/// generated [`ErasedOperation::run`], which owns deserialize -> validate -> handle ->
/// serialize, telemetry and every modelled error.
///
/// The cost is DELIBERATE, and the same one [`crate::front_door`] states: a request that
/// IS refused is read twice, once here and once by the walk, because the framework hands
/// no already-built input to an operation. Both reads are the framework's own, over bytes
/// its body limits already bound. The second read is what a framework that handed the
/// built input to an operation would remove — until it does, the collecting walk is the
/// only place a clause's value half can be restored from.
///
/// The operation behind it is held ERASED, and the walk that reads its input as a function
/// POINTER, so the wrapper is ONE type rather than one per operation: nothing in the body
/// below is about which type carried the request, and a body compiled once for every
/// operation of every service that wraps one is what the test binary linking every service
/// cannot afford (the same reason `crate::validation`'s own walk splits its
/// type-independent half out).
pub struct QuotedRefusals {
    operation: Box<dyn ErasedOperation>,
    /// How the service answers the refusal THIS wrapper rendered
    /// ([`QuotedRefusals::answering`]). A refusal rendered here never reaches the layer the
    /// operation behind it is wrapped in, so a service whose error bodies are rewritten by
    /// such a layer states that rewrite here too; the default changes nothing.
    answered_as: crate::submitted_collections::AnsweredAs,
    /// Collects the violations of one request against the input schema of the operation
    /// BEHIND this wrapper — its own, or (for an operation already wrapped in another
    /// layer, which is no longer an [`Operation`]) the one named to [`Self::over`].
    collect: Collect,
}

/// How a wrapper collects the violations that refuse one request: the framework's own
/// walk, bound to one operation's input schema.
///
/// The PLAIN walk is held as the three values it needs — the read of the request's body
/// (the one thing per input TYPE), the input schema the violations are collected against,
/// and the echo mode — rather than as a function compiled once per operation. A mode that
/// post-processes what the walk found (the restoring modes below) is held the same way, as
/// those values plus WHICH restoring rule it applies ([`Restored`]). Why it matters: a body
/// per operation of every service that wraps one is what the test binary linking every
/// service cannot afford, which is the same reason this wrapper is ONE type rather than one
/// per operation.
enum Collect {
    /// The walk, reached through the crate's one non-generic entry to it
    /// ([`crate::validation::violations_read`]) with no per-operation body between.
    Walk {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
    },
    /// A mode that reads the same walk under one echo mode and then RESTORES the value half
    /// of each clause ([`Restored`] says which rule).
    ///
    /// Held as the values the walk needs rather than as a function compiled once per
    /// operation: a service that wraps EVERY operation pays one copy of whatever body it
    /// names per operation, which is what the test binary linking every service cannot
    /// afford — the same reason [`Collect`] holds the plain walk as values.
    Restoring {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
        restored: Restored,
    },
    /// The mode that answers ONLY the refusal whose clause this wrapper really RESTORED, and
    /// hands every other refused request to the operation behind it
    /// ([`QuotedRefusals::over_restoring_only_elided_values`]).
    ///
    /// Held as the two values the walk needs, for the reason [`Self::Restoring`] states.
    RestoredElidedValuesOnly {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
    },
    /// The mode that answers ONLY the refusal of a value outside the CLASS this service's
    /// request-body validator applies where the model declares a wider expression
    /// ([`QuotedRefusals::over_applying_the_class`]).
    ///
    /// Held as the values the two walks need — the read of the request's body, the input
    /// schema, the class keyed by the expression the model declares, and the nested body
    /// shapes that class reaches inside — rather than as a body compiled once per operation,
    /// for the reason [`Self::RestoringElidedValues`] states.
    ApplyingTheClass {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        applied: crate::unapplied_patterns::AppliedClass,
        nested: crate::unapplied_patterns::NestedBodyShapes,
    },
    /// The mode that states the WHOLE refusal itself, because its clauses need the
    /// COLLECTIONS the request carried
    /// ([`QuotedRefusals::over_grouping_elements_quoting_up_to`]).
    ///
    /// Held as the values the walk needs plus the service's own statement of a refusal,
    /// rather than as a body compiled per operation, for the reason [`Collect`] states.
    GroupingElements {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        /// The echo mode the one walk runs under: which carries the largest single value one
        /// clause quotes (the ceiling the SERVICE states) and the form a STRUCTURE inside a
        /// quoted collection is printed in.
        echoes: crate::validation::Echoes,
        /// Which restoring rule the violations are restored under before the service is
        /// asked to state them ([`Restored`]).
        restored: Restored,
        /// How the service states the refusal, asked with the collection each member
        /// carried ([`StatedGroupedRefusal`]).
        state: StatedGroupedRefusal,
    },
}

/// How a service states a whole constraint refusal whose clauses need the collections the
/// request carried.
///
/// The second argument answers, for the member path a clause is stated at, the collection
/// that member held, rendered as a clause quotes one
/// ([`crate::validation::submitted_lists`]) — the one value no violation carries, because a
/// constraint broken by one ELEMENT of a list is reported at that element while AWS reports
/// it at the list and quotes the whole of it. `None` from it leaves the clause without that
/// value, which is the fail-safe direction.
///
/// A plain function pointer, so one service states one refusal however many operations it
/// wraps: a body per operation is what the test binary linking every service cannot afford
/// (the reason [`Collect`] holds its modes as values).
pub type StatedGroupedRefusal =
    fn(&Refusal, &dyn Fn(&str) -> Option<String>) -> Option<smithy_server_runtime::Refused>;

/// Which restoring rule a [`Collect::Restoring`] mode applies to every violation of one
/// refusal — the shared rules, named rather than carried as a body compiled per operation.
#[derive(Debug, Clone, Copy)]
enum Restored {
    /// The WHOLE value the request carried, wherever the framework's walk elided it
    /// ([`crate::validation_message::quoting_the_whole_submitted_value`]).
    WholeValues,
    /// That, and the COLLECTION the request carried wherever that walk stored its own summary
    /// of the collection's size ([`restored_values_and_collections`]).
    ValuesAndCollections,
    /// The whole value, leaving a value the validating walk WITHHELD exactly as it recorded
    /// it ([`restored_keeping_withheld`]).
    WholeValuesKeepingWithheld,
    /// [`Self::ValuesAndCollections`], leaving a value the validating walk WITHHELD exactly as
    /// it recorded it ([`restored_values_and_collections_keeping_withheld`]) — the rule for a
    /// service whose clause about a `@sensitive` member states no value while its clause about
    /// a COLLECTION still quotes the collection the request carried.
    ValuesAndCollectionsKeepingWithheld,
}

impl Collect {
    /// The violations this mode finds in `req`. ONE body for every operation of every
    /// service, for the reason [`Collect`] states.
    fn violations(
        &self,
        protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
        req: &RtRequest,
    ) -> Vec<Violation> {
        match self {
            Self::Walk {
                read,
                schema,
                echoes,
            } => {
                crate::validation::violations_read(*read, schema, protocol, req, *echoes)
                    .violations
            }
            Self::Restoring {
                read,
                schema,
                echoes,
                restored,
            } => {
                let refusing =
                    crate::validation::violations_echoed(*read, schema, protocol, req, *echoes);
                match restored {
                    Restored::WholeValues => refusing
                        .into_iter()
                        .map(|(violation, echo)| {
                            crate::validation_message::quoting_the_whole_submitted_value(
                                violation, &echo,
                            )
                        })
                        .collect(),
                    Restored::ValuesAndCollections => restored_values_and_collections(refusing),
                    Restored::ValuesAndCollectionsKeepingWithheld => {
                        restored_values_and_collections_keeping_withheld(refusing)
                    }
                    Restored::WholeValuesKeepingWithheld => refusing
                        .into_iter()
                        .map(|(violation, echo)| restored_keeping_withheld(violation, &echo))
                        .collect(),
                }
            }
            // Nothing restored is nothing for this wrapper to answer: an empty set is what
            // [`QuotedRefusals::refusal`] reads as "leave this request to the operation", so a
            // refusal whose clauses the framework already wrote from the submitted value is
            // answered by the framework's own sequence, exactly as it was before the wrapper.
            Self::RestoredElidedValuesOnly { read, schema } => {
                let refusing = crate::validation::refusing_violations_with_echoes_read(
                    *read, schema, protocol, req,
                );
                let mut restored_any = false;
                let quoted: Vec<Violation> = refusing
                    .into_iter()
                    .map(|(violation, echo)| {
                        let restored =
                            crate::validation_message::quoting_the_whole_submitted_value(
                                violation.clone(),
                                &echo,
                            );
                        restored_any |= restored != violation;
                        restored
                    })
                    .collect();
                match restored_any {
                    true => quoted,
                    false => Vec::new(),
                }
            }
            // The class this service's validator APPLIES where the model declares a wider
            // expression, measured over the SAME built input the walk validates
            // ([`crate::unapplied_patterns::violations_outside_the_applied_class_read`]).
            // Nothing outside it is nothing for this wrapper to answer: an empty set is what
            // [`QuotedRefusals::refusal`] reads as "leave this request to the operation", so
            // every OTHER refusal of this operation is still stated by the framework's own
            // sequence, with the clauses that walk wrote, exactly as it was before the wrapper.
            Self::ApplyingTheClass {
                read,
                schema,
                applied,
                nested,
            } => {
                let outside: Vec<Violation> =
                    crate::unapplied_patterns::violations_outside_the_applied_class_read(
                        *read, schema, protocol, req, *applied, nested,
                    )
                    .into_iter()
                    // The violation already carries the value a clause of the service quotes,
                    // so the echo beside it is dropped.
                    .map(|(violation, _echo)| violation)
                    .collect();
                if outside.is_empty() {
                    return Vec::new();
                }
                // Both sets state ONE refusal: a request breaking a constraint the walk
                // applied and one it does not apply at all is one counted refusal with a
                // clause for each, the clauses placed where their members are declared and
                // otherwise in the order they were collected. The walk's own clauses are
                // taken as the framework wrote them, so a clause this service already states
                // one way is unchanged by the set added beside it.
                let walked = crate::validation::violations_read(
                    *read,
                    schema,
                    protocol,
                    req,
                    crate::validation::Echoes::Rendered,
                )
                .violations;
                crate::unapplied_patterns::stated_together_keeping_clause_order(
                    schema, walked, outside,
                )
            }
            // The mode that STATES its own refusal is read through
            // [`Self::stated_violations`], which hands back the collections its clauses need
            // beside these violations; asked for the violations alone it answers the same
            // ones, restored by the same two shared rules.
            Self::GroupingElements {
                read,
                schema,
                echoes,
                restored,
                state: _,
            } => restored_under(
                *restored,
                Self::grouping_walk(*read, schema, protocol, req, *echoes).0,
            ),
        }
    }

    /// The violations of one request paired with the COLLECTIONS a clause may quote, keyed by
    /// the member path it is stated at — the one read of the request the grouping mode's
    /// clauses are built from.
    fn grouping_walk(
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
        req: &RtRequest,
        echoes: crate::validation::Echoes,
    ) -> (
        Vec<(Violation, crate::validation::SubmittedEcho)>,
        std::collections::HashMap<String, String>,
    ) {
        crate::validation::violations_echoed_with_collections(read, schema, protocol, req, echoes)
    }
}

impl QuotedRefusals {
    /// `Self` over one collecting mode: the ONE body that builds this wrapper.
    ///
    /// Non-generic on purpose, and the reason every constructor below delegates to it. Each of
    /// those is instantiated once per OPERATION of every service that wraps one, so a copy of
    /// the construction inside each is a copy per operation of the whole fleet — the cost
    /// [`Collect`] already holds its modes as VALUES to avoid, and what the one test binary
    /// that links every service crate cannot afford.
    fn collecting(operation: Box<dyn ErasedOperation>, collect: Collect) -> Self {
        Self {
            operation,
            answered_as: crate::submitted_collections::as_rendered,
            collect,
        }
    }

    /// [`Self::collecting`] over the plain walk ([`Collect::Walk`]).
    fn walking(
        operation: Box<dyn ErasedOperation>,
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
    ) -> Self {
        Self::collecting(
            operation,
            Collect::Walk {
                read,
                schema,
                echoes,
            },
        )
    }

    /// [`Self::collecting`] over a mode that RESTORES the value half of a clause
    /// ([`Collect::Restoring`]).
    fn restoring_under(
        operation: Box<dyn ErasedOperation>,
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
        restored: Restored,
    ) -> Self {
        Self::collecting(
            operation,
            Collect::Restoring {
                read,
                schema,
                echoes,
                restored,
            },
        )
    }

    /// [`Self::collecting`] over the mode that states its own GROUPED refusal
    /// ([`Collect::GroupingElements`]).
    fn grouping(
        operation: Box<dyn ErasedOperation>,
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
        restored: Restored,
        state: StatedGroupedRefusal,
    ) -> Self {
        Self::collecting(
            operation,
            Collect::GroupingElements {
                read,
                schema,
                echoes,
                restored,
                state,
            },
        )
    }

    /// Wrap one operation, already constructed from the shared engine.
    pub fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self::walking(
            Box::new(operation),
            crate::validation::read_of::<O>(),
            <O as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::Submitted,
        )
    }

    /// [`Self::new`], with the largest single value one clause may quote stated by the
    /// SERVICE rather than taken from [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// What it is for: the shared ceiling is sized for the members most models declare, and
    /// a model that declares a `@length` maximum ABOVE it — a policy document, a template —
    /// has refusals whose value could never be quoted in full, which is the one thing an AWS
    /// constraint clause always does. A service whose model declares such a member states its
    /// own ceiling here, from that member's declared maximum, so the ceiling is a MODEL
    /// constant and no response is sized by the request. Everything else is [`Self::new`]'s:
    /// the same collecting walk, the same violations, the same per-message total, and the same
    /// wording through the service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation's own type
    /// to be inferred from the argument as it is for [`Self::new`]:
    /// `QuotedRefusals::quoting_up_to::<MAX, _>(operation)`.
    pub fn quoting_up_to<const MAX_ECHO: usize, O: Operation + ErasedOperation + 'static>(
        operation: O,
    ) -> Self {
        Self::walking(
            Box::new(operation),
            crate::validation::read_of::<O>(),
            <O as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::SubmittedUpTo(MAX_ECHO),
        )
    }

    /// The same wrapper, restoring ONLY the clause whose stored text IS the framework's
    /// elision of the submitted value ([`crate::validation_message::quoting_the_whole_submitted_value`]).
    ///
    /// For a service whose OTHER clauses are recorded as the framework already writes them:
    /// the count summary of a collection whose own `@length` was broken (`<n> items`), a value
    /// with no text rendering, a `@sensitive` value the validating walk withheld. [`Self::new`]
    /// states the value AWS quotes at every one of those positions too, which is right for a
    /// service whose recordings show it and a regression for one whose recordings show the
    /// summary — so which of the two a service serves is the service's own choice, and this is
    /// the narrower one. Everything else is [`Self::new`]'s: the same collecting walk, the same
    /// violations, the same bounds, the same wording through the service's own refusal channel.
    pub fn restoring_elided_values<O: Operation + ErasedOperation + 'static>(
        operation: O,
    ) -> Self {
        Self::restoring_under(
            Box::new(operation),
            crate::validation::read_of::<O>(),
            <O as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::Renderings,
            Restored::WholeValues,
        )
    }

    /// [`Self::restoring_elided_values`], with the largest single value one clause may quote
    /// stated by the SERVICE rather than taken from [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// The knob [`Self::quoting_up_to`] takes, on the mode that restores ONLY the clause the
    /// framework elided, and it is stated for the same reason: the shared ceiling is sized for
    /// the members most models declare, and a model that declares a `@length` maximum ABOVE it
    /// — a policy document, a template — has refusals whose value could never be quoted in
    /// full, which is the one thing an AWS constraint clause always does. A service whose model
    /// declares such a member states its own ceiling here, from that member's declared maximum,
    /// so the ceiling is a MODEL constant and no response is sized by the request. Everything
    /// else is [`Self::restoring_elided_values`]'s: the same collecting walk, the same
    /// violations, the same treatment of every clause the framework wrote from something that
    /// is not an elided value, and the same wording through the service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation's own type to
    /// be inferred from the argument.
    pub fn restoring_elided_values_quoting_up_to<
        const MAX_ECHO: usize,
        O: Operation + ErasedOperation + 'static,
    >(
        operation: O,
    ) -> Self {
        Self::restoring_under(
            Box::new(operation),
            crate::validation::read_of::<O>(),
            <O as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::RenderingsQuotingUpTo(MAX_ECHO),
            Restored::WholeValues,
        )
    }
}

impl QuotedRefusals {
    /// Wrap an operation that is already wrapped in another layer — so it is an
    /// [`ErasedOperation`] but no longer an [`Operation`] — naming the operation `S` whose
    /// input schema its violations are collected against.
    ///
    /// The layer is handed over ALREADY BOXED: `S` is named explicitly here, and a second
    /// type parameter for the layer's own type would have to be named with it, so erasing it
    /// at the call site is what keeps `S` the only thing a caller spells.
    pub fn over<S: Operation>(operation: Box<dyn ErasedOperation>) -> Self {
        Self::walking(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::Submitted,
        )
    }

    /// [`Self::over`] for a service that restores only the clause the framework elided
    /// ([`Self::restoring_elided_values`]).
    pub fn over_restoring_elided_values<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::restoring_under(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::Renderings,
            Restored::WholeValues,
        )
    }

    /// [`Self::over_restoring_elided_values`] for a service whose clause about a COLLECTION
    /// member quotes that collection too.
    ///
    /// Two classes of clause carry a value the framework's own walk did not write from the
    /// request, and a service whose recordings show both needs both restored out of ONE read
    /// of it: a value the walk ELIDED (the scalar case
    /// [`Self::over_restoring_elided_values`] answers) and a collection the walk could only
    /// SUMMARISE — `<n> items` for a list, `<n> entries` for a map, neither of which any
    /// caller sent — where AWS quotes the collection itself, rendered the way a list or a map
    /// renders ([`crate::validation_message::quoting_the_submitted_collection`]). Both
    /// restorations run over the same collected violations, so a request is still read once
    /// and every other clause keeps the framework's own text: a collection whose elements the
    /// shared walk cannot render, or one past the bounds that walk states, keeps the summary.
    pub fn over_restoring_elided_values_and_collections<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::restoring_under(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::Renderings,
            Restored::ValuesAndCollections,
        )
    }

    /// [`Self::over_restoring_elided_values_and_collections`], with the largest single value
    /// one clause may quote stated by the SERVICE rather than taken from
    /// [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// The knob [`Self::quoting_up_to`] takes, on the mode that restores BOTH an elided value
    /// and a summarised collection, and it is stated for the same reason: the shared ceiling
    /// is sized for the members most models declare, and a model that declares a `@length`
    /// maximum ABOVE it — a policy document, a template — has refusals whose value could never
    /// be quoted in full, which is the one thing an AWS constraint clause always does. A
    /// service whose model declares such a member states its own ceiling here, from that
    /// member's declared maximum, so the ceiling is a MODEL constant and no response is sized
    /// by the request. Everything else is
    /// [`Self::over_restoring_elided_values_and_collections`]'s: one collecting walk, the same
    /// violations, the same bounds on a COMPOSITE's rendering, the same wording through the
    /// service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_restoring_elided_values_and_collections_quoting_up_to<
        const MAX_ECHO: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::restoring_under(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::RenderingsQuotingUpTo(MAX_ECHO),
            Restored::ValuesAndCollections,
        )
    }

    /// [`Self::over_restoring_elided_values_and_collections`] for a service whose quoted
    /// collection holds STRUCTURE (or union) elements and is declared longer than the shared
    /// walk's own ceilings.
    ///
    /// Two things the mode above cannot do, and a service whose recordings show a clause
    /// quoting such a collection needs both out of ONE read of the request:
    ///
    /// * an element of structure type is rendered under the shape its own members declare,
    ///   with a member the request left unset printed as `null` — the form the validation
    ///   layer in front of a service prints a modelled structure in, where the mode above
    ///   renders only what a scalar element renders
    ///   ([`crate::validation::refusing_violations_with_declared_echoes_rendering_up_to`]
    ///   states the limits of that recovery);
    /// * the POSITIONS the walk may visit and the bytes ONE composite's rendering is kept up
    ///   to are the SERVICE's, because a composite renders only from children the walk
    ///   reached: a list the model admits a couple of hundred structure elements in needs
    ///   more of both than the shared defaults, which are sized for the members most models
    ///   declare. Both ceilings are read from the collection's own declared maximum, so they
    ///   are MODEL constants and no response is sized by the request, and past either of them
    ///   the framework's own count summary stands — the fail-safe direction.
    ///
    /// Everything else is [`Self::over_restoring_elided_values_and_collections`]'s: one
    /// collecting walk, the same violations, the same two restoring rules applied in turn, and
    /// the same wording through the service's own refusal channel.
    ///
    /// The ceilings are named FIRST, so a caller spells them and leaves the operation they are
    /// collected against to be named after them.
    pub fn over_restoring_elided_values_and_declared_collections_rendering_up_to<
        const MAX_POSITIONS: usize,
        const MAX_RENDER: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::restoring_under(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::DeclaredRenderingsRenderingUpTo(MAX_POSITIONS, MAX_RENDER),
            Restored::ValuesAndCollections,
        )
    }

    /// [`Self::over_restoring_elided_values`], answering ONLY the refusal whose clause it really
    /// restored — every other refused request is handed to the operation behind the wrapper, so
    /// the framework's own sequence refuses it exactly as it would without the wrapper.
    ///
    /// For a service whose OTHER refusals are recorded as the framework ALREADY answers them,
    /// code and all: an absent required member reaches the framework's deserializer rather than
    /// its constraint walk, and a service may answer that under a different code from a value
    /// outside a declared bound. Restoring a clause must not move such a refusal from one code to
    /// the other, so a request in which nothing was restored is left where it was. Everything else
    /// is [`Self::over_restoring_elided_values`]'s: the same collecting walk, the same violations,
    /// the same bounds, and the same wording through the service's own refusal channel.
    pub fn over_restoring_only_elided_values<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::collecting(
            operation,
            Collect::RestoredElidedValuesOnly {
                read: crate::validation::read_of::<S>(),
                schema: <S as Operation>::INPUT_SCHEMA,
            },
        )
    }

    /// [`Self::over`] for a service whose request-body validator holds a member to a CLASS the
    /// model does not declare — typically one the published expression merely GENERALISES, so
    /// a value the modelled constraint walk admits is refused as invalid input all the same
    /// ([`crate::unapplied_patterns`], which owns that rule and finds the positions off the
    /// operation's own input schema).
    ///
    /// The class arrives keyed by the expression the model declares for the member
    /// ([`crate::unapplied_patterns::AppliedClass`]) and is measured AFTER the modelled
    /// violations, so a request breaking a constraint the model DOES declare keeps that
    /// clause; the two sets are stated as ONE refusal, worded through the service's own
    /// refusal channel exactly as the walk's own set is. A request carrying no value outside
    /// the class is left to the operation behind the wrapper untouched, so this mode changes
    /// nothing about any other refusal of the operations it wraps.
    pub fn over_applying_the_class<S: Operation>(
        operation: Box<dyn ErasedOperation>,
        applied: crate::unapplied_patterns::AppliedClass,
        nested: crate::unapplied_patterns::NestedBodyShapes,
    ) -> Self {
        Self::collecting(
            operation,
            Collect::ApplyingTheClass {
                read: crate::validation::read_of::<S>(),
                schema: <S as Operation>::INPUT_SCHEMA,
                applied,
                nested,
            },
        )
    }

    /// [`Self::over_restoring_elided_values`] for a service whose clause states NO value at a
    /// member the validating walk WITHHELD one for.
    ///
    /// The restoring step puts a withheld value — a `@sensitive` member's, which the
    /// framework's walk drops as it records the violation — back as that walk itself would
    /// have stored it, for a service whose published clause quotes it. A service whose
    /// recordings show that clause naming the member and the requirement ALONE needs the
    /// redaction left in place, and the two are independent claims about the service being
    /// reproduced, so which of them it serves is chosen here. Everything else is
    /// [`Self::over_restoring_elided_values`]'s: the same collecting walk, the same
    /// violations, the same bounds, the same wording through the service's own refusal
    /// channel.
    pub fn over_restoring_elided_values_keeping_withheld<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::over_restoring_elided_values_keeping_withheld_read(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
        )
    }

    /// [`Self::over_restoring_elided_values_keeping_withheld`] for a caller holding the
    /// operation's READ and input schema as VALUES rather than as a type.
    ///
    /// What a table that wraps EVERY operation it serves needs
    /// ([`crate::front_door::FrontDoorTable::restoring_elided_values`]): a constructor named
    /// with the operation's type is a body compiled once per operation of every service that
    /// wraps one, which is what the test binary linking every service cannot afford — the same
    /// reason [`Collect`] holds the walk as values.
    pub(crate) fn over_restoring_elided_values_keeping_withheld_read(
        operation: Box<dyn ErasedOperation>,
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
    ) -> Self {
        Self::restoring_under(
            operation,
            read,
            schema,
            crate::validation::Echoes::Renderings,
            Restored::WholeValuesKeepingWithheld,
        )
    }

    /// [`Self::over_restoring_elided_values_keeping_withheld`], with the largest single value
    /// one clause may quote stated by the SERVICE rather than taken from
    /// [`crate::validation::MAX_RESTORED_ECHO`].
    ///
    /// The knob [`Self::quoting_up_to`] takes, on the mode that restores an elided value and
    /// leaves a withheld one withheld, and it is stated for the same reason: the shared ceiling
    /// is sized for the members most models declare, and a model that declares a `@length`
    /// maximum ABOVE it — a policy document, a template — has refusals whose value could never
    /// be quoted in full, which is the one thing an AWS constraint clause always does. A
    /// service whose model declares such a member states its own ceiling here, from that
    /// member's declared maximum, so the ceiling is a MODEL constant and no response is sized
    /// by the request. Everything else is
    /// [`Self::over_restoring_elided_values_keeping_withheld`]'s: the same collecting walk, the
    /// same violations, the same treatment of a value the walk withheld, and the same wording
    /// through the service's own refusal channel.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_restoring_elided_values_keeping_withheld_quoting_up_to<
        const MAX_ECHO: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self::restoring_under(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::RenderingsQuotingUpTo(MAX_ECHO),
            Restored::WholeValuesKeepingWithheld,
        )
    }

    /// [`Self::over_restoring_elided_values_and_collections_quoting_up_to`] for a service
    /// whose clause about a constraint ONE ELEMENT of a list broke is stated AT THE LIST,
    /// quoting the whole collection that member held.
    ///
    /// The one class of clause no wording seam can state: the framework's walk reports such a
    /// constraint at the element (`<list>.<position>.member`) with the one requirement that
    /// failed, while AWS reports it at the list member, quotes the collection the request
    /// carried and nests every requirement the ELEMENT shape declares. The collection is the
    /// value no violation carries and only the request can answer, and
    /// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is
    /// handed the violations alone — so this mode asks the SERVICE to state the whole refusal
    /// ([`StatedGroupedRefusal`], which the service builds out of the shared grouping
    /// [`crate::validation_message::aws_validation_refusal_over_elements_quoting`] and its
    /// siblings) and hands it those collections.
    ///
    /// Everything else is
    /// [`Self::over_restoring_elided_values_and_collections_quoting_up_to`]'s: ONE collecting
    /// walk of the request, the same two restoring rules applied to every violation in turn,
    /// the same ceiling on the value one clause quotes, and the framework's own refusal
    /// channel and status. A service whose statement answers `None` keeps the framework's own
    /// rendering, which is the fail-safe direction.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_grouping_elements_quoting_up_to<const MAX_ECHO: usize, S: Operation>(
        operation: Box<dyn ErasedOperation>,
        state: StatedGroupedRefusal,
    ) -> Self {
        Self::grouping(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::MappedRenderingsQuotingUpTo(MAX_ECHO),
            Restored::ValuesAndCollections,
            state,
        )
    }

    /// [`Self::over_grouping_elements_quoting_up_to`] for a service whose clause quoting a
    /// COLLECTION of structures prints each element over every member its shape DECLARES — in
    /// declaration order, one the request left unset as `null` — rather than over the members
    /// the request set.
    ///
    /// Both forms are AWS's, printed by different layers (`crate::validation`'s own
    /// `StructureForm` states which), so which one a service states is a fact about the layer
    /// its recordings show. `shapes` answers the one position a member schema cannot: a
    /// structure reached as a struct MEMBER or a map VALUE, whose schema carries the member's
    /// own name and nothing of its target's members — a shape it does not name keeps the
    /// members the request set, which is the fail-safe direction. Everything else is
    /// [`Self::over_grouping_elements_quoting_up_to`]'s: ONE collecting walk, the same
    /// violations, the same restoring rules, the same ceiling on the value one clause quotes,
    /// the same statement asked of the service, and the framework's own refusal channel and
    /// status.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_grouping_elements_declaring_members_quoting_up_to<
        const MAX_ECHO: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
        state: StatedGroupedRefusal,
        shapes: crate::validation::DeclaringShapes,
    ) -> Self {
        Self::grouping(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::DeclaredMappedRenderingsQuotingUpTo(MAX_ECHO, shapes),
            Restored::ValuesAndCollections,
            state,
        )
    }

    /// [`Self::over_grouping_elements_quoting_up_to`] for a service whose clause states NO
    /// value at a member the validating walk WITHHELD one for.
    ///
    /// The choice [`Self::over_restoring_elided_values_keeping_withheld`] takes, on the mode
    /// that also groups a constraint a list's ELEMENTS broke: a service whose recordings show
    /// a `@sensitive` member's clause naming the member and the requirement ALONE needs that
    /// redaction left in place, while the clause stated at a COLLECTION still quotes the
    /// collection the request carried — which the walk never withheld, because a collection's
    /// own `@length` is checked on the member before the walk descends into it. Everything
    /// else is [`Self::over_grouping_elements_quoting_up_to`]'s: ONE collecting walk, the same
    /// violations, the same ceiling on the value one clause quotes, the same statement asked
    /// of the service, and the framework's own refusal channel and status.
    ///
    /// The ceiling is named FIRST, so a caller spells it and leaves the operation it is
    /// collected against to be named after it.
    pub fn over_grouping_elements_keeping_withheld_quoting_up_to<
        const MAX_ECHO: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
        state: StatedGroupedRefusal,
    ) -> Self {
        Self::grouping(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::MappedRenderingsQuotingUpTo(MAX_ECHO),
            Restored::ValuesAndCollectionsKeepingWithheld,
            state,
        )
    }

    /// [`Self::over_grouping_elements_keeping_withheld_quoting_up_to`], with the POSITIONS
    /// the collecting walk may visit and the BYTES its renderings may hold stated by the
    /// SERVICE as well.
    ///
    /// What it is for: a composite renders only from children the walk REACHED, and its own
    /// rendering is recorded after theirs, so a collection longer than the shared position
    /// count — a model may admit a thousand elements, and a request that breaks that maximum
    /// carries more than that — is answered with no rendering at all, leaving the clause
    /// about the collection's own `@length` with the framework's size summary where AWS
    /// quotes the collection itself. A service whose model declares such a collection states
    /// both ceilings from its declared maximum, so they are MODEL constants and no response
    /// is sized by the request, and past either of them the framework's own summary stands —
    /// the fail-safe direction.
    ///
    /// Everything else is
    /// [`Self::over_grouping_elements_keeping_withheld_quoting_up_to`]'s: ONE collecting walk,
    /// the same violations, the same two restoring rules with a value the validating walk
    /// WITHHELD left withheld, the same statement asked of the service, and the framework's
    /// own refusal channel and status.
    ///
    /// The ceilings are named FIRST, so a caller spells them and leaves the operation they
    /// are collected against to be named after them.
    pub fn over_grouping_elements_keeping_withheld_rendering_up_to<
        const MAX_POSITIONS: usize,
        const MAX_RENDER: usize,
        S: Operation,
    >(
        operation: Box<dyn ErasedOperation>,
        state: StatedGroupedRefusal,
    ) -> Self {
        Self::grouping(
            operation,
            crate::validation::read_of::<S>(),
            <S as Operation>::INPUT_SCHEMA,
            crate::validation::Echoes::MappedRenderingsRenderingUpTo(MAX_POSITIONS, MAX_RENDER),
            Restored::ValuesAndCollectionsKeepingWithheld,
            state,
        )
    }

    /// How this service answers the refusal this wrapper renders.
    ///
    /// A refusal this wrapper renders is answered BEFORE the operation behind it runs, so it
    /// never passes through the layer that operation is wrapped in — and a service whose
    /// error bodies carry their text in a member of its own
    /// (`crate::error_detail_member`) words every body through such a layer. Stating that
    /// rewrite here is what keeps the body this wrapper answers with and the body the
    /// framework's own channel answers with one envelope. The default
    /// ([`crate::submitted_collections::as_rendered`]) changes nothing, which is right for a
    /// service whose error bodies are the renderer's own.
    #[must_use]
    pub fn answering(self, answered_as: crate::submitted_collections::AnsweredAs) -> Self {
        Self {
            answered_as,
            ..self
        }
    }

    /// How this service refuses `req`, with each clause quoting the value the request
    /// carried — or `None` when `req` breaks no modelled constraint, which leaves it to
    /// the wrapped operation.
    fn refusal(&self, svc: &dyn Service, req: &RtRequest) -> Option<RtResponse> {
        let definition = svc.definition();
        // The mode that STATES its own refusal needs the collections the request carried
        // beside the violations, so it reads the request through its own one walk and words
        // the answer itself; every other mode is worded by the service's refusal seam.
        if let Collect::GroupingElements {
            read,
            schema,
            echoes,
            restored,
            state,
        } = &self.collect
        {
            let (refusing, collections) =
                Collect::grouping_walk(*read, schema, definition.protocol(), req, *echoes);
            if refusing.is_empty() {
                return None;
            }
            let violations = restored_under(*restored, refusing);
            let chosen = state(&Refusal::Invalid(violations.clone()), &|member| {
                collections.get(member).cloned()
            });
            return Some(definition.refusal_response(
                ProtocolError::Invalid(violations),
                chosen,
                req,
            ));
        }
        let violations = self.collect.violations(definition.protocol(), req);
        if violations.is_empty() {
            return None;
        }
        // The service's own wording, asked exactly as the framework's walk asks it, so a
        // refusal this wrapper renders and one the walk renders cannot differ in anything
        // but the clause's value half.
        let chosen = svc.override_refusal(&Refusal::Invalid(violations.clone()));
        Some(definition.refusal_response(ProtocolError::Invalid(violations), chosen, req))
    }
}

/// The two shared restoring rules applied in turn to every violation of one refusal: a clause
/// whose stored text is the framework's elision of a value is restored from the echo, and a
/// clause whose stored text is the framework's size summary of a collection is restored to
/// that collection's own rendering. A clause that is neither keeps the framework's own text.
///
/// One body for every mode that restores both, so the ceiling a mode states cannot come with a
/// second spelling of the restoring itself.
///
/// `pub` for the same reason [`restored_keeping_withheld`] is: a service whose refusal ALSO
/// groups a constraint broken by a collection's elements at the collection member cannot be
/// served by a mode of this wrapper — the grouping needs the operation's input schema and the
/// lists the request carried, neither of which reaches
/// [`Service::override_refusal`] — so it wraps its own operations and
/// applies the two restoring rules through THIS step rather than through a second spelling of
/// them.
pub fn restored_values_and_collections(
    refusing: Vec<(Violation, crate::validation::SubmittedEcho)>,
) -> Vec<Violation> {
    refusing
        .into_iter()
        .map(|(violation, echo)| {
            let restored =
                crate::validation_message::quoting_the_whole_submitted_value(violation, &echo);
            crate::validation_message::quoting_the_submitted_collection(restored, echo)
        })
        .collect()
}

/// [`restored_values_and_collections`], leaving a value the validating walk WITHHELD exactly
/// as that walk recorded it — so a `@sensitive` member's clause states no value, while the
/// clause stated at a COLLECTION still quotes the collection the request carried.
///
/// The two rules composed, each the one this module already owns
/// ([`restored_keeping_withheld`] and
/// [`crate::validation_message::quoting_the_submitted_collection`]), so a service that needs
/// both does not spell either a second time.
#[must_use]
pub fn restored_values_and_collections_keeping_withheld(
    refusing: Vec<(Violation, crate::validation::SubmittedEcho)>,
) -> Vec<Violation> {
    refusing
        .into_iter()
        .map(|(violation, echo)| {
            let restored = restored_keeping_withheld(violation, &echo);
            crate::validation_message::quoting_the_submitted_collection(restored, echo)
        })
        .collect()
}

/// `refusing` restored under the rule `restored` names — the ONE dispatch between the two
/// collection-restoring rules, so the mode that states its own refusal and the one that words
/// it through the service's seam cannot restore one violation two ways.
fn restored_under(
    restored: Restored,
    refusing: Vec<(Violation, crate::validation::SubmittedEcho)>,
) -> Vec<Violation> {
    match restored {
        Restored::ValuesAndCollectionsKeepingWithheld => {
            restored_values_and_collections_keeping_withheld(refusing)
        }
        _ => restored_values_and_collections(refusing),
    }
}

/// ONE violation with the value half restored where the framework's walk ELIDED it, and left
/// exactly as that walk recorded it where it WITHHELD it.
///
/// The rule [`QuotedRefusals::over_restoring_elided_values_keeping_withheld`] applies to a whole
/// refusal, stated for one violation so that a service whose refusal needs the collections the
/// request carried — which this wrapper cannot hand to the wording seam, since
/// [`Service::override_refusal`](smithy_server_runtime::Service::override_refusal) is given the
/// violations alone — restores its clauses through the SAME step rather than through a second
/// spelling of it. Such a service is to be migrated onto a mode of this wrapper once one exists;
/// the restoring rule itself must not be written twice meanwhile.
#[must_use]
pub fn restored_keeping_withheld(
    violation: Violation,
    echo: &crate::validation::SubmittedEcho,
) -> Violation {
    if violation.sensitive {
        violation
    } else {
        crate::validation_message::quoting_the_whole_submitted_value(violation, echo)
    }
}

impl ErasedOperation for QuotedRefusals {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The definition is read, used and dropped inside this one call:
            // `&dyn ErasedServiceDefinition` is not `Sync`, so holding it across the await
            // below would make this future non-`Send`.
            if let Some(response) = self.refusal(svc, req) {
                return (self.answered_as)(response);
            }
            self.operation.run(svc, req, ctx).await
        })
    }

    /// The wrapped operation's modelled auth schemes: wrapping an operation must not
    /// change which schemes sign it.
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        self.operation.auth_schemes()
    }
}
