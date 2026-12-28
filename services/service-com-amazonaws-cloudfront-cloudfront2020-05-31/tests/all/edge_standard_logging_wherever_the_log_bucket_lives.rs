// SPDX-License-Identifier: CC0-1.0

//! STANDARD LOGGING to a log bucket that does not live where its address points — on an emulator
//! that VERIFIES request signatures, which is how it serves traffic.
//!
//! RULE: the bucket a `LoggingConfig$Bucket` names is the bucket of that NAME, which is global to
//! Amazon S3, so every served viewer request's access-log file is delivered into THAT bucket
//! wherever it lives — however the address was written. `Bucket` is "the Amazon S3 bucket to
//! store the access logs in, for example, `amzn-s3-demo-bucket.s3.amazonaws.com`", a form that
//! states no Region at all, and a form that states one states where a client wrote the address
//! rather than where the object store holds the bucket; so a delivery that picked a Region out of
//! that address would be addressed at an endpoint that does not serve the bucket, and Amazon S3
//! refuses a request signed for another Region than the bucket's for its authorization header
//! rather than writing anything — silently, since the viewer has already been answered.
//!
//! What this suite adds beside [`crate::edge_standard_logging_to_s3`], whose buckets all live in
//! the Region its own client addresses and whose router verifies nothing, are the two axes that
//! suite cannot see: the Region the log bucket LIVES in beside the one its address states, and a
//! router that holds every call to its signature — the one configuration in which the key pair
//! this process publishes is the pair its own in-process calls carry, and so the only one in
//! which the object store judges where the delivery was addressed. The sibling
//! [`crate::standard_logging_bucket_region`] takes the same axis to the CREATE (the refusal and
//! the log-delivery grant); neither of them says that the FILES of the served requests land in a
//! bucket living outside the Region its address named.
//!
//! The rows differ along what the rule generalises over: where the bucket lives (the Region the
//! suite's own client addresses, and another one) and which Region its address states (none, the
//! one it lives in, and a third). Every row serves the same two viewer requests — a key the
//! origin holds and one it does not — so what is asserted is that each served request left one
//! file in that bucket, under the configured prefix, carrying that request's own path and the
//! status the viewer was answered.

use std::io::Read;

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    answered, Answer, API_VERSION, DEPLOYED, HOST, POLL_INTERVAL, READY_DEADLINE,
};
use crate::edge_signed_access::{view, CACHING_DISABLED};
use crate::standard_logging_bucket::{Emulator, Ownership, OTHER_REGION, REGION};
use crate::standard_logging_bucket_region::signed_request;

/// The bucket the origin object lives in, the object the viewer asks for, and its bytes.
const ORIGIN_BUCKET: &str = "logging-region-origin";
/// See [`ORIGIN_BUCKET`].
const OBJECT_KEY: &str = "index.html";
/// See [`ORIGIN_BUCKET`].
const OBJECT_BODY: &str = "<html>the logged object</html>";

/// A key the origin bucket does NOT hold, so the second request of each row is answered an error
/// — a request the edge served, and therefore logged, like any other.
const ABSENT_KEY: &str = "no-such-page.html";

/// `LoggingConfig$Prefix` every row configures: "an optional string that you want CloudFront to
/// prefix to the access log filenames for this distribution" — and so the key prefix the
/// delivered files sit under.
const PREFIX: &str = "cf-logs/";

/// The two header lines of the file format and the delimiter its records use.
const VERSION_LINE: &str = "#Version: 1.0";
const FIELDS_PREFIX: &str = "#Fields: ";
const FIELD_DELIMITER: char = '\t';
const FIELD_NAME_DELIMITER: char = ' ';

/// One row: a log bucket, the Region it LIVES in, and the Region its address states.
struct Row {
    case: &'static str,
    bucket: &'static str,
    /// The `LocationConstraint` the bucket is created with — the Region it lives in.
    lives_in: &'static str,
    /// The Region the bucket's endpoint host addresses, or `None` for the region-less global
    /// host form (`<bucket>.s3.amazonaws.com`), which addresses none.
    host_region: Option<&'static str>,
}

impl Row {
    /// `LoggingConfig$Bucket` for this row: the bucket's endpoint host.
    fn logging_host(&self) -> String {
        match self.host_region {
            Some(region) => format!("{}.s3.{region}.amazonaws.com", self.bucket),
            None => format!("{}.s3.amazonaws.com", self.bucket),
        }
    }

    /// The `DistributionConfig` of this row: the origin bucket as an Amazon S3 origin, a
    /// behaviour that caches nothing (so every viewer request reaches the origin), and this
    /// row's own `Logging` element.
    fn config(&self, reference: &str) -> String {
        format!(
            "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <CallerReference>{reference}</CallerReference>\
             <Origins><Quantity>1</Quantity><Items><Origin><Id>origin-bucket</Id>\
             <DomainName>{ORIGIN_BUCKET}.s3.{REGION}.amazonaws.com</DomainName>\
             <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
             </Origin></Items></Origins>\
             <DefaultCacheBehavior><TargetOriginId>origin-bucket</TargetOriginId>\
             <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
             <CachePolicyId>{CACHING_DISABLED}</CachePolicyId></DefaultCacheBehavior>\
             <Comment>standard logging wherever the bucket lives</Comment>\
             <Logging><Enabled>true</Enabled><IncludeCookies>false</IncludeCookies>\
             <Bucket>{}</Bucket><Prefix>{PREFIX}</Prefix></Logging>\
             <Enabled>true</Enabled></DistributionConfig>",
            self.logging_host()
        )
    }
}

/// The rows.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a log bucket in the Region the suite addresses, named by the global host",
            bucket: "cf-delivery-own-region",
            lives_in: REGION,
            host_region: None,
        },
        Row {
            case: "a log bucket in another Region, named by the global host",
            bucket: "cf-delivery-other-region",
            lives_in: OTHER_REGION,
            host_region: None,
        },
        Row {
            case: "a log bucket in another Region, named by the Region it lives in",
            bucket: "cf-delivery-addressed-own",
            lives_in: OTHER_REGION,
            host_region: Some(OTHER_REGION),
        },
        Row {
            case: "a log bucket in another Region, named by a third Region",
            bucket: "cf-delivery-addressed-third",
            lives_in: OTHER_REGION,
            host_region: Some("eu-west-1"),
        },
    ]
}

/// One delivered log file, taken apart: the key it was delivered under, and the record its one
/// line states, read by field name.
struct Delivered {
    key: String,
    record: Vec<(String, String)>,
}

impl Delivered {
    /// What this file's record states for the field `name`.
    fn field(&self, name: &str) -> String {
        self.record
            .iter()
            .find_map(|(field, value)| (field == name).then(|| value.clone()))
            .unwrap_or_default()
    }
}

/// Send one SIGNED control-plane call through the verifying router, as a client of it does.
async fn signed_call(
    router: &MultiServiceRouter,
    key: &(String, String),
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Answer {
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{HOST}{path}"))
        .header("host", HOST);
    if body.is_some() {
        builder = builder.header("content-type", "application/xml");
    }
    let request = builder
        .body(body.unwrap_or_default().as_bytes().to_vec())
        .expect("a well-formed request");
    let (parts, payload) = signed_request(request, key).into_parts();
    let response = router
        .dispatch(::http::Request::from_parts(
            parts,
            ::bytes::Bytes::from(payload),
        ))
        .await;
    answered(response)
}

/// `CreateDistribution` with this row's configuration, answering `(Id, DomainName)`.
async fn created(
    emulator: &Emulator,
    key: &(String, String),
    row: &Row,
    reference: &str,
) -> (String, String) {
    let case = row.case;
    let answered = signed_call(
        &emulator.router,
        key,
        "POST",
        &format!("/{API_VERSION}/distribution"),
        Some(&row.config(reference)),
    )
    .await;
    assert_eq!(
        answered.status, 201,
        "case {case:?}: CreateDistribution answered {}: {}",
        answered.status, answered.raw
    );
    let read = |member: &str| {
        answered
            .root()
            .find_text(member)
            .unwrap_or_else(|| panic!("case {case:?}: the created distribution reports no {member}"))
            .to_string()
    };
    (read("Id"), read("DomainName"))
}

/// Look again until the distribution reports itself deployed — a configuration that has not
/// reached the edge locations serves no viewer — or the generous deadline passes.
async fn awaited_deployment(emulator: &Emulator, key: &(String, String), case: &str, id: &str) {
    let deadline = ::tokio::time::Instant::now() + READY_DEADLINE;
    loop {
        let read = signed_call(
            &emulator.router,
            key,
            "GET",
            &format!("/{API_VERSION}/distribution/{id}"),
            None,
        )
        .await;
        if read.root().find_text("Status").unwrap_or_default() == DEPLOYED {
            return;
        }
        assert!(
            ::tokio::time::Instant::now() < deadline,
            "case {case:?}: the distribution never reached {DEPLOYED}, last answer {}",
            read.raw
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The keys this row's log bucket holds, read at the endpoint of the Region it LIVES in.
async fn listed(emulator: &Emulator, row: &Row) -> Vec<String> {
    let listed = emulator
        .s3_in(row.lives_in)
        .list_objects_v2()
        .bucket(row.bucket)
        .prefix(PREFIX)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {:?}: listing {} must succeed: {error:?}",
                row.case, row.bucket
            )
        });
    listed
        .contents()
        .iter()
        .filter_map(|object| object.key())
        .map(str::to_string)
        .collect()
}

/// Every file this row's bucket holds, taken apart — once it holds at least `expected` of them,
/// or as many as it ever held within the deadline.
///
/// The wait is on the CONDITION the bucket reports, never on a span of the clock: a delivery that
/// has happened is one the listing shows.
async fn delivered(emulator: &Emulator, row: &Row, expected: usize) -> Vec<Delivered> {
    let deadline = ::tokio::time::Instant::now() + READY_DEADLINE;
    let mut keys = listed(emulator, row).await;
    while keys.len() < expected && ::tokio::time::Instant::now() < deadline {
        ::tokio::time::sleep(POLL_INTERVAL).await;
        keys = listed(emulator, row).await;
    }
    let mut files = Vec::new();
    for key in keys {
        files.push(Delivered {
            record: record_of(emulator, row, &key).await,
            key,
        });
    }
    files
}

/// The ONE record of the file at `key`, read by field name: the object is gunzipped, its header
/// lines are held to being the format's own, and the record's values are paired with the names its
/// own `#Fields` line states.
async fn record_of(emulator: &Emulator, row: &Row, key: &str) -> Vec<(String, String)> {
    let case = row.case;
    let object = emulator
        .s3_in(row.lives_in)
        .get_object()
        .bucket(row.bucket)
        .key(key)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: reading {}/{key} must succeed: {error:?}",
                row.bucket
            )
        });
    let bytes = object
        .body
        .collect()
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: reading {key} must stream: {error:?}"))
        .into_bytes();
    let mut text = String::new();
    ::flate2::read::GzDecoder::new(bytes.as_ref())
        .read_to_string(&mut text)
        .unwrap_or_else(|error| panic!("case {case:?}: {key} must be a gzip stream, got {error}"));
    let mut lines = text.lines();
    assert_eq!(
        lines.next(),
        Some(VERSION_LINE),
        "case {case:?}: {key} must state the format version first, got {text:?}"
    );
    let fields_line = lines.next().unwrap_or_default();
    assert!(
        fields_line.starts_with(FIELDS_PREFIX),
        "case {case:?}: {key} must name its fields on the second line, got {fields_line:?}"
    );
    let fields: Vec<&str> = fields_line
        .trim_start_matches(FIELDS_PREFIX)
        .split(FIELD_NAME_DELIMITER)
        .collect();
    let values: Vec<&str> = lines
        .next()
        .unwrap_or_default()
        .split(FIELD_DELIMITER)
        .collect();
    assert_eq!(
        values.len(),
        fields.len(),
        "case {case:?}: {key} must state one value per field, got {values:?} for {fields:?}"
    );
    fields
        .into_iter()
        .zip(values)
        .map(|(field, value)| (field.to_string(), value.to_string()))
        .collect()
}

/// Stand up the origin: one object every row's viewer asks for, readable by everyone, so what
/// each row is about is the LOG rather than the origin.
async fn staged_origin(emulator: &Emulator) {
    emulator
        .bucket(ORIGIN_BUCKET, Ownership::BucketOwnerPreferred)
        .await;
    emulator
        .s3()
        .put_object()
        .bucket(ORIGIN_BUCKET)
        .key(OBJECT_KEY)
        .content_type("text/html")
        .body(::aws_sdk_s3::primitives::ByteStream::from(
            OBJECT_BODY.as_bytes().to_vec(),
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("putting the origin object must succeed: {error:?}"));
    emulator
        .s3()
        .put_public_access_block()
        .bucket(ORIGIN_BUCKET)
        .public_access_block_configuration(
            ::aws_sdk_s3::types::PublicAccessBlockConfiguration::builder()
                .block_public_acls(false)
                .ignore_public_acls(false)
                .block_public_policy(false)
                .restrict_public_buckets(false)
                .build(),
        )
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("the origin's public access settings must be stored: {error:?}")
        });
    emulator
        .s3()
        .put_bucket_policy()
        .bucket(ORIGIN_BUCKET)
        .policy(format!(
            "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
             \"Principal\":\"*\",\"Action\":\"s3:GetObject\",\
             \"Resource\":\"arn:aws:s3:::{ORIGIN_BUCKET}/*\"}}]}}"
        ))
        .send()
        .await
        .unwrap_or_else(|error| panic!("the origin's policy must be stored: {error:?}"));
}

/// The whole rule, over the table.
#[tokio::test]
async fn the_log_files_of_every_served_request_land_in_the_bucket_wherever_it_lives() {
    let emulator = Emulator::verifying();
    let key = emulator
        .vended_key_pair()
        .expect("a verifying emulator vends the key pair its clients sign with");
    staged_origin(&emulator).await;

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        // The log bucket, living in this row's Region with its ACLs enabled: a configuration
        // naming a bucket whose ACLs are disabled is refused at the create, which the sibling
        // suite pins.
        emulator
            .bucket_in(
                row.bucket,
                Ownership::BucketOwnerPreferred,
                // "us-east-1" is the one Region no `LocationConstraint` may name — a create that
                // places a bucket there names none — so the row living in the suite's own Region
                // is created the way a client creates one there.
                (row.lives_in != REGION).then_some(row.lives_in),
            )
            .await;
        let (id, domain) = created(
            &emulator,
            &key,
            &row,
            &format!("logging-delivery-region-{index}"),
        )
        .await;
        awaited_deployment(&emulator, &key, case, &id).await;

        // One request the origin answers with the object, and one it answers with its own
        // error: both are requests the edge SERVED, so both are logged.
        let served = view(&emulator.router, &domain, &format!("/{OBJECT_KEY}"), &[]).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: the viewer must be served the object, got {} with {:?}",
            served.status, served.body
        );
        let absent = view(&emulator.router, &domain, &format!("/{ABSENT_KEY}"), &[]).await;
        assert_eq!(
            absent.status, 404,
            "case {case:?}: a key the origin does not hold must be answered 404, got {} with {:?}",
            absent.status, absent.body
        );

        let files = delivered(&emulator, &row, 2).await;
        assert_eq!(
            files.len(),
            2,
            "case {case:?}: expected the two served requests to leave two log files in {} \
             (addressed as {:?}), got {:?}",
            row.bucket,
            row.logging_host(),
            files.iter().map(|file| &file.key).collect::<Vec<_>>()
        );
        for file in &files {
            assert!(
                file.key.starts_with(PREFIX),
                "case {case:?}: expected the file under {PREFIX:?}, got {:?}",
                file.key
            );
            let name = file.key.rsplit('/').next().unwrap_or_default().to_string();
            assert!(
                name.starts_with(&format!("{id}.")) && name.ends_with(".gz"),
                "case {case:?}: expected a file named for the distribution, got {name:?}"
            );
        }
        // The two served requests are the two records, each carrying its own path and the
        // status the viewer was answered.
        let mut answered: Vec<(String, String)> = files
            .iter()
            .map(|file| (file.field("cs-uri-stem"), file.field("sc-status")))
            .collect();
        answered.sort();
        let mut served_requests = vec![
            (format!("/{OBJECT_KEY}"), "200".to_string()),
            (format!("/{ABSENT_KEY}"), "404".to_string()),
        ];
        served_requests.sort();
        assert_eq!(
            answered, served_requests,
            "case {case:?}: expected one record per served request, got {answered:?}"
        );
    }
}
