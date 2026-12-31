// SPDX-License-Identifier: CC0-1.0

//! The functions this service holds, and WHAT ONE IS: a function is a resource
//! stored under its `FunctionId` whose `FunctionType` names the single
//! configuration that defines it.
//!
//! Every configuration member the function shapes declare documents the type it
//! belongs to — "Required when `FunctionType` is `<TYPE>`"
//! (`smithy_query(query="doc",shape="com.amazonaws.mediatailor#PutFunctionRequest",member="<Member>",model_path="services/service-com-amazonaws-mediatailor-mediatailor/smithy-model/com-amazonaws-mediatailor-mediatailor.json")`)
//! — so the pairing of a type with its configuration member is a property of the
//! MODEL, not of any one request. [`function_configurations!`] states that pairing
//! ONCE: it names, for each value of `FunctionType`
//! (`smithy_query(query="shape",shape="com.amazonaws.mediatailor#FunctionType")`),
//! the member that carries that type's configuration. The write selects the
//! configuration through it and the reads report it through it, so the two cannot
//! drift into two accounts of which member defines which type.
//!
//! A stored function therefore holds exactly ONE configuration
//! ([`FunctionConfiguration`]) and derives its reported `FunctionType` from it:
//! there is no representable record whose type and configuration disagree.
//!
//! `Tags` is deliberately not held here: tags live once, in
//! [`ComAmazonawsMediatailorMediatailorState::tags_by_arn`], keyed by the
//! record's `arn`.

use super::*;

/// The number of functions this emulator will hold at once.
///
/// As with [`MAX_CHANNELS`] this figure is CHOSEN, not AWS's: its purpose is that
/// the store cannot grow without bound on request-chosen function identifiers,
/// and that the ceiling is reached through the service's modelled client error
/// rather than by exhausting memory. `DeleteFunction` releases capacity, and
/// replacing a function that is already stored consumes none.
pub const MAX_FUNCTIONS: usize = 500;

/// `SequentialExecutorConfiguration$FunctionList`'s documented size: "An ordered
/// list of 1 to 10 steps."
pub const MIN_SEQUENTIAL_STEPS: usize = 1;
/// See [`MIN_SEQUENTIAL_STEPS`].
pub const MAX_SEQUENTIAL_STEPS: usize = 10;

/// `HttpRequestConfiguration$Headers`' documented size: "A map of HTTP header
/// names to expression values. [..] Maximum 50 headers."
pub const MAX_REQUEST_HEADERS: usize = 50;

/// `VastRequestConfiguration$Url`'s documented length: "The expression can be up
/// to 25,000 characters, and the URL after evaluation can be up to 2,048
/// characters" — the stored value is the EXPRESSION, so it is the 25,000 that
/// bounds it.
pub const MAX_VAST_URL_EXPRESSION_LENGTH: usize = 25_000;

/// `VastRequestConfiguration$Body`'s documented length: "The expression can be
/// up to 100,000 characters, and the body after evaluation can be up to 64 KB."
pub const MAX_VAST_BODY_EXPRESSION_LENGTH: usize = 100_000;

/// Declares the one statement of which `FunctionType` is defined by which
/// configuration member: the enum of the configurations a function can hold, the
/// type each one names, the accessor each wire shape reports it through, and the
/// bag of members a request carries them in.
macro_rules! function_configurations {
    (
        $(
            $variant:ident {
                shape: $shape:ident,
                function_type: $function_type:literal,
                member: $member:ident,
                wire_member: $wire_member:literal,
            }
        ),+ $(,)?
    ) => {
        /// The ONE configuration a stored function holds — the one belonging to its
        /// `FunctionType`.
        #[derive(Debug, Clone)]
        pub enum FunctionConfiguration {
            $( $variant($shape), )+
        }

        /// The configuration members ONE request carries, before the function's
        /// type says which of them defines the function.
        #[derive(Debug, Clone, Default)]
        pub struct FunctionConfigurationMembers {
            $( pub $member: Option<$shape>, )+
        }

        impl FunctionConfiguration {
            /// The `FunctionType` this configuration defines, so a read reports
            /// the type the stored configuration IS rather than a second copy of
            /// it.
            pub fn function_type(&self) -> &'static str {
                match self {
                    $( Self::$variant(_) => $function_type, )+
                }
            }

            $(
                /// This function's configuration as the member of that name
                /// reports it: present only on a function whose type is the one
                /// that member belongs to, absent on every other.
                pub fn $member(&self) -> Option<$shape> {
                    match self {
                        Self::$variant(configuration) => Some(configuration.clone()),
                        _ => None,
                    }
                }
            )+

            /// The configuration a function of `function_type` is defined by,
            /// taken from the members a request carried, or the sentence saying
            /// why the request defines no such function.
            ///
            /// A function carries exactly its own type's configuration: the
            /// member of that type is required, and a member belonging to another
            /// type is data the request should not have sent, so neither a
            /// request that omits the first nor one that carries the second
            /// defines a function.
            pub fn select(
                function_type: &str,
                members: FunctionConfigurationMembers,
            ) -> Result<Self, String> {
                let FunctionConfigurationMembers { $( $member, )+ } = members;
                if !FUNCTION_TYPE_VALUES.contains(&function_type) {
                    return Err(format!(
                        "FunctionType must be one of {}: {function_type}",
                        FUNCTION_TYPE_VALUES.join(", ")
                    ));
                }
                let mut selected: Option<Self> = None;
                $(
                    match ($member, function_type == $function_type) {
                        (Some(configuration), true) => {
                            selected = Some(Self::$variant(configuration));
                        }
                        (Some(_), false) => {
                            return Err(unexpected_configuration_message(
                                $wire_member,
                                function_type,
                            ));
                        }
                        (None, true) => {
                            return Err(missing_configuration_message(
                                $wire_member,
                                function_type,
                            ));
                        }
                        (None, false) => {}
                    }
                )+
                // Unreachable: `function_type` is one of the modelled values, and
                // every one of them names a member above, so the arm that fills
                // `selected` or refuses the request has already run.
                selected.ok_or_else(|| {
                    format!("FunctionType names no function configuration: {function_type}")
                })
            }
        }

        /// One bag per configuration member, each carrying ONLY that member, so a
        /// test can ask which function type each member defines without
        /// restating the pairing this macro declares.
        #[cfg(test)]
        fn single_member_configuration_bags() -> Vec<FunctionConfigurationMembers> {
            vec![
                $(
                    FunctionConfigurationMembers {
                        $member: Some(<$shape>::default()),
                        ..Default::default()
                    },
                )+
            ]
        }
    };
}

/// How a function write states that the member carrying the configuration the
/// function's type names is ABSENT: the member and the type that requires it, as
/// the model documents the requirement ("Required when `FunctionType` is
/// `<TYPE>`").
fn missing_configuration_message(wire_member: &str, function_type: &str) -> String {
    format!("{wire_member} is required when FunctionType is {function_type}")
}

/// How a function write states that a member carrying ANOTHER type's
/// configuration was sent: a function holds exactly the configuration its own
/// type names, so the other member is data the request should not have carried.
fn unexpected_configuration_message(wire_member: &str, function_type: &str) -> String {
    format!("{wire_member} cannot be specified when FunctionType is {function_type}")
}

function_configurations!(
    HttpRequest {
        shape: HttpRequestConfiguration,
        function_type: "HTTP_REQUEST",
        member: http_request_configuration,
        wire_member: "HttpRequestConfiguration",
    },
    AwsServiceRequest {
        shape: AwsServiceRequestConfiguration,
        function_type: "AWS_SERVICE_REQUEST",
        member: aws_service_request_configuration,
        wire_member: "AwsServiceRequestConfiguration",
    },
    CustomOutput {
        shape: CustomOutputConfiguration,
        function_type: "CUSTOM_OUTPUT",
        member: custom_output_configuration,
        wire_member: "CustomOutputConfiguration",
    },
    ConcurrentExecutor {
        shape: ConcurrentExecutorConfiguration,
        function_type: "CONCURRENT_EXECUTOR",
        member: concurrent_executor_configuration,
        wire_member: "ConcurrentExecutorConfiguration",
    },
    SequentialExecutor {
        shape: SequentialExecutorConfiguration,
        function_type: "SEQUENTIAL_EXECUTOR",
        member: sequential_executor_configuration,
        wire_member: "SequentialExecutorConfiguration",
    },
    VastRequest {
        shape: VastRequestConfiguration,
        function_type: "VAST_REQUEST",
        member: vast_request_configuration,
        wire_member: "VastRequestConfiguration",
    },
    HlsTagProcessor {
        shape: HlsTagProcessorConfiguration,
        function_type: "HLS_TAG_PROCESSOR",
        member: hls_tag_processor_configuration,
        wire_member: "HlsTagProcessorConfiguration",
    },
    DashNodeProcessor {
        shape: DashNodeProcessorConfiguration,
        function_type: "DASH_NODE_PROCESSOR",
        member: dash_node_processor_configuration,
        wire_member: "DashNodeProcessorConfiguration",
    },
);

impl FunctionConfiguration {
    /// The functions this configuration names as CHILDREN: the `FunctionId` of
    /// every entry of an executor's `FunctionList`, and nothing for a
    /// configuration that runs no child function.
    ///
    /// Only the two executor types compose other functions — a
    /// `CONCURRENT_EXECUTOR` "runs a set of child functions in parallel" and a
    /// `SEQUENTIAL_EXECUTOR` "runs a sequence of child functions in order" — so
    /// they are the configurations whose entries reference another function.
    pub fn child_function_ids(&self) -> Vec<String> {
        let function_list = match self {
            Self::ConcurrentExecutor(configuration) => &configuration.function_list,
            Self::SequentialExecutor(configuration) => &configuration.function_list,
            _ => return Vec::new(),
        };
        function_list
            .iter()
            .filter_map(|reference| reference.function_id.clone())
            .collect()
    }

    /// Why a function holding this configuration cannot be stored, or `None`
    /// when it can.
    ///
    /// One stored function must not be unbounded in the size a caller chooses
    /// for it, so every member whose documentation gives a maximum is held to
    /// it: the steps of a sequence, the headers of a request, and the lengths of
    /// the two expressions a VAST request carries. The members the model
    /// constrains ITSELF — the enums, the non-empty tag and node filters, the
    /// required members of each shape — are already refused by the boundary
    /// validator before any handler runs. The caller words the refusal with its
    /// own modelled error.
    pub fn stored_size_violation(&self) -> Option<String> {
        match self {
            Self::SequentialExecutor(configuration) => {
                let steps = configuration.function_list.len();
                (!(MIN_SEQUENTIAL_STEPS..=MAX_SEQUENTIAL_STEPS).contains(&steps)).then(|| {
                    format!(
                        "SequentialExecutorConfiguration carries an ordered list of \
                         {MIN_SEQUENTIAL_STEPS} to {MAX_SEQUENTIAL_STEPS} steps, and this request \
                         carries {steps}"
                    )
                })
            }
            Self::HttpRequest(configuration) => {
                let headers = configuration.headers.as_ref().map_or(0, |headers| headers.len());
                (headers > MAX_REQUEST_HEADERS).then(|| {
                    format!(
                        "HttpRequestConfiguration carries at most {MAX_REQUEST_HEADERS} headers, \
                         and this request carries {headers}"
                    )
                })
            }
            Self::VastRequest(configuration) => {
                let url = configuration.url.chars().count();
                if url > MAX_VAST_URL_EXPRESSION_LENGTH {
                    return Some(format!(
                        "VastRequestConfiguration's Url expression is at most \
                         {MAX_VAST_URL_EXPRESSION_LENGTH} characters, and this request carries \
                         {url}"
                    ));
                }
                let body = configuration
                    .body
                    .as_ref()
                    .map_or(0, |body| body.chars().count());
                (body > MAX_VAST_BODY_EXPRESSION_LENGTH).then(|| {
                    format!(
                        "VastRequestConfiguration's Body expression is at most \
                         {MAX_VAST_BODY_EXPRESSION_LENGTH} characters, and this request carries \
                         {body}"
                    )
                })
            }
            _ => None,
        }
    }
}

/// One persisted function: the identifier it is stored under, the ARN the
/// service derives for it, the configuration that defines it and the description
/// the request gave it.
#[derive(Debug, Clone)]
pub struct FunctionRecord {
    pub function_id: String,
    pub arn: String,
    /// The configuration the function's `FunctionType` names, and the only one
    /// the function holds.
    pub configuration: FunctionConfiguration,
    pub description: Option<String>,
}

/// Renders a stored function into one of the three wire shapes the model
/// declares for it.
///
/// `PutFunctionResponse`, `GetFunctionResponse` and the `Function` list item
/// carry the same members, so each is the stored record viewed through a
/// different generated struct — one rendering for all three is what keeps the
/// write response, the read response and the list item from drifting apart.
pub trait FunctionView: Sized {
    fn from_record(record: &FunctionRecord, tags: HashMap<String, String>) -> Self;
}

macro_rules! impl_function_view {
    ($($shape:ty),+ $(,)?) => {
        $(impl FunctionView for $shape {
            fn from_record(record: &FunctionRecord, tags: HashMap<String, String>) -> Self {
                Self {
                    function_id: record.function_id.clone(),
                    // Derived from the stored configuration: the type a read
                    // reports is the type of the configuration the function
                    // holds.
                    function_type: record.configuration.function_type().to_string(),
                    description: record.description.clone(),
                    http_request_configuration: record.configuration.http_request_configuration(),
                    aws_service_request_configuration: record
                        .configuration
                        .aws_service_request_configuration(),
                    custom_output_configuration: record.configuration.custom_output_configuration(),
                    concurrent_executor_configuration: record
                        .configuration
                        .concurrent_executor_configuration(),
                    sequential_executor_configuration: record
                        .configuration
                        .sequential_executor_configuration(),
                    vast_request_configuration: record.configuration.vast_request_configuration(),
                    hls_tag_processor_configuration: record
                        .configuration
                        .hls_tag_processor_configuration(),
                    dash_node_processor_configuration: record
                        .configuration
                        .dash_node_processor_configuration(),
                    // Always present: the tag map, empty for an untagged
                    // function.
                    tags: Some(tags),
                    arn: Some(record.arn.clone()),
                }
            }
        })+
    };
}

impl_function_view!(PutFunctionOutput, GetFunctionOutput, Function);

impl ComAmazonawsMediatailorMediatailorState {
    /// Whether a function stored under `function_id` can be held: either it is
    /// already stored (a replacement, which consumes no further capacity) or the
    /// store is below [`MAX_FUNCTIONS`].
    pub fn can_hold_function(&self, function_id: &str) -> bool {
        self.functions.contains_key(function_id) || self.functions.len() < MAX_FUNCTIONS
    }

    /// What this account holds that still references the function
    /// `function_id`, named as the caller addressed each one, in one stable
    /// order; empty when nothing references it.
    ///
    /// A function is referenced by a playback configuration that maps a
    /// lifecycle hook to it (`FunctionMapping`, "a map of lifecycle hook event
    /// names to function identifiers") and by an executor function that runs it
    /// as a child ([`FunctionConfiguration::child_function_ids`]), which are the
    /// two references MediaTailor documents as blocking a function's deletion.
    /// The two are reported apart because the refusal names WHICH kind of
    /// resource holds the function back.
    pub fn references_to_function(&self, function_id: &str) -> FunctionReferences {
        let mut references = FunctionReferences::default();
        for configuration in self.playback_configurations.values() {
            let mapped = configuration
                .function_mapping
                .iter()
                .flat_map(|mapping| mapping.values())
                .any(|mapped| mapped == function_id);
            if mapped {
                references
                    .playback_configurations
                    .push(configuration.name.clone());
            }
        }
        for function in self.functions.values() {
            if function.function_id == function_id {
                // A function is not a reference to ITSELF: deleting it is what
                // the caller asked for.
                continue;
            }
            if function
                .configuration
                .child_function_ids()
                .iter()
                .any(|child| child == function_id)
            {
                references.functions.push(function.function_id.clone());
            }
        }
        references
    }
}

/// What still references one function, by the kind of resource that references
/// it: the playback configurations that map a lifecycle hook to it, and the
/// executor functions that run it as a child. Each list is in the store's own
/// stable order, so the refusal names them the same way every time.
#[derive(Debug, Default)]
pub struct FunctionReferences {
    pub playback_configurations: Vec<String>,
    pub functions: Vec<String>,
}

impl FunctionReferences {
    /// Whether anything references the function at all.
    pub fn is_empty(&self) -> bool {
        self.playback_configurations.is_empty() && self.functions.is_empty()
    }

    /// Why the function cannot be deleted, or `None` when nothing references it.
    ///
    /// The sentence names the function the request addressed, single-quoted, and
    /// then the resources that use it, comma-separated — the form the service
    /// states a held-back function delete in. A function referenced by playback
    /// configurations is reported as used by those; one referenced only by
    /// another function is reported as used by the OTHER functions, the same
    /// sentence with the referring resource kind it is about.
    pub fn in_use_message(&self, function_id: &str) -> Option<String> {
        let (kind, names) = if !self.playback_configurations.is_empty() {
            ("playback configurations", &self.playback_configurations)
        } else if !self.functions.is_empty() {
            ("other functions", &self.functions)
        } else {
            return None;
        };
        Some(format!(
            "Cannot delete function '{function_id}' because it is used by {kind}: {}",
            names.join(", ")
        ))
    }
}

/// How this service states that `function_id` addresses no function this account
/// holds.
///
/// The sentence names the function the request addressed and the account it was
/// looked for in — the caller's own, which is the account every resource of this
/// emulator belongs to (`engine::EMULATOR_ACCOUNT_ID`) — and is returned through
/// [`crate::scaffolded::Scaffolded::not_found`], the service's HTTP 404.
pub fn function_not_found_message(function_id: &str) -> String {
    format!(
        "Function {function_id} for customer {} not found",
        ::engine::EMULATOR_ACCOUNT_ID
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every value `FunctionType` models is defined by exactly ONE of the
    /// configuration members, and a function built from it reports that type.
    ///
    /// The value set is the model's own (`FUNCTION_TYPE_VALUES`, rendered from
    /// `com.amazonaws.mediatailor#FunctionType`), so a type the model adds
    /// without a configuration here fails this.
    #[test]
    fn every_modelled_function_type_is_defined_by_one_configuration() {
        for function_type in FUNCTION_TYPE_VALUES {
            let accepted: Vec<FunctionConfiguration> = single_member_configuration_bags()
                .into_iter()
                .filter_map(|members| FunctionConfiguration::select(function_type, members).ok())
                .collect();
            assert_eq!(
                accepted.len(),
                1,
                "case {function_type:?}: expected exactly one configuration member to define the \
                 type, got {}",
                accepted.len()
            );
            let reported = accepted[0].function_type();
            assert_eq!(
                &reported, function_type,
                "case {function_type:?}: expected the stored configuration to report that type, \
                 got {reported:?}"
            );
        }
    }

    /// A request that carries no configuration at all defines no function of any
    /// modelled type: the member of the function's own type is required.
    #[test]
    fn a_function_without_its_own_configuration_is_refused() {
        for function_type in FUNCTION_TYPE_VALUES {
            let refusal = FunctionConfiguration::select(
                function_type,
                FunctionConfigurationMembers::default(),
            )
            .expect_err(&format!(
                "case {function_type:?}: expected a request carrying no configuration to be refused"
            ));
            assert!(
                refusal.ends_with(&format!("is required when FunctionType is {function_type}")),
                "case {function_type:?}: expected the refusal to name the required member, got \
                 {refusal:?}"
            );
        }
    }

    /// A request that carries another type's configuration is refused too: a
    /// function holds exactly the configuration its type names.
    #[test]
    fn a_configuration_of_another_type_is_refused() {
        for function_type in FUNCTION_TYPE_VALUES {
            for members in single_member_configuration_bags() {
                let selected = FunctionConfiguration::select(function_type, members);
                let Err(refusal) = selected else {
                    // The member of this function's OWN type: accepted, and
                    // covered by the test above.
                    continue;
                };
                assert!(
                    refusal.ends_with(&format!(
                        "cannot be specified when FunctionType is {function_type}"
                    )) || refusal
                        .ends_with(&format!("is required when FunctionType is {function_type}")),
                    "case {function_type:?}: expected the refusal to name the member that does \
                     not belong to the type, got {refusal:?}"
                );
            }
        }
    }

    /// A type the model does not declare names no configuration, whatever the
    /// request carries with it.
    #[test]
    fn an_unmodelled_function_type_is_refused() {
        for function_type in ["", "http_request", "HTTP-REQUEST", "LAMBDA"] {
            let refusal = FunctionConfiguration::select(
                function_type,
                FunctionConfigurationMembers::default(),
            )
            .expect_err(&format!(
                "case {function_type:?}: expected a type the model does not declare to be refused"
            ));
            assert_eq!(
                refusal,
                format!(
                    "FunctionType must be one of {}: {function_type}",
                    FUNCTION_TYPE_VALUES.join(", ")
                ),
                "case {function_type:?}: expected the refusal to name the modelled value set, got \
                 {refusal:?}"
            );
        }
    }

    /// Every documented maximum a stored function carries is enforced AT the
    /// published bound and one past it.
    ///
    /// Each row states the member, a configuration at the bound (which stores)
    /// and one past it (which is refused): the steps of a sequence, the headers
    /// of an HTTP request and the two expression lengths of a VAST request.
    #[test]
    fn a_configuration_is_held_to_every_documented_maximum() {
        let steps = |count: usize| {
            FunctionConfiguration::SequentialExecutor(SequentialExecutorConfiguration {
                runtime: "JSONATA".to_string(),
                function_list: vec![FunctionRef::default(); count],
                timeout_milliseconds: 1_000,
                ..Default::default()
            })
        };
        let headers = |count: usize| {
            FunctionConfiguration::HttpRequest(HttpRequestConfiguration {
                headers: Some(
                    (0..count)
                        .map(|index| (format!("x-header-{index}"), "{% temp.v %}".to_string()))
                        .collect(),
                ),
                ..Default::default()
            })
        };
        let vast = |url: usize, body: usize| {
            FunctionConfiguration::VastRequest(VastRequestConfiguration {
                url: "u".repeat(url),
                body: Some("b".repeat(body)),
                ..Default::default()
            })
        };

        let rows: Vec<(&str, FunctionConfiguration, bool)> = vec![
            ("the fewest steps a sequence holds", steps(MIN_SEQUENTIAL_STEPS), true),
            ("one step short of the fewest", steps(MIN_SEQUENTIAL_STEPS - 1), false),
            ("the most steps a sequence holds", steps(MAX_SEQUENTIAL_STEPS), true),
            ("one step past the most", steps(MAX_SEQUENTIAL_STEPS + 1), false),
            ("the most headers a request carries", headers(MAX_REQUEST_HEADERS), true),
            ("one header past the most", headers(MAX_REQUEST_HEADERS + 1), false),
            (
                "the longest url and body expressions",
                vast(MAX_VAST_URL_EXPRESSION_LENGTH, MAX_VAST_BODY_EXPRESSION_LENGTH),
                true,
            ),
            (
                "one character past the longest url expression",
                vast(MAX_VAST_URL_EXPRESSION_LENGTH + 1, 0),
                false,
            ),
            (
                "one character past the longest body expression",
                vast(0, MAX_VAST_BODY_EXPRESSION_LENGTH + 1),
                false,
            ),
        ];

        for (case, configuration, storable) in rows {
            let violation = configuration.stored_size_violation();
            assert_eq!(
                violation.is_none(),
                storable,
                "case {case:?}: expected storable={storable}, got {violation:?}"
            );
        }
    }
}
