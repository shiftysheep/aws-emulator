// SPDX-License-Identifier: CC0-1.0

//! The form of the ids this service assigns to the elements of an application's
//! configuration, driven end to end over the wire this service speaks.
//!
//! THE RULE: an element id is the application VERSION the element is attached at, a dot,
//! and the element's 1-based INDEX among the elements of that kind the application then
//! carries — so the first element of version 1 reads `1.1` and an element attached by a
//! call that mints version 2 reads `2.<index>`. A client reads the id off a create, off an
//! add or off `DescribeApplication`, learns the element's application version from its
//! first component, and hands the whole value back in the update or the delete that
//! addresses that element.
//!
//! The tables span what the rule generalises over — which KIND of element carries the id
//! (`CloudWatchLoggingOptionId`, `InputId`, `OutputId`, `ReferenceId`,
//! `VpcConfigurationId`), how many elements of that kind one application carries, the
//! version the element is attached at (the create's, and the one each later add mints),
//! which element of a set is addressed, and the runtime family the application runs on —
//! so no row is the recorded case and every row is asserted against the same rule.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::super::test_wire::{call, describe_application, error_code, error_message, router, ROLE};
use super::{configuration_element_id, INITIAL_VERSION_ID};

/// An `InputSchema` over `record_format`: the schema is required on every `Input`, and the
/// column list is what a SQL application selects from.
fn input_schema(record_format: Value) -> Value {
    json!({
        "RecordFormat": record_format,
        "RecordColumns": [{"Name": "COL_A", "SqlType": "VARCHAR(16)", "Mapping": "$.a"}]
    })
}

/// A CloudWatch Logs log-stream ARN, the only member `CloudWatchLoggingOption` carries
/// (`@required`, 1..2048, `^arn:`).
fn stream(application: &str, suffix: &str) -> String {
    format!(
        "arn:aws:logs:us-east-1:000000000000:log-group:/aws/kinesis-analytics/\
         {application}:log-stream:{suffix}"
    )
}

/// The `ApplicationMode` an application on `runtime` runs in: `INTERACTIVE` for the
/// Studio-notebook (Zeppelin) family, `STREAMING` for every other.
fn runtime_mode(runtime: &str) -> &'static str {
    if runtime.starts_with("ZEPPELIN-") {
        "INTERACTIVE"
    } else {
        "STREAMING"
    }
}

/// A `CreateApplication` body on `runtime` carrying `extra`'s members beside the four every
/// create needs.
fn create_body_on(name: &str, runtime: &str, extra: &Value) -> Value {
    let mut body = json!({
        "ApplicationName": name,
        "RuntimeEnvironment": runtime,
        "ApplicationMode": runtime_mode(runtime),
        "ServiceExecutionRole": ROLE,
    });
    for (member, value) in extra
        .as_object()
        .expect("each row's members are a JSON object")
    {
        body[member] = value.clone();
    }
    body
}

/// Create an application that must be created, and answer its `ApplicationDetail`.
async fn create_on(
    router: &MultiServiceRouter,
    name: &str,
    runtime: &str,
    extra: &Value,
) -> Value {
    let (status, created) = call(
        router,
        "CreateApplication",
        &create_body_on(name, runtime, extra),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {name}: CreateApplication must be served, got {status} {created}"
    );
    created["ApplicationDetail"].clone()
}

/// One row of the element table: an application created with several elements of ONE kind,
/// and where a reader finds the ids the service assigned them.
struct Kind {
    /// The case's name, and the `ApplicationName` it creates.
    name: &'static str,
    /// A value of the `RuntimeEnvironment` enum; the rows span the families this API still
    /// creates applications on.
    runtime: &'static str,
    /// The members the create carries beside the four every create needs.
    configuration: Value,
    /// The member each description of this kind carries its id under.
    id_member: &'static str,
    /// How many elements of this kind the create attaches.
    attached: usize,
}

/// The applications every element kind is asserted over, most carrying SEVERAL elements of
/// their kind so the index component is asserted past its first value.
fn element_kinds() -> Vec<Kind> {
    vec![
        Kind {
            name: "element-ids-logging",
            runtime: "FLINK-1_20",
            configuration: json!({
                "CloudWatchLoggingOptions": [
                    {"LogStreamARN": stream("element-ids-logging", "a")},
                    {"LogStreamARN": stream("element-ids-logging", "b")},
                    {"LogStreamARN": stream("element-ids-logging", "c")},
                ]
            }),
            id_member: "CloudWatchLoggingOptionId",
            attached: 3,
        },
        Kind {
            name: "element-ids-inputs",
            runtime: "FLINK-1_19",
            configuration: json!({
                "ApplicationConfiguration": {
                    "SqlApplicationConfiguration": {
                        "Inputs": [{
                            "NamePrefix": "SOURCE_SQL_STREAM",
                            "KinesisStreamsInput": {
                                "ResourceARN": "arn:aws:kinesis:us-east-1:000000000000:stream/in"
                            },
                            "InputSchema": input_schema(json!({"RecordFormatType": "JSON"})),
                        }]
                    }
                }
            }),
            id_member: "InputId",
            attached: 1,
        },
        Kind {
            name: "element.ids_outputs",
            runtime: "FLINK-1_20",
            configuration: json!({
                "ApplicationConfiguration": {
                    "SqlApplicationConfiguration": {
                        "Outputs": [
                            {
                                "Name": "OUT_ONE",
                                "KinesisStreamsOutput": {
                                    "ResourceARN":
                                        "arn:aws:kinesis:us-east-1:000000000000:stream/out-1"
                                },
                                "DestinationSchema": {"RecordFormatType": "JSON"},
                            },
                            {
                                "Name": "OUT_TWO",
                                "LambdaOutput": {
                                    "ResourceARN":
                                        "arn:aws:lambda:us-east-1:000000000000:function:out"
                                },
                                "DestinationSchema": {"RecordFormatType": "CSV"},
                            },
                        ]
                    }
                }
            }),
            id_member: "OutputId",
            attached: 2,
        },
        Kind {
            name: "element-ids-references",
            runtime: "FLINK-2_3",
            configuration: json!({
                "ApplicationConfiguration": {
                    "SqlApplicationConfiguration": {
                        "ReferenceDataSources": [
                            {
                                "TableName": "LOOKUP_CSV",
                                "S3ReferenceDataSource": {
                                    "BucketARN": "arn:aws:s3:::kda-reference-data",
                                    "FileKey": "lookup.csv",
                                },
                                "ReferenceSchema":
                                    input_schema(json!({"RecordFormatType": "CSV"})),
                            },
                            {
                                "TableName": "LOOKUP_JSON",
                                "S3ReferenceDataSource": {
                                    "BucketARN": "arn:aws:s3:::kda-reference-data",
                                    "FileKey": "reference/tickers.json",
                                },
                                "ReferenceSchema":
                                    input_schema(json!({"RecordFormatType": "JSON"})),
                            },
                        ]
                    }
                }
            }),
            id_member: "ReferenceId",
            attached: 2,
        },
        Kind {
            name: "element-ids-vpc",
            runtime: "ZEPPELIN-FLINK-3_0",
            configuration: json!({
                "ApplicationConfiguration": {
                    "VpcConfigurations": [
                        {
                            "SubnetIds": ["subnet-0a1b2c3d"],
                            "SecurityGroupIds": ["sg-0a1b2c3d"],
                        },
                        {
                            "SubnetIds": ["subnet-11112222", "subnet-33334444"],
                            "SecurityGroupIds": ["sg-55556666"],
                        },
                    ]
                }
            }),
            id_member: "VpcConfigurationId",
            attached: 2,
        },
    ]
}

/// Every description of the kind `id_member` names, as a list (empty when the detail
/// carries none).
fn described(detail: &Value, id_member: &str) -> Vec<Value> {
    let configuration = &detail["ApplicationConfigurationDescription"];
    let sql = &configuration["SqlApplicationConfigurationDescription"];
    let list = match id_member {
        "CloudWatchLoggingOptionId" => &detail["CloudWatchLoggingOptionDescriptions"],
        "InputId" => &sql["InputDescriptions"],
        "OutputId" => &sql["OutputDescriptions"],
        "ReferenceId" => &sql["ReferenceDataSourceDescriptions"],
        "VpcConfigurationId" => &configuration["VpcConfigurationDescriptions"],
        other => panic!("the table names no element kind carrying {other:?}"),
    };
    list.as_array().cloned().unwrap_or_default()
}

/// The ids of every description of one kind, in the order they are reported.
fn ids(detail: &Value, id_member: &str) -> Vec<String> {
    described(detail, id_member)
        .iter()
        .map(|description| {
            description[id_member]
                .as_str()
                .unwrap_or_else(|| panic!("expected a {id_member}, got {description}"))
                .to_string()
        })
        .collect()
}

/// Whether `id` satisfies the modelled `Id` every element id is
/// (`smithy_query(query="shape",shape="Id")`: `@length` 1..50, `@pattern`
/// `^[a-zA-Z0-9_.-]+$`).
fn is_modeled_id(id: &str) -> bool {
    (1..=50).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// The id is the version and the index joined by one dot, over the whole span of versions
/// and indices this store reaches — not only the first of each.
#[test]
fn an_element_id_is_its_version_and_its_index() {
    // The modelled `ApplicationVersionId` range is 1..999999999
    // (`smithy_query(query="shape",shape="ApplicationVersionId")`), so the rows are its
    // bounds and values between them, crossed with the first, the second and the fiftieth
    // index — the largest an application's element set reaches.
    for version in [INITIAL_VERSION_ID, 2, 17, 999_999_999] {
        for index in [1_usize, 2, 50] {
            let id = configuration_element_id(version, index);
            assert_eq!(
                id,
                format!("{version}.{index}"),
                "case {version}/{index}: expected the version and the index, got {id:?}"
            );
            let (minted_version, minted_index) = id
                .split_once('.')
                .unwrap_or_else(|| panic!("case {version}/{index}: expected one dot in {id:?}"));
            assert_eq!(
                (
                    minted_version.parse::<i64>().ok(),
                    minted_index.parse::<usize>().ok()
                ),
                (Some(version), Some(index)),
                "case {version}/{index}: both components read back as numbers, got {id:?}"
            );
            assert!(
                is_modeled_id(&id),
                "case {version}/{index}: expected an id the model admits, got {id:?}"
            );
        }
    }
}

/// Every element a create attaches is addressed by the version the create minted — the
/// application's first — and by its own index among the elements of its kind, in the order
/// the request carried them; a read reports exactly the same ids.
#[tokio::test]
async fn every_element_a_create_attaches_is_addressed_by_its_version_and_index() {
    let router = router();
    for kind in element_kinds() {
        let created = create_on(&router, kind.name, kind.runtime, &kind.configuration).await;
        let version = created["ApplicationVersionId"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {}: expected a version, got {created}", kind.name));
        assert_eq!(
            version, INITIAL_VERSION_ID,
            "case {}: a created application is on its first version, got {created}",
            kind.name
        );
        let expected: Vec<String> = (1..=kind.attached)
            .map(|index| configuration_element_id(version, index))
            .collect();
        let answered = ids(&created, kind.id_member);
        assert_eq!(
            answered, expected,
            "case {}: expected each {} to name the create's version and the element's index, \
             got {created}",
            kind.name, kind.id_member
        );
        for id in &answered {
            assert!(
                is_modeled_id(id),
                "case {}: expected a {} the model admits (1..50 of [a-zA-Z0-9_.-]), got {id:?}",
                kind.name,
                kind.id_member
            );
        }

        // The ids are STORED, not minted per call: the reader every client picks them up
        // through reports the very same values.
        let read = describe_application(&router, kind.name, kind.name).await;
        assert_eq!(
            ids(&read, kind.id_member),
            expected,
            "case {}: expected the stored {}s to come back from a read, got {read}",
            kind.name,
            kind.id_member
        );
    }
}

/// Every element an ADD attaches is addressed by the version that add MINTED — not by the
/// version the application was on when the call was made — and by its index among the
/// elements of its kind, while every element already attached keeps the id it was attached
/// under.
#[tokio::test]
async fn every_element_an_add_attaches_is_addressed_by_the_version_it_minted() {
    let router = router();
    for (name, runtime, streams) in [
        ("added-ids-flink", "FLINK-1_20", 3_usize),
        ("added-ids-notebook", "ZEPPELIN-FLINK-3_0", 2),
        ("added.ids_flink-1-8", "FLINK-1_8", 1),
    ] {
        create_on(&router, name, runtime, &json!({})).await;
        for index in 1..=streams {
            let case = format!("{name}/stream {index}");
            let before = describe_application(&router, &case, name).await;
            let version_before = before["ApplicationVersionId"]
                .as_i64()
                .unwrap_or_else(|| panic!("case {case}: expected a version, got {before}"));

            let (status, answered) = call(
                &router,
                "AddApplicationCloudWatchLoggingOption",
                &json!({
                    "ApplicationName": name,
                    "CurrentApplicationVersionId": version_before,
                    "CloudWatchLoggingOption": {
                        "LogStreamARN": stream(name, &format!("s{index}")),
                    },
                }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case}: AddApplicationCloudWatchLoggingOption got {status} {answered}"
            );
            assert_eq!(
                answered["ApplicationVersionId"].as_i64(),
                Some(version_before + 1),
                "case {case}: an attach mints the next version, got {answered}"
            );

            // Each option names the version its OWN attach minted: the first option the
            // second version, the second the third, and so on.
            let expected: Vec<String> = (1..=index)
                .map(|at| configuration_element_id(at as i64 + INITIAL_VERSION_ID, at))
                .collect();
            assert_eq!(
                ids(&answered, "CloudWatchLoggingOptionId"),
                expected,
                "case {case}: expected each option to carry the version and index it was \
                 attached under, got {answered}"
            );
            let read = describe_application(&router, &case, name).await;
            assert_eq!(
                ids(&read, "CloudWatchLoggingOptionId"),
                expected,
                "case {case}: expected the stored ids to come back from a read, got {read}"
            );
        }
    }
}

/// An id read back off a description ADDRESSES that one element: an `UpdateApplication`
/// naming it moves that logging option's log stream, leaves every other option as it was,
/// keeps every id, and moves the application on to a new version.
#[tokio::test]
async fn an_id_read_back_addresses_that_option_in_an_update() {
    let router = router();
    let name = "element-ids-update";
    create_on(
        &router,
        name,
        "FLINK-1_20",
        &json!({
            "CloudWatchLoggingOptions": [
                {"LogStreamARN": stream(name, "first")},
                {"LogStreamARN": stream(name, "second")},
                {"LogStreamARN": stream(name, "third")},
            ]
        }),
    )
    .await;

    // Each option in turn, so the rule is asserted on the first, a middle and the last
    // element rather than on one position.
    for position in 0..3_usize {
        let case = format!("{name}/option {position}");
        let before = describe_application(&router, &case, name).await;
        let version = before["ApplicationVersionId"]
            .as_i64()
            .unwrap_or_else(|| panic!("case {case}: expected a version, got {before}"));
        let option_id = ids(&before, "CloudWatchLoggingOptionId")[position].clone();
        let moved_to = stream(name, &format!("moved-{position}"));

        let (status, answered) = call(
            &router,
            "UpdateApplication",
            &json!({
                "ApplicationName": name,
                "CurrentApplicationVersionId": version,
                "CloudWatchLoggingOptionUpdates": [{
                    "CloudWatchLoggingOptionId": option_id,
                    "LogStreamARNUpdate": moved_to,
                }],
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case}: expected the id to address the option, got {status} {answered}"
        );
        assert_eq!(
            answered["ApplicationDetail"]["ApplicationVersionId"].as_i64(),
            Some(version + 1),
            "case {case}: an accepted update mints the next version, got {answered}"
        );

        let after = describe_application(&router, &case, name).await;
        assert_eq!(
            ids(&after, "CloudWatchLoggingOptionId"),
            ids(&before, "CloudWatchLoggingOptionId"),
            "case {case}: moving a log stream leaves every option's id as it was, got {after}"
        );
        let expected_streams: Vec<String> = described(&before, "CloudWatchLoggingOptionId")
            .iter()
            .enumerate()
            .map(|(at, option)| {
                if at == position {
                    moved_to.clone()
                } else {
                    log_stream_of(option)
                }
            })
            .collect();
        let streams_after: Vec<String> = described(&after, "CloudWatchLoggingOptionId")
            .iter()
            .map(log_stream_of)
            .collect();
        assert_eq!(
            streams_after, expected_streams,
            "case {case}: expected only the addressed option's log stream to move, got {after}"
        );
    }
}

/// The `LogStreamARN` one logging-option description reports.
fn log_stream_of(option: &Value) -> String {
    option["LogStreamARN"]
        .as_str()
        .unwrap_or_else(|| panic!("expected a LogStreamARN, got {option}"))
        .to_string()
}

/// An update naming an id the application holds no logging option under is refused on that
/// id and writes nothing — an id written in the very form the service mints one in is no
/// address just because it is well formed.
#[tokio::test]
async fn an_update_naming_an_unknown_option_id_is_refused_and_writes_nothing() {
    let router = router();
    let name = "element-ids-unknown";
    create_on(
        &router,
        name,
        "FLINK-1_20",
        &json!({"CloudWatchLoggingOptions": [{"LogStreamARN": stream(name, "only")}]}),
    )
    .await;
    let before = describe_application(&router, name, name).await;
    let held = ids(&before, "CloudWatchLoggingOptionId");
    let version = before["ApplicationVersionId"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {name}: expected a version, got {before}"));

    // The rows span the `Id` space the model admits (len 1..50, `^[a-zA-Z0-9_.-]+$`): ids of
    // the minted form naming another index, another version, and the top of the version
    // range; an id of another form altogether; and the longest id the model admits.
    let longest = "9".repeat(50);
    for option_id in [
        "1.2",
        "2.1",
        "7.3",
        "999999999.1",
        "not-an-element-id",
        longest.as_str(),
    ] {
        assert!(
            !held.contains(&option_id.to_string()),
            "case {option_id:?}: the ids a case names are not this application's own"
        );
        let (status, refused) = call(
            &router,
            "UpdateApplication",
            &json!({
                "ApplicationName": name,
                "CurrentApplicationVersionId": version,
                "CloudWatchLoggingOptionUpdates": [{
                    "CloudWatchLoggingOptionId": option_id,
                    "LogStreamARNUpdate": stream(name, "nowhere"),
                }],
            }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "InvalidArgumentException"),
            "case {option_id:?}: expected 400 InvalidArgumentException, got {status} {refused}"
        );
        assert_eq!(
            error_message(&refused),
            format!(
                "The CloudWatchLoggingOptionId '{option_id}' that you would like to update \
                 doesn't exist, please choose correct CloudWatchLoggingOptionId to update."
            ),
            "case {option_id:?}: expected the refusal to name the member and the id it \
             resolved nothing for, got {refused}"
        );
        assert_eq!(
            describe_application(&router, option_id, name).await,
            before,
            "case {option_id:?}: a refused update writes nothing"
        );
    }
}

/// The `UpdateApplication` entry that addresses an element of the configuration by an id,
/// for every KIND of element one can be addressed by: the entry resolves no element, so the
/// update is refused on the member the id travelled in, with the id the request carried
/// quoted and nothing else variable — the application's own name is not part of the
/// sentence.
#[tokio::test]
async fn an_update_naming_an_unknown_element_id_is_refused_on_the_member_it_travelled_in() {
    // The ids each row is refused on span the `Id` space the model admits (len 1..50,
    // `^[a-zA-Z0-9_.-]+$`): the minted form naming an index past the elements any row
    // attaches and a version no row has reached, the top of the `ApplicationVersionId` range,
    // an id of another form altogether, and the longest id the model admits.
    let longest = "9".repeat(50);
    let unknown_ids = ["1.9", "3.1", "999999999.1", "not-an-element-id", longest.as_str()];
    for kind in element_kinds() {
        let router = router();
        create_on(&router, kind.name, kind.runtime, &kind.configuration).await;
        let before = describe_application(&router, kind.name, kind.name).await;
        let held = ids(&before, kind.id_member);
        for unknown in unknown_ids {
            let case = format!("{} addressed by {unknown:?}", kind.id_member);
            assert!(
                !held.contains(&unknown.to_string()),
                "case {case}: the ids a row names are not this application's own"
            );
            let (status, refused) = call(
                &router,
                "UpdateApplication",
                &update_addressing(kind.name, kind.id_member, unknown),
            )
            .await;
            assert_eq!(
                (status, error_code(&refused).as_str()),
                (400, "InvalidArgumentException"),
                "case {case}: expected 400 InvalidArgumentException, got {status} {refused}"
            );
            assert_eq!(
                error_message(&refused),
                format!(
                    "The {member} '{unknown}' that you would like to update doesn't exist, \
                     please choose correct {member} to update.",
                    member = kind.id_member,
                ),
                "case {case}: expected the refusal to name the member and the id it resolved \
                 nothing for, got {refused}"
            );
            assert_eq!(
                describe_application(&router, &case, kind.name).await,
                before,
                "case {case}: a refused update writes nothing"
            );
        }
    }
}

/// An `UpdateApplication` body whose one entry addresses an element of the kind `id_member`
/// names by `id`, carrying beside it the one value that entry would change.
fn update_addressing(name: &str, id_member: &str, id: &str) -> Value {
    let mut body = json!({
        "ApplicationName": name,
        "CurrentApplicationVersionId": INITIAL_VERSION_ID,
    });
    match id_member {
        "CloudWatchLoggingOptionId" => {
            body["CloudWatchLoggingOptionUpdates"] = json!([{
                "CloudWatchLoggingOptionId": id,
                "LogStreamARNUpdate": stream(name, "nowhere"),
            }]);
        }
        "InputId" => {
            body["ApplicationConfigurationUpdate"] = json!({
                "SqlApplicationConfigurationUpdate": {
                    "InputUpdates": [{
                        "InputId": id,
                        "InputParallelismUpdate": {"CountUpdate": 2},
                    }]
                }
            });
        }
        "OutputId" => {
            body["ApplicationConfigurationUpdate"] = json!({
                "SqlApplicationConfigurationUpdate": {
                    "OutputUpdates": [{"OutputId": id, "NameUpdate": "RENAMED"}]
                }
            });
        }
        "ReferenceId" => {
            body["ApplicationConfigurationUpdate"] = json!({
                "SqlApplicationConfigurationUpdate": {
                    "ReferenceDataSourceUpdates": [{
                        "ReferenceId": id,
                        "TableNameUpdate": "RENAMED",
                    }]
                }
            });
        }
        "VpcConfigurationId" => {
            body["ApplicationConfigurationUpdate"] = json!({
                "VpcConfigurationUpdates": [{
                    "VpcConfigurationId": id,
                    "SecurityGroupIdUpdates": ["sg-99998888"],
                }]
            });
        }
        other => panic!("the table names no element kind carrying {other:?}"),
    }
    body
}
