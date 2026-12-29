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
/// post-processes what the walk found (the restoring modes below) is still a function, since
/// what it does after the walk is the mode itself. Why it matters: a body per operation of
/// every service that wraps one is what the test binary linking every service cannot afford,
/// which is the same reason this wrapper is ONE type rather than one per operation.
enum Collect {
    /// The walk, reached through the crate's one non-generic entry to it
    /// ([`crate::validation::violations_read`]) with no per-operation body between.
    Walk {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        echoes: crate::validation::Echoes,
    },
    /// A mode that reads the same walk and then restores the value half of each clause.
    Restoring(fn(&dyn smithy_server_runtime::ServerHttpProtocol, &RtRequest) -> Vec<Violation>),
    /// The mode that restores ONLY the value half the framework ELIDED, held as the three
    /// values it needs rather than as a function compiled once per operation
    /// ([`QuotedRefusals::restoring_elided_values_quoting_up_to`]).
    ///
    /// Why this one is held as values while the modes above travel as function pointers: a
    /// service that wraps EVERY operation pays one copy of whatever body it names per
    /// operation, which is what the test binary linking every service cannot afford — the same
    /// reason [`Collect`] holds the plain walk as values.
    RestoringElidedValues {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
        /// The largest single value one clause quotes, the ceiling the SERVICE states.
        max_echo: usize,
    },
    /// The mode that answers ONLY the refusal whose clause this wrapper really RESTORED, and
    /// hands every other refused request to the operation behind it
    /// ([`QuotedRefusals::over_restoring_only_elided_values`]).
    ///
    /// Held as the two values the walk needs, for the reason [`Self::RestoringElidedValues`]
    /// states.
    RestoredElidedValuesOnly {
        read: crate::validation::ReadInput,
        schema: &'static aws_smithy_schema::Schema,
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
        /// The largest single value one clause quotes, the ceiling the SERVICE states.
        max_echo: usize,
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
            Self::Restoring(collect) => collect(protocol, req),
            Self::RestoringElidedValues {
                read,
                schema,
                max_echo,
            } => crate::validation::refusing_violations_with_echoes_read_quoting_up_to(
                *read, schema, protocol, req, *max_echo,
            )
            .into_iter()
            .map(|(violation, echo)| {
                crate::validation_message::quoting_the_whole_submitted_value(violation, &echo)
            })
            .collect(),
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
            // The mode that STATES its own refusal is read through
            // [`Self::stated_violations`], which hands back the collections its clauses need
            // beside these violations; asked for the violations alone it answers the same
            // ones, restored by the same two shared rules.
            Self::GroupingElements {
                read,
                schema,
                max_echo,
                state: _,
            } => restored_values_and_collections(Self::grouping_walk(
                *read, schema, protocol, req, *max_echo,
            ).0),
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
        max_echo: usize,
    ) -> (
        Vec<(Violation, crate::validation::SubmittedEcho)>,
        std::collections::HashMap<String, String>,
    ) {
        crate::validation::violations_echoed_with_collections(
            read,
            schema,
            protocol,
            req,
            crate::validation::Echoes::MappedRenderingsQuotingUpTo(max_echo),
        )
    }
}

impl QuotedRefusals {
    /// Wrap one operation, already constructed from the shared engine.
    pub fn new<O: Operation + ErasedOperation + 'static>(operation: O) -> Self {
        Self {
            operation: Box::new(operation),
            collect: Collect::Walk {
                read: crate::validation::read_of::<O>(),
                schema: <O as Operation>::INPUT_SCHEMA,
                echoes: crate::validation::Echoes::Submitted,
            },
        }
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
        Self {
            operation: Box::new(operation),
            collect: Collect::Walk {
                read: crate::validation::read_of::<O>(),
                schema: <O as Operation>::INPUT_SCHEMA,
                echoes: crate::validation::Echoes::SubmittedUpTo(MAX_ECHO),
            },
        }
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
        Self {
            operation: Box::new(operation),
            collect: Collect::Restoring(restoring_elided_values::<O>),
        }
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
        Self {
            operation: Box::new(operation),
            collect: Collect::RestoringElidedValues {
                read: crate::validation::read_of::<O>(),
                schema: <O as Operation>::INPUT_SCHEMA,
                max_echo: MAX_ECHO,
            },
        }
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
        Self {
            operation,
            collect: Collect::Walk {
                read: crate::validation::read_of::<S>(),
                schema: <S as Operation>::INPUT_SCHEMA,
                echoes: crate::validation::Echoes::Submitted,
            },
        }
    }

    /// [`Self::over`] for a service that restores only the clause the framework elided
    /// ([`Self::restoring_elided_values`]).
    pub fn over_restoring_elided_values<S: Operation>(
        operation: Box<dyn ErasedOperation>,
    ) -> Self {
        Self {
            operation,
            collect: Collect::Restoring(restoring_elided_values::<S>),
        }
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
        Self {
            operation,
            collect: Collect::Restoring(restoring_elided_values_and_collections::<S>),
        }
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
        Self {
            operation,
            collect: Collect::Restoring(
                restoring_elided_values_and_collections_quoting_up_to::<S, MAX_ECHO>,
            ),
        }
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
        Self {
            operation,
            collect: Collect::Restoring(
                restoring_elided_values_and_declared_collections_rendering_up_to::<
                    S,
                    MAX_POSITIONS,
                    MAX_RENDER,
                >,
            ),
        }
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
        Self {
            operation,
            collect: Collect::RestoredElidedValuesOnly {
                read: crate::validation::read_of::<S>(),
                schema: <S as Operation>::INPUT_SCHEMA,
            },
        }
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
        Self {
            operation,
            collect: Collect::Restoring(restoring_elided_values_keeping_withheld::<S>),
        }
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
        Self {
            operation,
            collect: Collect::Restoring(
                restoring_elided_values_keeping_withheld_quoting_up_to::<S, MAX_ECHO>,
            ),
        }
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
        Self {
            operation,
            collect: Collect::GroupingElements {
                read: crate::validation::read_of::<S>(),
                schema: <S as Operation>::INPUT_SCHEMA,
                max_echo: MAX_ECHO,
                state,
            },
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
            max_echo,
            state,
        } = &self.collect
        {
            let (refusing, collections) =
                Collect::grouping_walk(*read, schema, definition.protocol(), req, *max_echo);
            if refusing.is_empty() {
                return None;
            }
            let violations = restored_values_and_collections(refusing);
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

/// The violations that refuse one request against `O`'s input schema, with the value half of
/// a clause restored ONLY where the framework's own walk elided it
/// ([`QuotedRefusals::restoring_elided_values`]).
///
/// The same collecting walk every other mode runs, read through the echo it pairs each
/// violation with ([`crate::validation::refusing_violations_with_echoes`]) rather than through
/// the restoring walk, so a clause the framework wrote from something that is not an elided
/// value keeps the framework's own text.
fn restoring_elided_values<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    crate::validation::refusing_violations_with_echoes::<O>(protocol, req)
        .into_iter()
        .map(|(violation, echo)| {
            crate::validation_message::quoting_the_whole_submitted_value(violation, &echo)
        })
        .collect()
}

/// [`restoring_elided_values`], with the value half of a clause about a COLLECTION member
/// restored to the collection the request carried
/// ([`QuotedRefusals::over_restoring_elided_values_and_collections`]).
///
/// The same single collecting walk, read through the echo it pairs each violation with, and
/// the two shared restoring rules applied in turn: a clause whose stored text is the
/// framework's elision of a value is restored from the echo, and a clause whose stored text
/// is the framework's size summary of a collection is restored to that collection's own
/// rendering. A clause that is neither keeps the framework's own text.
fn restoring_elided_values_and_collections<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    restored_values_and_collections(crate::validation::refusing_violations_with_echoes::<O>(
        protocol, req,
    ))
}

/// [`restoring_elided_values_and_collections`], quoting one LEAF value up to the ceiling the
/// SERVICE stated
/// ([`QuotedRefusals::over_restoring_elided_values_and_collections_quoting_up_to`]).
///
/// A function rather than a closure because a restoring mode travels as a plain function
/// pointer ([`Collect`]), so the ceiling travels as a const generic argument of it. The
/// restoring step is the shared one, so a service that raises the ceiling words its clauses
/// exactly as one that does not.
fn restoring_elided_values_and_collections_quoting_up_to<O: Operation, const MAX_ECHO: usize>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    restored_values_and_collections(
        crate::validation::refusing_violations_with_echoes_quoting_up_to::<O>(
            protocol, req, MAX_ECHO,
        ),
    )
}

/// [`restoring_elided_values_and_collections`], with a STRUCTURE element rendered over the
/// members its shape declares and both of the walk's own ceilings stated by the SERVICE
/// ([`QuotedRefusals::over_restoring_elided_values_and_declared_collections_rendering_up_to`]).
///
/// A function rather than a closure because a restoring mode travels as a plain function
/// pointer ([`Collect`]), so the two ceilings travel as const generic arguments of it. The
/// restoring step is the shared one, so a service that states its own ceilings words its
/// clauses exactly as one that does not.
fn restoring_elided_values_and_declared_collections_rendering_up_to<
    O: Operation,
    const MAX_POSITIONS: usize,
    const MAX_RENDER: usize,
>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    restored_values_and_collections(
        crate::validation::refusing_violations_with_declared_echoes_rendering_up_to::<O>(
            protocol,
            req,
            MAX_POSITIONS,
            MAX_RENDER,
        ),
    )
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

/// [`restoring_elided_values`], leaving a violation whose value the validating walk WITHHELD
/// exactly as that walk recorded it
/// ([`QuotedRefusals::over_restoring_elided_values_keeping_withheld`]).
///
/// The same collecting walk and the same restoring step, asked of one violation fewer: a
/// clause whose value the walk dropped states the member and the requirement alone, so the
/// echo collected beside it is not read at all.
fn restoring_elided_values_keeping_withheld<O: Operation>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    crate::validation::refusing_violations_with_echoes::<O>(protocol, req)
        .into_iter()
        .map(|(violation, echo)| restored_keeping_withheld(violation, &echo))
        .collect()
}

/// [`restoring_elided_values_keeping_withheld`], quoting one LEAF value up to the ceiling the
/// SERVICE stated
/// ([`QuotedRefusals::over_restoring_elided_values_keeping_withheld_quoting_up_to`]).
///
/// A function rather than a closure because a restoring mode travels as a plain function
/// pointer ([`Collect`]), so the ceiling travels as a const generic argument of it. The
/// restoring step is the shared one, so a service that raises the ceiling words its clauses
/// exactly as one that does not.
fn restoring_elided_values_keeping_withheld_quoting_up_to<O: Operation, const MAX_ECHO: usize>(
    protocol: &dyn smithy_server_runtime::ServerHttpProtocol,
    req: &RtRequest,
) -> Vec<Violation> {
    crate::validation::refusing_violations_with_echoes_quoting_up_to::<O>(protocol, req, MAX_ECHO)
        .into_iter()
        .map(|(violation, echo)| restored_keeping_withheld(violation, &echo))
        .collect()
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
                return response;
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
