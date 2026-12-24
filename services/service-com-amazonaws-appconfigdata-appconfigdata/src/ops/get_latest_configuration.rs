// SPDX-License-Identifier: CC0-1.0

//! @op GetLatestConfiguration
//!
//! Implemented: resolves the configuration token to its persisted session,
//! then reads the AppConfig control plane for the configuration deployed into
//! the session's (application, environment, configuration profile) triple and returns
//! the content only when that configuration differs from the one the session was last
//! served — compared as a whole, content included, since the version naming a
//! configuration identifies its bytes only while the store holding that version keeps them
//! ([`crate::state::Session::already_holds`]). Re-reading that store is how a poll picks up
//! a NEWER configuration, not how the
//! session is re-authorised — resolving the triple is what STARTING a session does — so a
//! triple that store no longer resolves (a level of the hierarchy that has been deleted,
//! or a profile with nothing in force in that environment) does not refuse the poll that
//! follows the edit, however long the client waited between polls: that poll is served from
//! the resolution the session carries
//! ([`crate::state::Session::binding_in_force`]), which is the configuration the client
//! already has, so the answer is the modelled no-change one. That first withdrawn poll is what makes
//! the refusal due, one [`crate::state::WITHDRAWAL_SPAN`] later — a transition the CLOCK
//! makes, so it falls due whether or not anybody polls again — and from then on the poll is
//! refused with the modelled
//! `ResourceNotFoundException` for the resource that is gone — at once for a session that
//! was bound to no configuration at all, which has nothing to serve either way. That
//! deadline belongs to the poll CHAIN and not to one of its tokens — it is recorded on, and
//! cleared from, every token entry the chain has minted
//! ([`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::withdraw_chain`]) — so the
//! token the client is holding when the triple goes carries the deadline the chain already
//! owes, however far the rotation had been walked. Recorded or cleared is decided by the
//! LATEST resolution of the triple, this poll's own reading of the control plane being
//! weighed against the one the chain's deadline was written from
//! ([`crate::state::Session::withdrawal_resolved_at`]), so polls of one chain in flight at
//! once converge on the refusal exactly like polls that follow one another. The successor a
//! response hands back is the
//! token the next poll SHOULD present
//! — that is what makes each answer the state of the session as of the poll that asked — but
//! answering a poll does not use a token up: the model states ONE thing that stops a token
//! resolving, its own lifetime running out
//! ([`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`]), so a token
//! presented again inside that lifetime is served again, identically, from the entry it
//! names. That is also what the floor `RequiredMinimumPollIntervalInSeconds` sets binds:
//! the token PRESENTED, refused until the interval has passed since the poll that minted it
//! ([`crate::state::Session::minted_by_poll_at`]), so a client following the rotation it is
//! handed is held to the cadence it negotiated however deep the chain has been walked. Every
//! answer — the content, the content
//! type, the version label, the rotated token and the poll interval — is read out of
//! persisted state: the session out of this service's own store, the configuration out
//! of AppConfig's.
//!
//! Whether the CALLER may poll at all is decided first — ahead of this handler's own
//! reading of the request's input — against its own identity-based IAM policies
//! ([`crate::state::identity_authorization`]), as AWS decides it: a caller granted none of
//! this service's actions is refused `AccessDeniedException` whatever value it supplied for
//! the token, rather than told anything about its request, about the session, or about the
//! configuration behind the token.
//!
//! Past that gate, the value the request supplied is read as INPUT before it is read as a
//! token: the member's own modelled `@pattern` is a rule about the request, so a value that
//! expression does not admit is refused as the constraint violation it is — the standard
//! validation clause naming the member, the value and the expression
//! ([`pattern_violation`]) — ahead of every lookup against session state, and the verdict
//! path ([`bad_configuration_token`]) therefore only ever answers for a value that could be
//! a token at all.
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `GetLatestConfiguration::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `GetLatestConfiguration`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-appconfigdata-appconfigdata/smithy-model/com-amazonaws-appconfigdata-appconfigdata.json")
//! ```
//!
//! Retrieves the latest deployed configuration. This API may return empty configuration
//! data if the client already has the latest version. For more information about this API
//! action and to view example CLI commands that show how to use it with the
//! StartConfigurationSession API action, see Retrieving the configuration in the AppConfig
//! User Guide. Note the following important information. Each configuration token is only
//! valid for one call to GetLatestConfiguration. The GetLatestConfiguration response
//! includes a NextPollConfigurationToken that should always replace the token used for the
//! just-completed call in preparation for the next one. GetLatestConfiguration is a priced
//! call. For more information, see Pricing.
//!
//! ## Input
//!
//! * `ConfigurationToken` (Token, pattern ^\S{1,8192}$) **required** — Token describing the
//!   current state of the configuration session. To obtain a token, first call the
//!   StartConfigurationSession API. Note that every call to GetLatestConfiguration will
//!   return a new ConfigurationToken (NextPollConfigurationToken in the response) and must be
//!   provided to subsequent GetLatestConfiguration API calls. This token should only be used
//!   once. To support long poll use cases, the token is valid for up to 24 hours. If a
//!   GetLatestConfiguration call uses an expired token, the system returns
//!   BadRequestException.
//!
//! ## Output
//!
//! * `Configuration` (SensitiveBlob) — The data of the configuration. This may be empty if
//!   the client already has the latest version of configuration.
//! * `ContentType` (String) — A standard MIME type describing the format of the configuration
//!   content.
//! * `NextPollConfigurationToken` (Token, pattern ^\S{1,8192}$) — The latest token describing
//!   the current state of the configuration session. This must be provided to the next call
//!   to GetLatestConfiguration. This token should only be used once. To support long poll use
//!   cases, the token is valid for up to 24 hours. If a GetLatestConfiguration call uses an
//!   expired token, the system returns BadRequestException.
//! * `NextPollIntervalInSeconds` (Integer, default 0) **required** — The amount of time the
//!   client should wait before polling for configuration updates again. Use
//!   RequiredMinimumPollIntervalInSeconds to set the desired poll interval.
//! * `VersionLabel` (String) — The user-defined label for the AppConfig hosted configuration
//!   version. This attribute doesn't apply if the configuration is not from an AppConfig
//!   hosted configuration version. If the client already has the latest version of the
//!   configuration data, this value is empty.
//!
//! ## Errors
//!
//! * `BadRequestException` (HTTP 400) — The input fails to satisfy the constraints specified
//!   by the service.
//! * `InternalServerException` (HTTP 500) — There was an internal failure in the service.
//! * `ResourceNotFoundException` (HTTP 404) — The requested resource could not be found.
//! * `ThrottlingException` (HTTP 429) — The request was denied due to request throttling.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `GetLatestConfigurationError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-appconfigdata-appconfigdata.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `GetLatestConfigurationError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
#[smithy_macros::operation_error("com.amazonaws.appconfigdata#GetLatestConfiguration")]
#[derive(Debug)]
pub enum GetLatestConfigurationErrorModeled {
    BadRequestException(BadRequestException),
    InternalServerException(InternalServerException),
    ResourceNotFoundException(ResourceNotFoundException),
    ThrottlingException(ThrottlingException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::get_latest_configuration::GetLatestConfigurationError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type GetLatestConfigurationError = crate::scaffolded::Scaffolded<GetLatestConfigurationErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<GetLatestConfigurationErrorModeled> for GetLatestConfigurationError {
    fn from(modeled: GetLatestConfigurationErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `GetLatestConfiguration` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct GetLatestConfiguration<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> GetLatestConfiguration<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

/// The Smithy input MEMBER a token arrives in, used as the key of the
/// `BadRequestException`'s `InvalidParameters` map so a client is told WHICH request
/// parameter it got wrong. The map is keyed by the member's modelled name
/// (`GetLatestConfigurationRequest$ConfigurationToken`), not by the
/// `@httpQuery(configuration_token)` name it travels under.
const CONFIGURATION_TOKEN_MEMBER: &str = "ConfigurationToken";

/// What AppConfigData says when a request supplies no usable `ConfigurationToken`.
///
/// The service's OWN fixed text for that member rather than the standard validation
/// envelope: the member is bound to the query string
/// (`@httpQuery(configuration_token)`), so there is no body member for a caller to
/// correct, and the sentence names the operation that mints a token instead. It carries
/// nothing from the request.
///
/// Read by [`crate::service`] too, for the request that omits the parameter altogether —
/// which never reaches this handler, because the member is `@required` — so both ways of
/// supplying no token are answered in one wording, and (since that check takes the same
/// identity-authorization gate first) in one class.
pub(crate) const CONFIGURATION_TOKEN_REQUIRED_MESSAGE: &str = "ConfigurationToken must be provided. \
     Use the StartConfigurationSession API to obtain an InitialConfigurationToken";

/// The modelled `InvalidParameterProblem` values, as `INVALID_PARAMETER_PROBLEM_VALUES`
/// in `crate::ops::types` lists them, paired with the terse sentence AppConfigData
/// states each one with.
///
/// The sentences are the service's OWN fixed text, not prose of the emulator's, and
/// carry nothing from the request: WHICH problem applies is what a client branches on,
/// and it travels in `Details.InvalidParameters[…].Problem` rather than in the
/// sentence. The token itself is never echoed — it is the client's credential for the
/// session.
const TOKEN_PROBLEM_MESSAGES: &[(&str, &str)] = &[
    ("Corrupted", "Token not valid"),
    ("Expired", "Token expired"),
    ("PollIntervalNotSatisfied", "Request too early"),
];

/// Refuse the call with the modelled `BadRequestException` (HTTP 400), naming the
/// token parameter and `problem` — one of `InvalidParameterProblem`'s modelled
/// values (`Corrupted`, `Expired`, `PollIntervalNotSatisfied`), see
/// [`INVALID_PARAMETER_PROBLEM_VALUES`] and [`TOKEN_PROBLEM_MESSAGES`].
fn bad_configuration_token(problem: &str) -> GetLatestConfigurationError {
    debug_assert!(
        INVALID_PARAMETER_PROBLEM_VALUES.contains(&problem),
        "problem must be a modelled InvalidParameterProblem value"
    );
    // An attribution record for the refusal. The token value itself is never
    // recorded: it is the client's credential for the session.
    tracing::debug!(
        operation = "GetLatestConfiguration",
        outcome = "BadRequestException",
        problem,
        "refused a configuration token"
    );
    let message = TOKEN_PROBLEM_MESSAGES
        .iter()
        .find(|(modelled, _)| *modelled == problem)
        .map(|(_, message)| (*message).to_string())
        .unwrap_or_else(|| INPUT_FAILS_CONSTRAINTS_MESSAGE.to_string());
    let invalid_parameters = std::collections::HashMap::from([(
        CONFIGURATION_TOKEN_MEMBER.to_string(),
        InvalidParameterDetail {
            problem: Some(problem.to_string()),
        },
    )]);
    GetLatestConfigurationErrorModeled::BadRequestException(BadRequestException {
        message: Some(message),
        reason: Some(REASON_INVALID_PARAMETERS.to_string()),
        details: Some(BadRequestDetails::InvalidParameters(invalid_parameters)),
    })
    .into()
}

/// The modelled `@pattern` the `ConfigurationToken` input member carries, read off this
/// operation's own input schema rather than written out here — so the requirement this
/// handler holds a value to, and the expression its refusal quotes, are both the model's own
/// text (`smithy_query(query="shape", shape="Token")` states it as `^\S{1,8192}$`).
///
/// `None` for a member the model declares no expression for, which leaves nothing to enforce.
fn configuration_token_pattern() -> Option<&'static str> {
    let member = super::types::GET_LATEST_CONFIGURATION_INPUT_SCHEMA
        .members()
        .iter()
        .find(|member| member.member_name() == Some(CONFIGURATION_TOKEN_MEMBER))?;
    let declared = member
        .traits()?
        .get(&::aws_smithy_schema_server::constraints::PatternTrait::TRAIT_ID)?;
    Some(
        declared
            .as_any()
            .downcast_ref::<::aws_smithy_schema_server::constraints::PatternTrait>()?
            .regex,
    )
}

/// Refuse the call when the value the request supplied for `ConfigurationToken` is one the
/// member's modelled `@pattern` does not admit, and `None` when it is a value that expression
/// accepts.
///
/// A `@pattern` is a rule about the REQUEST: a value the expression does not admit is input
/// that fails the service's constraints — the modelled `BadRequestException` (HTTP 400) —
/// rather than a token that resolves to nothing, so it is decided here, ahead of every lookup
/// against session state, and the verdict path below only ever answers for a value that could
/// be a token at all.
///
/// The sentence is the standard constraint-violation one, built from the framework's own
/// clause and envelope (`aws_smithy_schema_server::constraints`) rather than spelled here, so
/// a violation this handler finds reads exactly like one the validating walk finds: the
/// member named as the wire spells it, the value the request carried, and the requirement it
/// broke. Two parts come from the shared renderings every service states a clause with: the
/// expression quoted is the one the service PUBLISHES rather than the anchored wrapping the
/// model writes around it (`service_common::validation::unanchored`), and the value is echoed
/// to the one ceiling a clause of this tree quotes a value under
/// (`service_common::validation::quoted_echo`). `Reason` and `Details` are left out for the
/// reason `crate::service` leaves them out of every refusal the input schema decides.
///
/// The value is held to the expression by the engines every `@pattern` of this tree is applied
/// by (`service_common::unapplied_patterns`): this member's repetition is wider than the
/// program ceiling the framework's boundary validator compiles under, so that walk declares
/// the expression and passes over every value — which is why the member's own requirement is
/// applied here instead.
fn pattern_violation(token: &str) -> Option<GetLatestConfigurationError> {
    use ::aws_smithy_schema_server::constraints::{envelope, path, Violation, ViolationKind};

    let pattern = configuration_token_pattern()?;
    if ::service_common::unapplied_patterns::modelled_pattern_admits_wide_repetition(
        pattern, token,
    ) {
        return None;
    }
    // An attribution record for the refusal: WHICH member the request got wrong. The value
    // itself is not recorded — a caller's token is its credential for a session — even though
    // the clause AWS states quotes it back to the caller that sent it.
    tracing::debug!(
        operation = "GetLatestConfiguration",
        outcome = "BadRequestException",
        member = CONFIGURATION_TOKEN_MEMBER,
        "refused a configuration token the member's modelled pattern does not admit"
    );
    let violations = [Violation {
        path: path::member(CONFIGURATION_TOKEN_MEMBER),
        kind: ViolationKind::Pattern(::service_common::validation::unanchored(pattern)),
        value: Some(::service_common::validation::quoted_echo(token).into_owned()),
        sensitive: false,
    }];
    Some(
        GetLatestConfigurationErrorModeled::BadRequestException(BadRequestException {
            // `envelope` answers `None` only for an empty set of violations, which this is not.
            message: Some(envelope(&violations).unwrap_or_else(|| violations[0].message())),
            reason: None,
            details: None,
        })
        .into(),
    )
}

/// Refuse the call because the request supplied no usable value for the one `@required`
/// input member — the modelled `BadRequestException` (HTTP 400), with
/// [`CONFIGURATION_TOKEN_REQUIRED_MESSAGE`] and NO `Reason` or `Details`.
///
/// This is a refusal of the REQUEST, not a verdict about a token: the modelled
/// `InvalidParameterProblem` values (`Corrupted`, `Expired`,
/// `PollIntervalNotSatisfied`) each describe a token the caller presented, and a caller
/// that presented none has nothing for them to describe — so attaching one would tell a
/// client to restart a configuration session when what it has to fix is its own request.
fn configuration_token_required() -> GetLatestConfigurationError {
    tracing::debug!(
        operation = "GetLatestConfiguration",
        outcome = "BadRequestException",
        "refused a request that supplied no configuration token"
    );
    GetLatestConfigurationErrorModeled::BadRequestException(BadRequestException {
        message: Some(CONFIGURATION_TOKEN_REQUIRED_MESSAGE.to_string()),
        reason: None,
        details: None,
    })
    .into()
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for GetLatestConfiguration<Eng>
{
    type Input = GetLatestConfigurationInput;
    type Output = GetLatestConfigurationOutput;
    type Error = GetLatestConfigurationError;

    const NAME: &'static str = "GetLatestConfiguration";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_LATEST_CONFIGURATION_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::GET_LATEST_CONFIGURATION_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(session_store_unavailable());
        };

        // This poll takes several decisions against the clock, and it takes them one at a
        // time: it reads two stores and takes their guards one after another, releasing
        // each before the next is taken. So there is no single instant "the poll" happens
        // at, and this handler reads none: EVERY decision below reads the clock where that
        // decision is TAKEN — under the guard it is taken under, where it is taken under
        // one — and never carries an instant read before a guard this handler has since
        // released. What a token is worth is its own lifetime against the clock, and which
        // configuration is in force is what the control plane holds at the instant it is
        // asked; the clock does not stop while another store is being read, so asking
        // about an instant the clock has already moved past asks a question no caller
        // presented, and two decisions of one call could then contradict each other about
        // the same token.
        let token = input.configuration_token;
        // The Region this poll was signed for, which is the endpoint a configuration
        // profile's EXTERNAL source is resolved through: read the one way this pair of
        // services reads it, out of the signed credential scope.
        let region =
            ::service_com_amazonaws_appconfig_amazonappconfig::state::request_region(ctx.parts());

        // STEP 0 — whether the CALLER may poll at all, decided against its own
        // identity-based IAM policies before any verdict about the token's state AND
        // before this handler reads the request's own input at all: AWS decides
        // authorization at the IAM layer, ahead of the service's own reading of the
        // request ([`crate::state::identity_authorization`]), so this is the FIRST thing
        // this handler does — exactly as the sibling handler takes it
        // (`crate::ops::start_configuration_session`). A caller granted none of this
        // service's actions is therefore answered the same way whatever it put in the
        // parameter, and the refusal tells it nothing about its request.
        //
        // A poll's own input names only the token, so the configuration the action is
        // judged against is the one the session that token RESOLVES to is over — the
        // identifiers it was started with — and a token resolving to no session at all
        // addresses no configuration this service can name, so the decision is taken on
        // the action alone, against every resource: a grant scoped to the very
        // configuration being polled permits such a poll exactly as a grant on every
        // resource does (`crate::state::identity_authorization::refusal`). The identifiers
        // are read out and the guard released before anything else is asked, so no other
        // store is read with this one held.
        //
        // WHAT the token resolves to is asked of the store, which is the one place that
        // verdict is decided
        // (`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`), and
        // never of the raw map: a token that can no longer be used resolves to no session,
        // whether or not the entry it was minted against is still held, so the resource
        // this decision is taken against — and with it the answer the caller is given — is
        // a property of the TOKEN and cannot flip with housekeeping some other caller's
        // traffic performed in between.
        let addressed = {
            let store = state.lock();
            // Read under the guard this decision is taken under, as every decision of this
            // handler is (see the top of it).
            let addressed_at = std::time::SystemTime::now();
            match store.lookup_token(&token, addressed_at) {
                crate::state::TokenLookup::Usable(session) => {
                    Some(crate::state::identity_authorization::configuration_addressed(
                        ctx.parts(),
                        &session.application_identifier,
                        &session.environment_identifier,
                        &session.configuration_profile_identifier,
                    ))
                }
                crate::state::TokenLookup::Expired | crate::state::TokenLookup::Unrecognised => {
                    None
                }
            }
        };
        if let Some(denial) = crate::state::identity_authorization::refusal(
            &*self.engine,
            ctx,
            <Self as smithy_server_runtime::Operation>::NAME,
            addressed
                .as_deref()
                .unwrap_or(crate::state::identity_authorization::ANY_RESOURCE),
        ) {
            tracing::debug!(
                operation = "GetLatestConfiguration",
                outcome = "AccessDeniedException",
                "refused a poll the caller's identity policies do not allow"
            );
            return Err(crate::scaffolded::Scaffolded::access_denied(denial));
        }

        // STEP 0b — past the gate, a request that supplies no usable value for the token
        // member supplied no token, and is refused as the validation failure it is BEFORE
        // any lookup: the verdict path below answers for a token the caller actually
        // presented. A blank value cannot be one — the member targets `Token`, whose
        // modelled pattern is `^\S{1,8192}$` (smithy_query query="shape" shape="Token"),
        // which no run of whitespace satisfies.
        if token.trim().is_empty() {
            return Err(configuration_token_required());
        }

        // STEP 0c — the value the request DID supply is held to that member's own modelled
        // `@pattern` before anything is resolved against state: an expression on an input
        // member is a rule about the REQUEST, so a value it does not admit is refused as the
        // constraint violation it is rather than looked up and missed. See
        // [`pattern_violation`], which is also where the sentence such a refusal states comes
        // from.
        if let Some(refusal) = pattern_violation(&token) {
            return Err(refusal);
        }

        // STEP 1 — resolve the token and check it may be used, under this service's
        // own lock, which is RELEASED before the control plane is read: the two stores
        // are taken one at a time, never nested. The session this hands back carries the
        // records its own mint resolved, which is what STEP 2 reads the control plane for.
        let session = {
            let state = state.lock();
            // The instant this verdict is taken at, read under the guard that takes it.
            // The guard STEP 0 took has been RELEASED in between and the identity gate ran
            // with no guard of this store held — a window of real duration, during which
            // the token's own lifetime may have run out and any other caller's mint may
            // have swept the entry it resolved to. An entry is only ever swept by a caller
            // whose OWN reading of the clock had already passed that entry's expiry, and
            // that reading precedes this one, so a token swept inside the window has run
            // out by this instant and earns the verdict its lifetime earns it — which an
            // instant read before the release could not see, since by it the token was
            // still live and the store no longer holds the entry that says so.
            let verdict_at = std::time::SystemTime::now();

            // What the token is worth is asked of the store, which is the one place that
            // verdict is decided
            // (`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`),
            // so this lookup and the one STEP 4 makes under the next guard cannot
            // disagree about the same token: the token is opaque, so a value the store
            // cannot recognise carries no session and cannot be understood
            // (`Corrupted`), and a token it DID mint whose own lifetime has run out earns
            // `Expired` — even once the entry it resolved to
            // has been reclaimed, because which problem a refusal names is a property of
            // the token and not of what the store still happens to hold.
            let session = match state.lookup_token(&token, verdict_at) {
                crate::state::TokenLookup::Usable(session) => session.clone(),
                crate::state::TokenLookup::Expired => {
                    return Err(bad_configuration_token("Expired"))
                }
                crate::state::TokenLookup::Unrecognised => {
                    return Err(bad_configuration_token("Corrupted"))
                }
            };

            // Honour the floor the session asked for: a session may not be polled more
            // frequently than the interval it negotiated, and the refusal serves nothing
            // and rotates nothing, so the same token answers once the interval has passed.
            //
            // The floor bounds the RATE a session is polled at, and it is measured from the
            // poll that minted the token presented
            // (`crate::state::Session::minted_by_poll_at`, written on the successor this
            // handler stores below). Each poll's answer names the successor to present
            // next, so a client following that rotation presents a token minted by its own
            // last poll and waits out the interval before every poll after the first. The
            // token a session was
            // STARTED with carries no such instant because the session has not polled yet,
            // so its first poll waits for nothing.
            //
            // ONE value feeds both the floor enforced here and the interval reported
            // below, so the response never advertises a cadence other than the one
            // enforced. A non-positive stored value is no floor at all (the modelled
            // 15..86400 range refuses one at the boundary, before this handler runs).
            if let (Some(minimum), Some(minted_by_poll_at)) =
                (required_minimum(&session), session.minted_by_poll_at)
            {
                let minimum = std::time::Duration::from_secs(u64::from(minimum.unsigned_abs()));
                let since_minted = verdict_at
                    .duration_since(minted_by_poll_at)
                    .unwrap_or(std::time::Duration::ZERO);
                if since_minted < minimum {
                    return Err(bad_configuration_token("PollIntervalNotSatisfied"));
                }
            }
            session
        };

        // STEP 2 — the configuration this poll serves, resolved against the AppConfig
        // CONTROL PLANE as it stands NOW: a session is over a configuration that is
        // deployed, and that store is the only thing that says whether a NEWER version is
        // in force. Re-resolving is what picks that up; it is not what re-authorises the
        // session, which was resolved when it was STARTED. So a level of the hierarchy
        // that store no longer holds, or a profile with nothing in force in that
        // environment, does not refuse the poll that follows the edit, however long the
        // client waited: the poll is answered from the resolution the session carries
        // (`crate::state::Session::binding_in_force`) and is what makes the refusal DUE,
        // one `crate::state::WITHDRAWAL_SPAN` later. From that instant on — a transition
        // the clock makes, not one a poll has to come and trigger — the poll is refused
        // with the modelled `ResourceNotFoundException` for the resource that is gone. A
        // session bound to no configuration at all has nothing to serve either way and is
        // refused at once. A store that cannot be READ at all is the server error below,
        // not a resource that is missing.
        //
        // The records read are the ones the session's own mint resolved its identifiers to
        // (`crate::state::Session::resolved`), not whatever the control plane says carries
        // those names now, so renaming a record does not redirect or break a session
        // already polling it, and a record that is deleted — even one whose freed name
        // another record then claims — withdraws the session instead of handing it to the
        // claimant. The poll resolves no identifier and binds no name: a read must not
        // change what a later caller sees.
        //
        // The configuration is resolved FOR this session's own position in a rollout
        // (`crate::state::Session::rollout_bucket`, minted with the session and carried by
        // every token of its poll chain): a deployment still rolling out is in force for
        // the targets it has reached, so a session it has not reached keeps being served
        // the previous version until the rollout grows past it.
        //
        // WHERE the version's bytes come from is the configuration profile's own
        // `LocationUri`: the content the in-force deployment DELIVERED out of AppConfig's own
        // hosted store for a `hosted` profile, and the
        // named source's own store — a Systems Manager parameter, say — for a profile
        // pointing at one, which is read for the SOURCE version the deployment recorded
        // (`crate::state::served_configuration`). Either way the bytes come out of
        // persisted state, in the Region this poll was signed for.
        //
        // "As it stands NOW" is the clock as it stands where this resolution is TAKEN,
        // read here rather than carried from before the guard above was released: a
        // rollout grows and a withdrawal falls due as the clock moves, so the version in
        // force is the one in force at the instant the control plane is asked. This
        // handler holds no guard of the control plane's store — the call below takes and
        // releases it itself, as the one place that reads it — so the nearest point to
        // that read this instant can be read at is the statement before it, with no guard
        // taken or released in between.
        let resolved_at = std::time::SystemTime::now();
        let Some(deployed) = crate::state::served_configuration(
            &*self.engine,
            &session.resolved,
            &region,
            &session.application_identifier,
            &session.environment_identifier,
            &session.configuration_profile_identifier,
            session.rollout_bucket,
            resolved_at,
        ) else {
            return Err(control_plane_unavailable());
        };
        let resolution: Resolution = match deployed {
                // The control plane answered, so the session is re-bound to what it reports:
                // what a poll serves is the configuration in force at the instant of the
                // poll, read out of the store that holds it. A live answer that is the same
                // configuration in every part — its version, its content, its media type and
                // its label — as the one this session is already bound to IS that
                // configuration, so the existing copy is kept rather than a second copy of
                // the same bytes held for every token in the poll chain. An answer that
                // differs in ANY part replaces it, the live read never being discarded in
                // favour of what the session was bound to before: the version a deployment's
                // selector resolved to says WHICH version is in force and not what is in it,
                // since a store may replace the bytes behind one of its own version
                // identities in place.
                Ok(live) => Resolution::Live(match &session.bound_configuration {
                    Some(bound) if **bound == live => std::sync::Arc::clone(bound),
                    _ => std::sync::Arc::new(live),
                }),
                // The triple no longer resolves. Until the withdrawal that owes falls due,
                // this poll is served from the version the session is bound to — the one it
                // already has, so the answer is the modelled no-change one. The successor
                // carries the deadline this poll found, or the one it records now if it is
                // the first to find the triple withdrawn, so the chain converges on the
                // refusal rather than renewing itself.
                Err(unresolved) => match session.binding_in_force(resolved_at) {
                    Some(bound) => Resolution::FromBinding(std::sync::Arc::clone(bound)),
                    // The withdrawal has fallen due, or the session was bound to no
                    // configuration at all: there is nothing to serve, so the poll is
                    // refused, naming the resource that is gone. Nothing is rotated and
                    // nothing is recorded — a refused poll serves no successor token.
                    None => {
                        tracing::debug!(
                            operation = "GetLatestConfiguration",
                            outcome = "ResourceNotFoundException",
                            resource_type = unresolved.resource_type,
                            "refused a poll whose configuration the control plane no longer holds"
                        );
                        return Err(GetLatestConfigurationErrorModeled::ResourceNotFoundException(
                            ResourceNotFoundException {
                                message: Some(unresolved.message.clone()),
                                resource_type: Some(unresolved.resource_type.to_string()),
                                referenced_by: unresolved.referenced_by(),
                            },
                        )
                        .into());
                    }
                },
        };
        let deployed = resolution.configuration();

        // STEP 3 — content is returned ONLY when the configuration in force is not the one
        // this session has already been served. Both are read out of state, so "unchanged" is
        // a comparison, never an assumption — and the configuration is compared as a WHOLE,
        // its content included (`crate::state::Session::already_holds`), because the version
        // naming it identifies its content only while the store holding that version keeps
        // its bytes: a selector moved to another version of its source, and a source version
        // whose bytes are replaced in place, are each a change the client has not been served.
        let already_has_latest = session.already_holds(&deployed);

        // STEP 4 — rotate the token. The model's own doc for this operation says "the
        // GetLatestConfiguration response includes a NextPollConfigurationToken that
        // should always replace the token used for the just-completed call", so minting
        // the successor is what this call is defined to do. The successor carries the
        // version just served, so the next poll's comparison is against what the client
        // now holds.
        //
        // The token is re-checked under the lock the poll is recorded under: the control
        // plane was read with no guard held, so the entry could have reached its expiry —
        // and been reclaimed by any other caller that stored a session — in
        // between. It is
        // re-checked the SAME way, through the store's own verdict, so a token swept
        // inside that window is answered as the token it is rather than as a value this
        // service never minted
        // (`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::lookup_token`).
        //
        // That re-check — and every instant this rotation records — is asked of the clock
        // as it stands when the rotation is TAKEN, read under the guard the rotation is
        // recorded under, and not at the instant this handler read before it released the
        // store: what a token is worth is its own lifetime against the clock, so asking
        // about an instant the clock has already moved past asks a question no caller
        // presented. An entry is only ever swept by a caller whose OWN reading of the clock
        // had already passed that entry's expiry, and that reading precedes this one, so a
        // token swept inside the window has run out by this instant and is answered as the
        // expired token it is rather than as a value this service never minted. Reading the
        // clock under the guard is what makes the two inseparable: nothing can sweep between
        // the reading and the verdict it decides.
        //
        // What the rotation also hands the store is the instant this poll's own resolution of
        // the triple was taken, which is not a reading of the clock but the READING OF THE
        // CONTROL PLANE this poll is carrying: a chain's withdrawal is what the latest
        // resolution of its triple says it is, so that is what the store weighs this verdict
        // by below.
        let next_poll_configuration_token = {
            let mut state = state.lock();
            let rotation_at = std::time::SystemTime::now();
            match state.lookup_token(&token, rotation_at) {
                crate::state::TokenLookup::Usable(_) => {}
                crate::state::TokenLookup::Expired => {
                    return Err(bad_configuration_token("Expired"))
                }
                crate::state::TokenLookup::Unrecognised => {
                    return Err(bad_configuration_token("Corrupted"))
                }
            }
            // Record that the presented token answered a poll. It stays usable for the rest
            // of its own lifetime — presenting it again is answered again from the same
            // entry — and the successor minted below is the token the next poll of this
            // session should present.
            state.record_poll(&token, rotation_at);
            let mut next_session = session.clone();
            next_session.last_served = Some(std::sync::Arc::clone(&deployed));
            // The successor carries the configuration this poll served, so the next poll
            // of the chain shares this one copy of it for as long as the configuration in
            // force is equal to it in every part (`crate::state::Session::already_holds`).
            next_session.bound_configuration = Some(std::sync::Arc::clone(&deployed));
            // When the refusal this session owes falls due. A resolution that HELD clears
            // it: the control plane answers for the triple again, so nothing is withdrawn.
            // A poll served from the binding passes on the deadline the chain already
            // carries, and the first such poll is the one that sets it — so the withdrawal
            // falls due one span after the triple went, however often the chain is polled
            // in between. WHICH of the two it is is decided by the store itself, from the
            // entry the presented token resolves to and under the guard this rotation is
            // recorded under: the control plane above was read with no guard of this store
            // held, so a deadline read before that release may already have been recorded
            // by another poll of the same chain in flight, and minting from it would push
            // the refusal out by the length of every overlapping window
            // (`crate::state::ComAmazonawsAppconfigdataAppconfigdataState::withdraw_chain`).
            //
            // Which is why BOTH legs hand the store the instant this poll's resolution was
            // taken (`resolved_at`, read where the control plane was asked) and let it weigh
            // that reading against the one the chain's own state was decided from
            // (`crate::state::Session::withdrawal_resolved_at`): what the chain owes is what
            // the LATEST resolution of its triple says it owes, so a poll carrying the older
            // reading — in flight while another poll of the chain recorded a newer one —
            // neither records nor clears a deadline, and is answered with the one the chain
            // now holds. A resolution that held would otherwise write `None` over a
            // withdrawal recorded after it was taken, and the next poll of the chain would be
            // the "first" to find the triple withdrawn all over again, pushing the refusal
            // out by the length of every overlapping window.
            //
            // What was withdrawn is the TRIPLE, which every token of this poll chain
            // resolves to, so the deadline is recorded on — and cleared from — every entry
            // of the chain and not only the successor this poll mints: the deadline is owed
            // whichever token of the chain the client was holding when the triple went, and
            // the poll it makes with it has to carry the one the chain already owes.
            let withdrawal = match resolution {
                Resolution::Live(_) => state.restore_chain(&token, resolved_at),
                Resolution::FromBinding(_) => {
                    state.withdraw_chain(&token, resolved_at, rotation_at)
                }
            };
            next_session.withdrawal_due_at = withdrawal.due_at;
            next_session.withdrawal_resolved_at = withdrawal.resolved_at;
            // The successor this poll MINTS carries the instant of the poll that minted it,
            // so a client that polls with the successor it was handed is refused until the
            // interval `RequiredMinimumPollIntervalInSeconds` set has passed, which is what
            // bounds the rate a session following the rotation is polled at.
            next_session.minted_by_poll_at = Some(rotation_at);
            state.store_session(next_session, rotation_at)
        };

        // An access record for the poll: which configuration was read and whether
        // content was served. The token values are never recorded.
        tracing::debug!(
            operation = "GetLatestConfiguration",
            outcome = if already_has_latest {
                "unchanged"
            } else {
                "configuration served"
            },
            application = session.application_identifier.as_str(),
            environment = session.environment_identifier.as_str(),
            configuration_profile = session.configuration_profile_identifier.as_str(),
            version = deployed.version.as_str(),
            "served a configuration poll"
        );

        Ok(GetLatestConfigurationOutput {
            next_poll_configuration_token: Some(next_poll_configuration_token),
            // The interval the session asked for, else the service's default: never
            // the modelled `0` default, which would tell a client to poll in a loop.
            next_poll_interval_in_seconds: required_minimum(&session)
                .unwrap_or(crate::state::DEFAULT_POLL_INTERVAL_IN_SECONDS),
            // An empty payload when the client already has the latest version. The
            // version label is documented to be empty in that case ("If the client
            // already has the latest version of the configuration data, this value is
            // empty"); the content type is not — it describes the format of the
            // session's configuration, which is known either way — so it is always
            // reported.
            configuration: Some(if already_has_latest {
                Vec::new()
            } else {
                deployed.content.clone()
            }),
            content_type: Some(deployed.content_type.clone()),
            version_label: if already_has_latest {
                None
            } else {
                deployed.version_label.clone()
            },
        })
    }
}

/// Where the configuration a poll serves came from: the control plane answered for the
/// session's triple, or the triple no longer resolves and the withdrawal that owes has not
/// fallen due yet.
///
/// Which of the two it is decides one thing beyond the payload: a live resolution clears the
/// refusal the session owes, and one served from the binding records or carries the instant
/// it falls due, so a chain the control plane has withdrawn converges on its refusal.
enum Resolution {
    Live(std::sync::Arc<crate::state::ServedConfiguration>),
    FromBinding(std::sync::Arc<crate::state::ServedConfiguration>),
}

impl Resolution {
    /// The configuration this poll serves, however it was resolved.
    fn configuration(&self) -> std::sync::Arc<crate::state::ServedConfiguration> {
        match self {
            Self::Live(configuration) | Self::FromBinding(configuration) => {
                std::sync::Arc::clone(configuration)
            }
        }
    }
}

/// The poll floor this session asked for, when it asked for a usable one.
fn required_minimum(session: &crate::state::Session) -> Option<i32> {
    session
        .required_minimum_poll_interval_in_seconds
        .filter(|seconds| *seconds > 0)
}

/// This service's own session store could not be reached.
fn session_store_unavailable() -> GetLatestConfigurationError {
    GetLatestConfigurationErrorModeled::InternalServerException(InternalServerException {
        message: Some("the AppConfigData session store is unavailable in this emulator".to_string()),
    })
    .into()
}

/// The AppConfig control plane's store — which holds the configuration a poll serves —
/// could not be reached.
fn control_plane_unavailable() -> GetLatestConfigurationError {
    GetLatestConfigurationErrorModeled::InternalServerException(InternalServerException {
        message: Some(
            "the AppConfig control plane state is unavailable in this emulator".to_string(),
        ),
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the expression a constraint refusal of `ConfigurationToken` quotes, and the one
    /// its value is held to, is the member's own modelled `@pattern` — read off the
    /// operation's input schema, never written out in this handler.
    #[test]
    fn the_token_pattern_is_read_off_the_input_schema() {
        let declared = configuration_token_pattern();
        assert_eq!(
            declared,
            Some(r"^\S{1,8192}$"),
            "expected the modelled @pattern of the ConfigurationToken member \
             (smithy_query(query=\"shape\", shape=\"Token\")), got {declared:?}"
        );
    }

    /// RULE: a value the member's modelled `@pattern` does not admit is refused as the
    /// constraint violation it is, in the standard clause naming the member as the wire
    /// spells it, quoting the value the request carried and the expression the service
    /// publishes; a value the expression admits is not refused here at all.
    ///
    /// The rows differ along what the expression bounds: whether the value carries a
    /// character the class excludes, where in the value it carries it, and how long the value
    /// is — the recorded case (a token with a word appended after a space) being one row.
    #[test]
    fn a_value_outside_the_modelled_pattern_is_refused_as_a_constraint_violation() {
        /// A value of the shape this service mints a token as: hex, no whitespace.
        const MINTED: &str = "21596374c7806799728f6fa61048cdd2fbfd1f5822a8f713445aff38097b666e";

        let at_the_maximum = "a".repeat(8192);
        let past_the_maximum = "a".repeat(8193);
        let word_appended = format!("{MINTED} probe");
        let trailing_space = format!("{MINTED} ");
        // (case, the value the request supplied)
        let refused: [(&str, &str); 6] = [
            ("a word appended after a space", &word_appended),
            ("a space inside the value", "not a token"),
            ("a tab inside the value", "not\ta token"),
            ("a newline inside the value", "not\na token"),
            ("a trailing space", &trailing_space),
            (
                "one character past the repetition's maximum",
                &past_the_maximum,
            ),
        ];
        for (case, value) in refused {
            let refusal = pattern_violation(value);
            let error = match refusal {
                Some(crate::scaffolded::Scaffolded::Modeled(
                    GetLatestConfigurationErrorModeled::BadRequestException(error),
                )) => error,
                other => panic!(
                    "case {case:?}: expected the modelled BadRequestException, got {other:?}"
                ),
            };
            let expected = format!(
                "1 validation error detected: Value '{value}' at 'configurationToken' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: \
                 \\S{{1,8192}}"
            );
            assert_eq!(
                error.message.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the standard constraint clause, got {:?}",
                error.message
            );
            assert_eq!(
                error.reason, None,
                "case {case:?}: a value outside a modelled constraint is not a parameter the \
                 service could not use, so no Reason is reported, got {:?}",
                error.reason
            );
            assert!(
                error.details.is_none(),
                "case {case:?}: a constraint violation carries no verdict about a token, got \
                 {:?}",
                error.details
            );
        }

        // The other side of the rule: a value the expression admits is not refused here.
        let admitted: [(&str, &str); 3] = [
            ("a minted token", MINTED),
            ("a single character", "a"),
            ("the repetition's maximum", &at_the_maximum),
        ];
        for (case, value) in admitted {
            let refusal = pattern_violation(value);
            assert!(
                refusal.is_none(),
                "case {case:?}: a value of {} character(s) the expression admits must reach the \
                 token lookup, got {refusal:?}",
                value.chars().count()
            );
        }
    }
}
