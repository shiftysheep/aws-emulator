// SPDX-License-Identifier: CC0-1.0

//! What a requested memory strategy becomes before it is stored: the type and
//! members read off the `MemoryStrategyInput` union the request carried, the
//! namespace list the rule gives it, its validated record expiry, and the
//! `MemoryStrategy` every operation that reports one carries.
//!
//! One concern, kept beside the memory record rather than in it: a strategy list
//! is prepared the same way whether it creates a memory or is added to one, so
//! `CreateMemory` and `UpdateMemory` cannot word the same refusal — or default
//! the same namespace — two ways.

use std::time::SystemTime;

use crate::ops::types::{
    ConsolidationConfiguration, CustomConfigurationInput, CustomConsolidationConfiguration,
    CustomExtractionConfiguration, CustomReflectionConfiguration, EpisodicConsolidationOverride,
    EpisodicExtractionOverride, EpisodicReflectionConfiguration, EpisodicReflectionOverride,
    ExtractionConfiguration, InvocationConfiguration, MemoryRecordSchema,
    MemoryStrategy, MemoryStrategyInput, MessageBasedTrigger, RecordExpirySpecification,
    ReflectionConfiguration, SelfManagedConfiguration, SemanticConsolidationOverride,
    SemanticExtractionOverride, ServiceQuotaExceededException, StrategyConfiguration,
    SummaryConsolidationOverride, TimeBasedTrigger, TokenBasedTrigger, TriggerCondition,
    TriggerConditionInput, UserPreferenceConsolidationOverride, UserPreferenceExtractionOverride,
    ValidationException,
};

use super::{field_validation_failed, timestamp, MAX_STRATEGIES_PER_MEMORY};

/// The three namespace variables the service defines itself, which a caller may
/// therefore not define again: `NamespaceVariableKey`'s pattern
/// `^(?!memoryStrategyId$|actorId$|sessionId$)[a-z][a-z0-9]*$` forbids exactly
/// these names (`smithy_query shape=NamespaceVariableKey`), and a namespace
/// template resolves them without any `namespaceKeys` entry.
pub const SERVICE_NAMESPACE_VARIABLES: [&str; 3] = ["memoryStrategyId", "actorId", "sessionId"];

/// The `{variable}` names one namespace template references, in the order they
/// appear. An unclosed `{` references nothing.
pub fn namespace_variables(template: &str) -> impl Iterator<Item = &str> {
    template.split('{').skip(1).filter_map(|rest| {
        let (variable, _) = rest.split_once('}')?;
        Some(variable)
    })
}

/// The namespace variable that keys a memory record to ONE conversation:
/// `sessionId`, one of the three the service defines itself
/// ([`SERVICE_NAMESPACE_VARIABLES`]).
pub const SESSION_NAMESPACE_VARIABLE: &str = "sessionId";

/// Whether a strategy of `strategy_type` keeps records that belong to ONE
/// conversation rather than facts about the actor: a summary and an episode each
/// recount one session, while semantic facts, user preferences and the custom
/// strategy that overrides one of those are the actor's.
///
/// It is the same reading [`default_namespace_template`] scopes a strategy with and
/// [`namespace_is_session_scoped`] holds a caller's own template to, so the service
/// cannot default one scope and require another.
pub fn is_session_scoped_strategy(strategy_type: &str) -> bool {
    strategy_type == STRATEGY_TYPE_SUMMARIZATION || strategy_type == STRATEGY_TYPE_EPISODIC
}

/// `MemoryStrategyType`, one value per member of the `MemoryStrategyInput` union
/// a request carries. The enum's full value list is `SEMANTIC | SUMMARIZATION |
/// USER_PREFERENCE | CUSTOM | EPISODIC` (`smithy_query shape=MemoryStrategyType`).
pub const STRATEGY_TYPE_SEMANTIC: &str = "SEMANTIC";
pub const STRATEGY_TYPE_SUMMARIZATION: &str = "SUMMARIZATION";
pub const STRATEGY_TYPE_USER_PREFERENCE: &str = "USER_PREFERENCE";
pub const STRATEGY_TYPE_CUSTOM: &str = "CUSTOM";
pub const STRATEGY_TYPE_EPISODIC: &str = "EPISODIC";

/// `StrategyConfiguration.type` for a custom strategy, one value per member of
/// the `CustomConfigurationInput` union the request carries. The enum's full
/// value list is `SEMANTIC_OVERRIDE | SUMMARY_OVERRIDE | USER_PREFERENCE_OVERRIDE
/// | SELF_MANAGED | EPISODIC_OVERRIDE` (`smithy_query shape=OverrideType`).
pub const OVERRIDE_TYPE_SEMANTIC: &str = "SEMANTIC_OVERRIDE";
pub const OVERRIDE_TYPE_SUMMARY: &str = "SUMMARY_OVERRIDE";
pub const OVERRIDE_TYPE_USER_PREFERENCE: &str = "USER_PREFERENCE_OVERRIDE";
pub const OVERRIDE_TYPE_EPISODIC: &str = "EPISODIC_OVERRIDE";
pub const OVERRIDE_TYPE_SELF_MANAGED: &str = "SELF_MANAGED";

/// The `fieldList` member name a strategy's record-expiry specification is
/// reported under: the path to it through the request, so a caller sees which
/// member of the nested union failed.
pub const RECORD_EXPIRY_MEMBER: &str = "memoryStrategies.recordExpirySpecification.action";
pub const RECORD_EXPIRY_DAYS_MEMBER: &str =
    "memoryStrategies.recordExpirySpecification.recordExpiryDurationDays";

/// The shortest record expiry a strategy may be given: `RecordExpiryDurationDays`
/// is `range 31..`, which the model also states in prose ("The minimum is 31
/// days", `smithy_query shape=RecordExpirySpecification`). The constraint sits on
/// a member of a union nested in a list, which the framework's boundary walk does
/// not descend into, so the handler refuses it — and `MemoryStrategy` reports the
/// same shape, so a shorter duration could not be rendered back either.
pub const MIN_RECORD_EXPIRY_DURATION_DAYS: i32 = 31;

/// Why a requested strategy list is refused, in the two modelled shapes every
/// operation that takes one declares: each handler lifts this into its OWN
/// error enum, so the refusal is worded once however many operations share it.
#[derive(Debug)]
pub enum StrategyRefusal {
    Validation(ValidationException),
    QuotaExceeded(ServiceQuotaExceededException),
}

/// What one requested strategy asked for, read off whichever member of the
/// `MemoryStrategyInput` union the request carried: the type that member names,
/// and the members every one of them declares.
struct RequestedStrategy {
    strategy_type: &'static str,
    name: String,
    description: Option<String>,
    /// The legacy `namespaces` member ("Use namespaceTemplates instead").
    namespaces: Option<Vec<String>>,
    namespace_templates: Option<Vec<String>>,
    configuration: Option<StrategyConfiguration>,
    memory_record_schema: Option<MemoryRecordSchema>,
    record_expiry: Option<RecordExpirySpecification>,
}

/// The namespace template a strategy gets when the caller supplies neither
/// `namespaceTemplates` nor the legacy `namespaces`, which `MemoryStrategy`
/// reports as `@required` (exactly one entry) either way.
///
/// The three namespace variables the service defines itself are
/// [`SERVICE_NAMESPACE_VARIABLES`] — exactly the names `NamespaceVariableKey`'s
/// pattern forbids a caller to redefine. A strategy whose records summarise or
/// recount ONE conversation (summarization, episodic) is therefore scoped down
/// to the session; one whose records are facts about the actor (semantic, user
/// preference, and a custom strategy, which overrides one of those) is scoped to
/// the actor.
fn default_namespace_template(strategy_type: &str) -> String {
    if is_session_scoped_strategy(strategy_type) {
        "/strategies/{memoryStrategyId}/actors/{actorId}/sessions/{sessionId}".to_string()
    } else {
        "/strategies/{memoryStrategyId}/actors/{actorId}".to_string()
    }
}

/// Whether `template` resolves the session the record belongs to
/// ([`SESSION_NAMESPACE_VARIABLE`]).
fn namespace_is_session_scoped(template: &str) -> bool {
    namespace_variables(template).any(|variable| variable == SESSION_NAMESPACE_VARIABLE)
}

/// The `fieldList` member name a strategy's namespace list is reported under: the
/// path to it through the request, so a caller sees which member of the nested
/// union failed.
pub const NAMESPACES_MEMBER: &str = "memoryStrategies.namespaces";

/// The member a memory names the role the service extracts on its behalf under, as a
/// refusal of a strategy that needs one names it.
pub const MEMORY_EXECUTION_ROLE_MEMBER: &str = "memoryExecutionRoleArn";

/// How this service's MEMORY family opens a validation refusal: the operation the caller
/// asked for, then what about the request failed — the envelope the recorded refusal of a
/// `namespaceKeys` replacement carries
/// ([`crate::ops::update_memory`]), so every refusal this family words states it the one
/// way.
pub fn memory_validation_failed(operation: &str, why: &str) -> ValidationException {
    ValidationException {
        message: format!("Validation failed during {operation}: {why}"),
        reason: super::VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    }
}

/// How a strategy TYPE is named inside a refusal sentence: the `MemoryStrategyType`
/// value written as prose (`SUMMARIZATION` -> `Summarization`), which is how the
/// refusal below names the type the offending strategy is of.
fn strategy_type_in_prose(strategy_type: &str) -> String {
    let mut characters = strategy_type.chars();
    match characters.next() {
        Some(first) => first
            .to_uppercase()
            .chain(characters.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

/// The modelled refusal of a strategy whose records are scoped to one conversation
/// but whose namespace template resolves no session.
///
/// A record such a strategy writes is keyed by the namespace the template renders, so
/// a template carrying no session variable would key every conversation's records to
/// one namespace — there would be no session to recount. The sentence NAMES THE
/// STRATEGY the request carried the offending template on, because a request may carry
/// several and only the named one has to be fixed, then states the type it is of and the
/// variable its namespace has to resolve.
fn namespace_needs_the_session(
    operation: &str,
    strategy_type: &str,
    name: &str,
) -> ValidationException {
    memory_validation_failed(
        operation,
        &format!(
            "Memory strategy {name} is of {} type requiring \
             {{{SESSION_NAMESPACE_VARIABLE}}} as a mandatory part of namespace",
            strategy_type_in_prose(strategy_type)
        ),
    )
}

/// The modelled refusal of a strategy that invokes a model on the caller's behalf on a
/// memory that names no execution role.
///
/// The service runs such a strategy's extraction, consolidation or reflection AS the
/// memory's execution role, so a memory holding one without a role could never run it.
/// The sentence names the member that has to carry the role and the strategy class that
/// needs it; it carries nothing of the request, because the remedy is the same whichever
/// of the memory's strategies asked for the model.
fn strategy_needs_an_execution_role(operation: &str) -> ValidationException {
    memory_validation_failed(
        operation,
        &format!(
            "Please provide {MEMORY_EXECUTION_ROLE_MEMBER} as memory contains one or more \
             Custom strategies"
        ),
    )
}

/// Whether this prepared strategy has the service INVOKE A MODEL on the caller's
/// behalf: a custom strategy whose configuration overrides the extraction, the
/// consolidation or the reflection of what it keeps, each of which is a prompt the
/// service runs against a model for this memory.
///
/// A built-in strategy and a self-managed one are not among them: the built-in runs
/// under the service's own configuration, and a self-managed one has the CALLER run
/// the work and deliver the result ([`OVERRIDE_TYPE_SELF_MANAGED`]).
pub fn invokes_a_model_for_the_memory(prepared: &PreparedStrategy) -> bool {
    prepared.strategy_type == STRATEGY_TYPE_CUSTOM
        && prepared.configuration.as_ref().is_some_and(|configuration| {
            configuration.extraction.is_some()
                || configuration.consolidation.is_some()
                || configuration.reflection.is_some()
        })
}

/// The modelled refusal a prepared strategy list earns on a memory whose execution
/// role is `execution_role_arn`, or `None` when every strategy in it can run.
///
/// The one rule both paths that store strategies put on them: a strategy that has the
/// service invoke a model for this memory ([`invokes_a_model_for_the_memory`]) needs
/// the role the service does it as, so the create or the update that would leave the
/// memory holding one without a role is refused and nothing is written.
pub fn refusal_for_strategies_without_an_execution_role(
    operation: &str,
    prepared: &[PreparedStrategy],
    execution_role_arn: Option<&str>,
) -> Option<ValidationException> {
    if execution_role_arn.is_some_and(|role| !role.is_empty()) {
        return None;
    }
    prepared
        .iter()
        .any(invokes_a_model_for_the_memory)
        .then(|| strategy_needs_an_execution_role(operation))
}

/// The namespace list a strategy is stored with: the caller's
/// `namespaceTemplates`, else the legacy `namespaces` they supplied instead,
/// else [`default_namespace_template`]. `MemoryStrategy` declares both members
/// `@required` with exactly one entry, so the stored strategy carries one list
/// under both names rather than an empty one the wire cannot render.
fn effective_namespaces(requested: &RequestedStrategy) -> Vec<String> {
    for namespaces in [&requested.namespace_templates, &requested.namespaces]
        .into_iter()
        .flatten()
    {
        if !namespaces.is_empty() {
            return namespaces.clone();
        }
    }
    vec![default_namespace_template(requested.strategy_type)]
}

/// `MemoryStrategy.recordExpiryDurationDays` for a strategy's requested
/// `recordExpirySpecification`, on the path that CREATES the strategy.
///
/// The union carries either a duration or an `action`, and the model says of
/// `action`: "Set to REMOVE to remove a previously configured time-to-live …
/// This value is not applicable on create paths" — there is no previously
/// configured expiry on a strategy being created, so it is refused.
fn record_expiry_duration_days(
    requested: Option<RecordExpirySpecification>,
) -> Result<Option<i32>, ValidationException> {
    match requested {
        None => Ok(None),
        Some(RecordExpirySpecification::recordExpiryDurationDays(days)) => {
            if days < MIN_RECORD_EXPIRY_DURATION_DAYS {
                return Err(field_validation_failed(
                    RECORD_EXPIRY_DAYS_MEMBER,
                    &format!("must be at least {MIN_RECORD_EXPIRY_DURATION_DAYS} days, got {days}"),
                ));
            }
            Ok(Some(days))
        }
        Some(RecordExpirySpecification::Action(action)) => Err(field_validation_failed(
            RECORD_EXPIRY_MEMBER,
            &format!("{action} is not applicable on create paths"),
        )),
    }
}

/// One requested strategy, read off the union member the request carried.
fn requested_strategy(requested: MemoryStrategyInput) -> RequestedStrategy {
    match requested {
        MemoryStrategyInput::semanticMemoryStrategy(strategy) => RequestedStrategy {
            strategy_type: STRATEGY_TYPE_SEMANTIC,
            name: strategy.name,
            description: strategy.description,
            namespaces: strategy.namespaces,
            namespace_templates: strategy.namespace_templates,
            // A built-in strategy carries no configuration of its own: the
            // overrides `StrategyConfiguration` reports are what a CUSTOM
            // strategy supplies.
            configuration: None,
            memory_record_schema: strategy.memory_record_schema,
            record_expiry: strategy.record_expiry_specification,
        },
        MemoryStrategyInput::summaryMemoryStrategy(strategy) => RequestedStrategy {
            strategy_type: STRATEGY_TYPE_SUMMARIZATION,
            name: strategy.name,
            description: strategy.description,
            namespaces: strategy.namespaces,
            namespace_templates: strategy.namespace_templates,
            configuration: None,
            memory_record_schema: strategy.memory_record_schema,
            record_expiry: strategy.record_expiry_specification,
        },
        MemoryStrategyInput::userPreferenceMemoryStrategy(strategy) => RequestedStrategy {
            strategy_type: STRATEGY_TYPE_USER_PREFERENCE,
            name: strategy.name,
            description: strategy.description,
            namespaces: strategy.namespaces,
            namespace_templates: strategy.namespace_templates,
            configuration: None,
            memory_record_schema: strategy.memory_record_schema,
            record_expiry: strategy.record_expiry_specification,
        },
        MemoryStrategyInput::episodicMemoryStrategy(strategy) => RequestedStrategy {
            strategy_type: STRATEGY_TYPE_EPISODIC,
            name: strategy.name,
            description: strategy.description,
            namespaces: strategy.namespaces,
            namespace_templates: strategy.namespace_templates,
            // The one built-in strategy with a configuration member of its own:
            // the reflections it creates.
            configuration: strategy.reflection_configuration.map(|reflection| {
                StrategyConfiguration {
                    r#type: None,
                    extraction: None,
                    consolidation: None,
                    reflection: Some(ReflectionConfiguration::episodicReflectionConfiguration(
                        EpisodicReflectionConfiguration {
                            namespaces: reflection.namespaces,
                            namespace_templates: reflection.namespace_templates,
                            memory_record_schema: reflection.memory_record_schema,
                        },
                    )),
                    self_managed_configuration: None,
                }
            }),
            memory_record_schema: strategy.memory_record_schema,
            record_expiry: strategy.record_expiry_specification,
        },
        MemoryStrategyInput::customMemoryStrategy(strategy) => RequestedStrategy {
            strategy_type: STRATEGY_TYPE_CUSTOM,
            name: strategy.name,
            description: strategy.description,
            namespaces: strategy.namespaces,
            namespace_templates: strategy.namespace_templates,
            configuration: strategy.configuration.map(custom_configuration),
            memory_record_schema: strategy.memory_record_schema,
            record_expiry: strategy.record_expiry_specification,
        },
    }
}

/// A custom strategy's requested `CustomConfigurationInput` as the
/// `StrategyConfiguration` every operation that reports a strategy carries:
/// `type` names the override the request chose, and each prompt/model override
/// lands under the member of that shape which reports it.
fn custom_configuration(requested: CustomConfigurationInput) -> StrategyConfiguration {
    let mut configuration = StrategyConfiguration::default();
    match requested {
        CustomConfigurationInput::semanticOverride(override_input) => {
            configuration.r#type = Some(OVERRIDE_TYPE_SEMANTIC.to_string());
            configuration.extraction = override_input.extraction.map(|extraction| {
                ExtractionConfiguration::customExtractionConfiguration(
                    CustomExtractionConfiguration::semanticExtractionOverride(
                        SemanticExtractionOverride {
                            append_to_prompt: extraction.append_to_prompt,
                            model_id: extraction.model_id,
                        },
                    ),
                )
            });
            configuration.consolidation = override_input.consolidation.map(|consolidation| {
                ConsolidationConfiguration::customConsolidationConfiguration(
                    CustomConsolidationConfiguration::semanticConsolidationOverride(
                        SemanticConsolidationOverride {
                            append_to_prompt: consolidation.append_to_prompt,
                            model_id: consolidation.model_id,
                        },
                    ),
                )
            });
        }
        CustomConfigurationInput::summaryOverride(override_input) => {
            configuration.r#type = Some(OVERRIDE_TYPE_SUMMARY.to_string());
            configuration.consolidation = override_input.consolidation.map(|consolidation| {
                ConsolidationConfiguration::customConsolidationConfiguration(
                    CustomConsolidationConfiguration::summaryConsolidationOverride(
                        SummaryConsolidationOverride {
                            append_to_prompt: consolidation.append_to_prompt,
                            model_id: consolidation.model_id,
                        },
                    ),
                )
            });
        }
        CustomConfigurationInput::userPreferenceOverride(override_input) => {
            configuration.r#type = Some(OVERRIDE_TYPE_USER_PREFERENCE.to_string());
            configuration.extraction = override_input.extraction.map(|extraction| {
                ExtractionConfiguration::customExtractionConfiguration(
                    CustomExtractionConfiguration::userPreferenceExtractionOverride(
                        UserPreferenceExtractionOverride {
                            append_to_prompt: extraction.append_to_prompt,
                            model_id: extraction.model_id,
                        },
                    ),
                )
            });
            configuration.consolidation = override_input.consolidation.map(|consolidation| {
                ConsolidationConfiguration::customConsolidationConfiguration(
                    CustomConsolidationConfiguration::userPreferenceConsolidationOverride(
                        UserPreferenceConsolidationOverride {
                            append_to_prompt: consolidation.append_to_prompt,
                            model_id: consolidation.model_id,
                        },
                    ),
                )
            });
        }
        CustomConfigurationInput::episodicOverride(override_input) => {
            configuration.r#type = Some(OVERRIDE_TYPE_EPISODIC.to_string());
            configuration.extraction = override_input.extraction.map(|extraction| {
                ExtractionConfiguration::customExtractionConfiguration(
                    CustomExtractionConfiguration::episodicExtractionOverride(
                        EpisodicExtractionOverride {
                            append_to_prompt: extraction.append_to_prompt,
                            model_id: extraction.model_id,
                        },
                    ),
                )
            });
            configuration.consolidation = override_input.consolidation.map(|consolidation| {
                ConsolidationConfiguration::customConsolidationConfiguration(
                    CustomConsolidationConfiguration::episodicConsolidationOverride(
                        EpisodicConsolidationOverride {
                            append_to_prompt: consolidation.append_to_prompt,
                            model_id: consolidation.model_id,
                        },
                    ),
                )
            });
            configuration.reflection = override_input.reflection.map(|reflection| {
                ReflectionConfiguration::customReflectionConfiguration(
                    CustomReflectionConfiguration::episodicReflectionOverride(
                        EpisodicReflectionOverride {
                            append_to_prompt: reflection.append_to_prompt,
                            model_id: reflection.model_id,
                            namespaces: reflection.namespaces,
                            namespace_templates: reflection.namespace_templates,
                            memory_record_schema: reflection.memory_record_schema,
                        },
                    ),
                )
            });
        }
        CustomConfigurationInput::selfManagedConfiguration(self_managed) => {
            configuration.r#type = Some(OVERRIDE_TYPE_SELF_MANAGED.to_string());
            configuration.self_managed_configuration = Some(SelfManagedConfiguration {
                trigger_conditions: self_managed
                    .trigger_conditions
                    .unwrap_or_default()
                    .into_iter()
                    .map(trigger_condition)
                    .collect(),
                invocation_configuration: InvocationConfiguration {
                    topic_arn: self_managed.invocation_configuration.topic_arn,
                    payload_delivery_bucket_name: self_managed
                        .invocation_configuration
                        .payload_delivery_bucket_name,
                },
                historical_context_window_size: self_managed.historical_context_window_size,
            });
        }
    }
    configuration
}

/// One requested `TriggerConditionInput` as the `TriggerCondition` a stored
/// self-managed configuration reports.
pub fn trigger_condition(requested: TriggerConditionInput) -> TriggerCondition {
    match requested {
        TriggerConditionInput::messageBasedTrigger(trigger) => {
            TriggerCondition::messageBasedTrigger(MessageBasedTrigger {
                message_count: Some(trigger.message_count),
            })
        }
        TriggerConditionInput::tokenBasedTrigger(trigger) => {
            TriggerCondition::tokenBasedTrigger(TokenBasedTrigger {
                token_count: Some(trigger.token_count),
            })
        }
        TriggerConditionInput::timeBasedTrigger(trigger) => {
            TriggerCondition::timeBasedTrigger(TimeBasedTrigger {
                idle_session_timeout: Some(trigger.idle_session_timeout),
            })
        }
    }
}

/// One requested strategy after everything that does NOT need the store has
/// been resolved: the type and members to report, the namespace list the rule
/// gives it, and its validated record expiry.
///
/// Prepared BEFORE the state guard is taken, so none of the caller-sized work a
/// strategy list implies runs while this service's one store is locked.
pub struct PreparedStrategy {
    pub strategy_type: &'static str,
    pub name: String,
    pub description: Option<String>,
    pub configuration: Option<StrategyConfiguration>,
    pub memory_record_schema: Option<MemoryRecordSchema>,
    pub namespaces: Vec<String>,
    pub record_expiry_duration_days: Option<i32>,
}

/// A BUILT-IN strategy of `strategy_type`, prepared as a request naming that type and
/// nothing else would have it: named after what it extracts, scoped by the namespace
/// template the rule gives that type ([`default_namespace_template`]), with no override
/// and no record expiry of its own.
///
/// What a memory ANOTHER resource manages is created with: there the strategy types come
/// from that resource's own configuration rather than from a `MemoryStrategyInput` list,
/// and they are prepared through this one path so a managed memory's strategies carry
/// exactly what a caller-created memory's do. `MemoryStrategy.name` is
/// `^[a-zA-Z][a-zA-Z0-9_]{0,47}$` (`smithy_query shape=MemoryStrategy`), which every
/// `MemoryStrategyType` value satisfies.
pub fn builtin_prepared_strategy(strategy_type: &'static str) -> PreparedStrategy {
    PreparedStrategy {
        strategy_type,
        name: strategy_type.to_string(),
        description: None,
        configuration: None,
        memory_record_schema: None,
        namespaces: vec![default_namespace_template(strategy_type)],
        record_expiry_duration_days: None,
    }
}

/// Every requested strategy, read off its union member and validated — the same
/// walk whether the list creates a memory or is added to one.
///
/// A list longer than [`MAX_STRATEGIES_PER_MEMORY`] is refused BEFORE any entry
/// is processed, so the per-request work (and the strategies a stored memory
/// retains) is bounded by that ceiling rather than by the request body's size.
pub fn prepared_strategies(
    operation: &str,
    requested: Option<Vec<MemoryStrategyInput>>,
) -> Result<Vec<PreparedStrategy>, StrategyRefusal> {
    let requested = requested.unwrap_or_default();
    if requested.len() > MAX_STRATEGIES_PER_MEMORY {
        return Err(StrategyRefusal::QuotaExceeded(ServiceQuotaExceededException {
            message: Some(format!(
                "a memory holds at most {} strategies, and this request asked for {}",
                MAX_STRATEGIES_PER_MEMORY,
                requested.len()
            )),
        }));
    }
    let mut prepared = Vec::with_capacity(requested.len());
    for one in requested {
        let one = requested_strategy(one);
        let namespaces = effective_namespaces(&one);
        // A strategy whose records belong to one conversation is keyed by that
        // conversation, so every template it is given has to resolve the session —
        // the scope the service itself defaults such a strategy to.
        if is_session_scoped_strategy(one.strategy_type)
            && namespaces
                .iter()
                .any(|template| !namespace_is_session_scoped(template))
        {
            return Err(StrategyRefusal::Validation(namespace_needs_the_session(
                operation,
                one.strategy_type,
                &one.name,
            )));
        }
        prepared.push(PreparedStrategy {
            strategy_type: one.strategy_type,
            name: one.name,
            description: one.description,
            configuration: one.configuration,
            memory_record_schema: one.memory_record_schema,
            namespaces,
            record_expiry_duration_days: record_expiry_duration_days(one.record_expiry)
                .map_err(StrategyRefusal::Validation)?,
        });
    }
    Ok(prepared)
}

/// A prepared strategy as the `MemoryStrategy` the record stores and the wire
/// reports, under the `strategy_id` minted for it.
///
/// `status` is left unset: it is the clock's, computed on every read of the
/// memory from the ids its last mutation minted and removed. `extractionHealth`
/// is left unset for the same reason — it is read off the failures the memory
/// record holds for this strategy on every read
/// ([`super::MemoryRecord::memory`]).
pub fn memory_strategy(
    prepared: PreparedStrategy,
    strategy_id: String,
    now: SystemTime,
) -> MemoryStrategy {
    MemoryStrategy {
        strategy_id,
        name: prepared.name,
        description: prepared.description,
        configuration: prepared.configuration,
        r#type: prepared.strategy_type.to_string(),
        namespaces: prepared.namespaces.clone(),
        namespace_templates: prepared.namespaces,
        created_at: Some(timestamp(now)),
        updated_at: Some(timestamp(now)),
        status: None,
        memory_record_schema: prepared.memory_record_schema,
        record_expiry_duration_days: prepared.record_expiry_duration_days,
        extraction_health: None,
    }
}
