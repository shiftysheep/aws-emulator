// SPDX-License-Identifier: CC0-1.0

//! WHICH INSTANT a start that has to await a cross-service read judges the clock by,
//! end to end over the wire.
//!
//! THE RULE UNDER TEST: an operation that stores a record reads its clock at the moment
//! it stores that record — after every cross-service read it awaits first — so
//! everything that instant decides is decided as of the store: the state the clock
//! already owes the resources the request names, how many jobs of the family the service
//! is still working on, and the instants the new record's own transitions fall due at. A
//! transition that falls due WHILE the request is awaiting that read has therefore
//! fallen due before the record is stored: the resource it belongs to is usable, the
//! slot it held is free, and the stored record's own transitions are all still ahead of
//! the caller that reads it straight back.
//!
//! This suite holds that read open on purpose. The emulator's own Amazon S3 is mounted
//! beside the service, the way the assembled emulator runs them, with the one read a
//! start awaits — the `HeadObject` a job's `Media` location is resolved with — answered
//! only after [`MEDIA_HOP`], which is longer than every transition span this crate
//! stamps. A start whose media is an `http(s)` location is resolved against no object
//! store at all, so the very same request through the very same emulator is the fast
//! counter-case, and the two differ in nothing but how long the service had to wait for
//! the answer.
//!
//! The rule is asserted over tables spanning what it generalises over: which start
//! operation awaits the read (all four of them), which decision the instant feeds (a
//! named resource's state, the family's concurrency count, the record's own transition
//! instants), which family of named resource carries that state (a custom vocabulary's
//! `VocabularyState`, a custom language model's `ModelStatus`) and which member path
//! names it (the job's own settings and the per-language `LanguageIdSettings` entry).
//!
//! NOTHING here turns on how fast this host runs. The one span these tests need to pass
//! is the store's own answering delay ([`MEDIA_HOP`]), which the fixture itself holds the
//! read open for and which is longer than every transition span this crate stamps, so a
//! transition falling due inside it is a fact of the fixture rather than a race. Every
//! other premise — a resource still being processed, a family sitting at its ceiling, a
//! job still being worked on — is HELD on the records themselves, where the instant it is
//! due at is stored (`crate::transcription_jobs`'s `hold_jobs_in_flight` and its
//! siblings), and every wait for a transition to be reported looks again until it is
//! (that module's `Waiting`). That a start really awaited the slow read is read off the
//! store, as the number of slow reads it answered, rather than timed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_transcribe_transcribe::state;
use smithy_server_runtime::{ErasedServiceDefinition, MultiServiceRouter, Service};

use crate::media_object_resolution::{
    call, given_object, given_output_buckets, BUCKET, MEDIA_BYTES, MEDICAL_OUTPUT_BUCKET,
    SCRIBE_OUTPUT_BUCKET, STAGED_KEYS,
};
use crate::transcription_jobs::{
    hold_jobs_in_flight, hold_language_model_training, hold_pending_vocabulary_builds,
    jobs_in_flight, release_held_job_completions, Reply, Waiting,
};

/// How long this suite's object store takes to answer the one read a job start awaits.
///
/// The store's own answering delay, not a wait for anything: it is what holds a start's
/// cross-service read open across a transition span, which is the premise of the whole
/// suite. Held open with `std::thread::sleep`, since the workspace enables tokio's
/// `macros`, `rt` and `rt-multi-thread` features only, so `tokio::time::sleep` is not
/// available here.
const MEDIA_HOP: Duration = Duration::from_millis(800);

// Longer than every transition span this crate stamps, so a transition that falls due
// while a start is awaiting the media read has fallen due before that start's record is
// stored — which is the whole point of holding the read open.
const _: () = assert!(MEDIA_HOP.as_millis() > state::JOB_TRANSITION_DELAY.as_millis());
const _: () = assert!(MEDIA_HOP.as_millis() > state::VOCABULARY_TRANSITION_DELAY.as_millis());
const _: () = assert!(MEDIA_HOP.as_millis() > state::MODEL_TRANSITION_DELAY.as_millis());

/// A media location no object store is ever asked about: an `http(s)` URI naming a host
/// rather than an object, which a start resolves against nothing and answers without
/// waiting. The fast counter-case to [`staged_media`].
const FAST_MEDIA: &str = "https://example.invalid/media/clip.mp4";

/// An IAM role ARN of the form `DataAccessRoleArn` is modelled to accept, for the
/// requests that model one `@required` and for a custom language model's input data.
const ROLE_ARN: &str = "arn:aws:iam::111122223333:role/TranscribeAccess";

/// The status a job of every family of this service is in while the service is still
/// working on it.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The status a job of every family of this service reaches once its processing span has
/// elapsed and nothing was wrong with its media.
const COMPLETED: &str = "COMPLETED";

/// This emulator's own Amazon S3 with the one read a job start awaits made SLOW: it
/// answers the `HeadObject` a start resolves its `Media` location with only after
/// [`MEDIA_HOP`], and every other request — the HEAD of a BUCKET a start's output is
/// directed into included — at full speed, so a suite can stage objects and let builds
/// read them cheaply while still holding one start's cross-service read open across a
/// transition span.
struct SlowObjectStore {
    inner: service_com_amazonaws_s3_amazons3::EmulatedService<engine::InMemoryEngine>,
    /// How many of those slow reads this store has answered, counted where the delay is.
    ///
    /// What makes "this start awaited the slow read" a fact a test can READ rather than
    /// time: a start that resolved its media against this store leaves this count one
    /// higher, on a host of any speed.
    slow_reads: Arc<AtomicUsize>,
}

impl Service for SlowObjectStore {
    fn definition(&self) -> &dyn ErasedServiceDefinition {
        self.inner.definition()
    }

    fn can_handle(&self, parts: &http::request::Parts) -> bool {
        if !self.inner.can_handle(parts) {
            return false;
        }
        // The wait sits where the store CLAIMS the request — one point, reached once
        // per request and before its handler runs — and only for the request the media
        // read makes, a HEAD of an OBJECT (a path-style address carrying a key under its
        // bucket), so staging an object, the reads a build makes and the HEAD of a bucket
        // a start's output is directed into all stay fast. A blocking sleep is what the
        // caller sees: the call is in-process, so the start handler awaiting the answer is
        // simply not answered until it is over.
        let addresses_an_object = parts
            .uri
            .path()
            .trim_start_matches('/')
            .split_once('/')
            .is_some_and(|(_, key)| !key.is_empty());
        if parts.method == http::Method::HEAD && addresses_an_object {
            self.slow_reads.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(MEDIA_HOP);
        }
        true
    }
}

/// One emulator of this suite, with everything a test needs to HOLD a premise instead of
/// racing it: the router every call goes through, the engine both services are mounted on
/// — which is where the instant a clock-owed transition falls due is stored — and the
/// count of slow media reads the store above has answered.
struct Mounted {
    router: Arc<MultiServiceRouter>,
    engine: Arc<engine::InMemoryEngine>,
    slow_reads: Arc<AtomicUsize>,
}

impl Mounted {
    /// One emulator: transcribe and the slow object store above on a single shared engine
    /// behind the production router.
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let slow_reads = Arc::new(AtomicUsize::new(0));
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_transcribe_transcribe::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(SlowObjectStore {
            inner: service_com_amazonaws_s3_amazons3::EmulatedService::new(Arc::clone(&engine)),
            slow_reads: Arc::clone(&slow_reads),
        });
        Self {
            router: Arc::new(router),
            engine,
            slow_reads,
        }
    }

    /// The same emulator with the media every row below names already stored, which is
    /// the upload a caller performs before a start names the location, and with the
    /// buckets those rows direct their output into created.
    async fn with_staged_media() -> Self {
        let mounted = Self::new();
        for key in STAGED_KEYS {
            given_object(&mounted.router, BUCKET, key, MEDIA_BYTES).await;
        }
        given_output_buckets(&mounted.router).await;
        mounted
    }

    /// How many slow media reads this emulator's store has answered so far.
    fn slow_reads(&self) -> usize {
        self.slow_reads.load(Ordering::SeqCst)
    }
}

/// Assert that the start made since the store had answered `before` slow reads awaited
/// one of them.
///
/// The premise every row of this suite rests on, taken from the store's own count rather
/// than from the clock: a start that resolved its media against this store cannot have
/// been answered before that read was, so the count says the start awaited it whatever
/// speed this host runs at — where a measured elapsed span would only say how fast the
/// host is.
fn awaited_the_media_read(case: &str, mounted: &Mounted, before: usize) {
    let answered = mounted.slow_reads();
    assert_eq!(
        answered,
        before + 1,
        "case {case:?}: the start must have awaited the one slow media read this store \
         holds open; the store had answered {before} of them before it and {answered} after"
    );
}

/// How far below the instant it was stamped at a reported instant is still allowed to
/// fall: the millisecond resolution these members carry (`smithy_query(query="doc",
/// shape="TranscriptionJob", member="CreationTime")`), plus room for the adjustments the
/// wall clock the service stamps from is subject to while the read below is held open.
///
/// It is nowhere near the [`MEDIA_HOP`] a start that read its clock before the media read
/// would fall short by, so it costs that start no detection — it only keeps the bound off
/// the resolution's own edge.
const REPORTED_SLACK: Duration = Duration::from_millis(50);

/// `instant` as the epoch seconds this service's projections report an instant as.
fn epoch_seconds(instant: SystemTime) -> f64 {
    instant
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_secs_f64()
}

/// Assert that every instant the started `job` reports was stamped after the slow media
/// read the start awaited, for a start made no earlier than `requested_at`.
///
/// This is the rule itself, in the form a caller can see: the clock the record's instants
/// — and so the instants its transitions fall due at — come from was read at the STORE,
/// after that read, and not at the older instant the request arrived at. A one-sided
/// bound on a value the SERVICE stamps, measured from an instant taken before the request
/// was made: a slower host only pushes the stamped value further past the bound, so this
/// holds on a host of any speed, while a start that read its clock before the media read
/// fails it by the whole [`MEDIA_HOP`].
fn stamped_after_the_media_read(case: &str, job: &Value, requested_at: SystemTime) {
    let earliest = epoch_seconds(requested_at + MEDIA_HOP) - REPORTED_SLACK.as_secs_f64();
    for member in ["CreationTime", "StartTime"] {
        let reported = job[member].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: expected a {member} on the started job, got {job:?}")
        });
        assert!(
            reported >= earliest,
            "case {case:?}: {member} must be stamped from the clock read at the store, after \
             the media read the start awaited — so no earlier than {earliest} epoch seconds \
             — got {reported}"
        );
    }
}

/// A media location the object store above HOLDS, so a start naming it waits out
/// [`MEDIA_HOP`] for the answer. One of the staged keys per row, so no row is pinned to
/// one location.
fn staged_media(row: usize) -> String {
    format!("s3://{BUCKET}/{}", STAGED_KEYS[row % STAGED_KEYS.len()])
}

/// A family of resource a job's settings can NAME whose records carry a processing
/// member the clock moves: a start may apply such a resource only once that processing
/// has finished successfully, and a create leaves it in its non-terminal value until the
/// transition its family's own span owes it falls due.
#[derive(Debug, Clone, Copy)]
enum Reference {
    /// A custom vocabulary built from the terms the create LISTS: `PENDING` until its
    /// build falls due one `state::VOCABULARY_TRANSITION_DELAY` later, then `READY`.
    Vocabulary,
    /// A custom language model: `IN_PROGRESS` until its training falls due one
    /// `state::MODEL_TRANSITION_DELAY` later, then `COMPLETED`.
    LanguageModel,
}

impl Reference {
    /// Create the resource of this family named `name`.
    async fn create(&self, mounted: &Mounted, name: &str, case: &str) {
        match self {
            Self::Vocabulary => {
                call(
                    &mounted.router,
                    "CreateVocabulary",
                    json!({
                        "VocabularyName": name,
                        "LanguageCode": "en-US",
                        "Phrases": ["Aardvark", "Transcribe"]
                    }),
                )
                .await
                .ok(case);
            }
            Self::LanguageModel => {
                // "Here's an example URI path: s3://DOC-EXAMPLE-BUCKET/\
                // my-model-training-data/" (the model's doc for
                // `InputDataConfig$S3Uri`): the training data is a PREFIX holding
                // files, and what the training run establishes is that the prefix holds
                // any — a listing, which this store answers at full speed.
                let prefix = format!("training/{name}/");
                given_object(
                    &mounted.router,
                    BUCKET,
                    &format!("{prefix}corpus.txt"),
                    MEDIA_BYTES,
                )
                .await;
                call(
                    &mounted.router,
                    "CreateLanguageModel",
                    json!({
                        "ModelName": name,
                        "LanguageCode": "en-US",
                        "BaseModelName": "WideBand",
                        "InputDataConfig": {
                            "S3Uri": format!("s3://{BUCKET}/{prefix}"),
                            "DataAccessRoleArn": ROLE_ARN
                        }
                    }),
                )
                .await
                .ok(case);
            }
        }
    }

    /// Hold the processing of every resource of this family this emulator has not
    /// finished yet out of reach.
    ///
    /// The processing a create starts is due at an instant stored on the record
    /// (`state::VOCABULARY_TRANSITION_DELAY`, `state::MODEL_TRANSITION_DELAY`), so a
    /// premise that the resource is still being processed is held by moving that instant
    /// (`crate::transcription_jobs`'s `hold_pending_vocabulary_builds` and
    /// `hold_language_model_training`) rather than by the host reaching the next call
    /// inside that span. WHICH state the processing settles in was decided when the
    /// create read its terms, so holding it decides nothing.
    fn hold_processing(&self, mounted: &Mounted) {
        match self {
            Self::Vocabulary => hold_pending_vocabulary_builds(&mounted.engine),
            Self::LanguageModel => hold_language_model_training(&mounted.engine),
        }
    }

    /// The value of that processing member this family's own reader reports for `name`.
    async fn state_of(&self, mounted: &Mounted, name: &str, case: &str) -> String {
        match self {
            Self::Vocabulary => {
                let read = call(
                    &mounted.router,
                    "GetVocabulary",
                    json!({"VocabularyName": name}),
                )
                .await;
                read.member(case, "VocabularyState")
            }
            Self::LanguageModel => {
                let read = call(
                    &mounted.router,
                    "DescribeLanguageModel",
                    json!({"ModelName": name}),
                )
                .await;
                read.ok(case)["LanguageModel"]["ModelStatus"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: expected a ModelStatus, got {:?}", read.body)
                    })
                    .to_string()
            }
        }
    }

    /// The value of that processing member the resource carries while the clock still
    /// owes it its transition — the one value a start may NOT apply it in.
    fn unfinished(&self) -> &'static str {
        match self {
            Self::Vocabulary => "PENDING",
            Self::LanguageModel => IN_PROGRESS,
        }
    }
}

/// One start operation, one member path of it that names a resource whose state the
/// clock moves, and the family that resource belongs to.
struct NamedReference {
    case: &'static str,
    reference: Reference,
    start: &'static str,
    /// The start request for the job named first, applying the resource named second,
    /// with the media named third.
    request: fn(&str, &str, &str) -> Value,
    /// The operation that reads a job of this family back, and the member it names the
    /// job by.
    read: &'static str,
    name_member: &'static str,
}

/// Every start operation that both awaits the media read and can name a resource whose
/// state the clock moves, through each member path that names one: the job's own
/// settings and the per-language `LanguageIdSettings` entry
/// (`smithy_query(query="shape", shape="Settings,ModelSettings,\
/// CallAnalyticsJobSettings,LanguageIdSettings,MedicalScribeSettings")`).
///
/// `StartMedicalScribeJob` is the counter-row: that sibling start already read its clock
/// after the media read, so the rule is asserted where it was broken and where it was
/// not, through one table.
fn named_references() -> Vec<NamedReference> {
    vec![
        NamedReference {
            case: "StartTranscriptionJob Settings.VocabularyName",
            reference: Reference::Vocabulary,
            start: "StartTranscriptionJob",
            request: |job, reference, media| {
                json!({
                    "TranscriptionJobName": job,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": media},
                    "Settings": {"VocabularyName": reference}
                })
            },
            read: "GetTranscriptionJob",
            name_member: "TranscriptionJobName",
        },
        NamedReference {
            case: "StartTranscriptionJob LanguageIdSettings[en-US].VocabularyName",
            reference: Reference::Vocabulary,
            start: "StartTranscriptionJob",
            request: |job, reference, media| {
                json!({
                    "TranscriptionJobName": job,
                    "IdentifyLanguage": true,
                    "Media": {"MediaFileUri": media},
                    "LanguageIdSettings": {"en-US": {"VocabularyName": reference}}
                })
            },
            read: "GetTranscriptionJob",
            name_member: "TranscriptionJobName",
        },
        NamedReference {
            case: "StartTranscriptionJob ModelSettings.LanguageModelName",
            reference: Reference::LanguageModel,
            start: "StartTranscriptionJob",
            request: |job, reference, media| {
                json!({
                    "TranscriptionJobName": job,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": media},
                    "ModelSettings": {"LanguageModelName": reference}
                })
            },
            read: "GetTranscriptionJob",
            name_member: "TranscriptionJobName",
        },
        NamedReference {
            case: "StartCallAnalyticsJob Settings.VocabularyName",
            reference: Reference::Vocabulary,
            start: "StartCallAnalyticsJob",
            request: |job, reference, media| {
                json!({
                    "CallAnalyticsJobName": job,
                    "Media": {"MediaFileUri": media},
                    "Settings": {"VocabularyName": reference}
                })
            },
            read: "GetCallAnalyticsJob",
            name_member: "CallAnalyticsJobName",
        },
        NamedReference {
            case: "StartCallAnalyticsJob Settings.LanguageIdSettings[en-GB].LanguageModelName",
            reference: Reference::LanguageModel,
            start: "StartCallAnalyticsJob",
            request: |job, reference, media| {
                json!({
                    "CallAnalyticsJobName": job,
                    "Media": {"MediaFileUri": media},
                    "Settings": {
                        "LanguageOptions": ["en-GB", "en-AU"],
                        "LanguageIdSettings": {"en-GB": {"LanguageModelName": reference}}
                    }
                })
            },
            read: "GetCallAnalyticsJob",
            name_member: "CallAnalyticsJobName",
        },
        NamedReference {
            case: "StartMedicalScribeJob Settings.VocabularyName",
            reference: Reference::Vocabulary,
            start: "StartMedicalScribeJob",
            request: |job, reference, media| {
                json!({
                    "MedicalScribeJobName": job,
                    "Media": {"MediaFileUri": media},
                    "OutputBucketName": SCRIBE_OUTPUT_BUCKET,
                    "DataAccessRoleArn": ROLE_ARN,
                    "Settings": {
                        "ShowSpeakerLabels": true,
                        "MaxSpeakerLabels": 2,
                        "VocabularyName": reference
                    }
                })
            },
            read: "GetMedicalScribeJob",
            name_member: "MedicalScribeJobName",
        },
    ]
}

/// One job family: how a job of it is started and read back, and where its name and its
/// status live on the wire.
struct Family {
    case: &'static str,
    start: &'static str,
    get: &'static str,
    /// The member both the start request and the read request carry the job name in.
    name_member: &'static str,
    /// The member of the read response the job's projection sits under.
    job_member: &'static str,
    /// The member of that projection carrying the job's `*JobStatus`.
    status_member: &'static str,
    /// How many jobs of this family the service processes at a time in one Region.
    ceiling: usize,
    /// A start request for the job named first, with the media named second. It opts
    /// into no queue, so at the ceiling it is refused rather than parked.
    request: fn(&str, &str) -> Value,
}

/// Every job family of this service, each started through the operation that awaits the
/// media read.
fn families() -> Vec<Family> {
    vec![
        Family {
            case: "batch transcription jobs",
            start: "StartTranscriptionJob",
            get: "GetTranscriptionJob",
            name_member: "TranscriptionJobName",
            job_member: "TranscriptionJob",
            status_member: "TranscriptionJobStatus",
            ceiling: state::MAX_CONCURRENT_TRANSCRIPTION_JOBS,
            request: |job, media| {
                json!({
                    "TranscriptionJobName": job,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": media}
                })
            },
        },
        Family {
            case: "medical transcription jobs",
            start: "StartMedicalTranscriptionJob",
            get: "GetMedicalTranscriptionJob",
            name_member: "MedicalTranscriptionJobName",
            job_member: "MedicalTranscriptionJob",
            status_member: "TranscriptionJobStatus",
            ceiling: state::MAX_CONCURRENT_MEDICAL_TRANSCRIPTION_JOBS,
            request: |job, media| {
                json!({
                    "MedicalTranscriptionJobName": job,
                    "LanguageCode": "en-US",
                    "Media": {"MediaFileUri": media},
                    "OutputBucketName": MEDICAL_OUTPUT_BUCKET,
                    "Specialty": "PRIMARYCARE",
                    "Type": "DICTATION"
                })
            },
        },
        Family {
            case: "Call Analytics jobs",
            start: "StartCallAnalyticsJob",
            get: "GetCallAnalyticsJob",
            name_member: "CallAnalyticsJobName",
            job_member: "CallAnalyticsJob",
            status_member: "CallAnalyticsJobStatus",
            ceiling: state::MAX_CONCURRENT_CALL_ANALYTICS_JOBS,
            request: |job, media| {
                json!({
                    "CallAnalyticsJobName": job,
                    "Media": {"MediaFileUri": media}
                })
            },
        },
        Family {
            case: "Medical Scribe jobs",
            start: "StartMedicalScribeJob",
            get: "GetMedicalScribeJob",
            name_member: "MedicalScribeJobName",
            job_member: "MedicalScribeJob",
            status_member: "MedicalScribeJobStatus",
            ceiling: state::MAX_CONCURRENT_MEDICAL_SCRIBE_JOBS,
            request: |job, media| {
                json!({
                    "MedicalScribeJobName": job,
                    "Media": {"MediaFileUri": media},
                    "OutputBucketName": SCRIBE_OUTPUT_BUCKET,
                    "DataAccessRoleArn": ROLE_ARN,
                    "Settings": {"ShowSpeakerLabels": true, "MaxSpeakerLabels": 30}
                })
            },
        },
    ]
}

impl Family {
    /// Start one job of this family, named `name`, with the media at `media`.
    async fn start_job(&self, emulator: &MultiServiceRouter, name: &str, media: &str) -> Reply {
        call(emulator, self.start, (self.request)(name, media)).await
    }

    /// The status this family's own reader reports for the job named `name`.
    async fn status_of(&self, emulator: &MultiServiceRouter, name: &str) -> String {
        let case = format!("{}: reading {name} back", self.case);
        let reply = call(emulator, self.get, json!({self.name_member: name})).await;
        let body = reply.ok(&case);
        body.get(self.job_member)
            .and_then(|job| job.get(self.status_member))
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a {} in the answer, got {body:?}",
                    self.status_member
                )
            })
            .to_string()
    }

    /// Whether the job named `name` reports a completion instant yet.
    async fn has_completion_time(&self, emulator: &MultiServiceRouter, name: &str) -> bool {
        let case = format!("{}: reading {name} back", self.case);
        let reply = call(emulator, self.get, json!({self.name_member: name})).await;
        !reply.ok(&case)[self.job_member]["CompletionTime"].is_null()
    }

    /// Poll this family's own reader until the job named `name` has left the status the
    /// service works on it in, and answer the status it settled in.
    ///
    /// Waits for the CONDITION — the transition having been materialised — through the
    /// harness's one poll-until loop (`crate::transcription_jobs`'s `Waiting`), so a
    /// loaded host only makes this look more times instead of failing, and a host that
    /// finds it on the first look pays nothing.
    async fn settled_status(
        &self,
        emulator: &MultiServiceRouter,
        name: &str,
        case: &str,
    ) -> String {
        let waiting = Waiting::start();
        loop {
            let status = self.status_of(emulator, name).await;
            if status != IN_PROGRESS {
                return status;
            }
            assert!(
                waiting.look_again(),
                "case {case:?}: {} never reported the transition the clock owed {name:?}, \
                 which is due",
                self.get
            );
        }
    }
}

/// A resource whose clock-owed transition fell due WHILE the start was awaiting the
/// media read is one the job may apply: the state the start is judged against is the one
/// the clock owes the resource at the moment the record is stored, not at the moment the
/// request arrived.
///
/// The fast counter-case through the same member path is the control: the same start,
/// resolving a media location no object store is asked about, is judged while the
/// resource is still being built and is refused. That control's premise is HELD on the
/// resource's own record ([`Reference::hold_processing`]) rather than raced, so it meets
/// a resource that really is still being processed however loaded this host is; the
/// served case leaves its own resource unheld, since what makes that one usable is the
/// transition its span owes it falling due inside the longer [`MEDIA_HOP`].
#[tokio::test]
async fn a_reference_whose_transition_fell_due_during_the_media_read_is_applied() {
    for (row, named) in named_references().into_iter().enumerate() {
        // A fresh emulator per row, so a resource one row built cannot be what makes
        // the next row's start succeed.
        let mounted = Mounted::with_staged_media().await;
        let case = named.case;

        // The control starts from a resource the clock still owes its transition, read
        // back through that family's own reader rather than assumed.
        let held = format!("held-reference-{row}");
        named.reference.create(&mounted, &held, case).await;
        named.reference.hold_processing(&mounted);
        let unfinished = named.reference.state_of(&mounted, &held, case).await;
        assert_eq!(
            unfinished,
            named.reference.unfinished(),
            "case {case:?}: a just-created {:?} must still be being processed, got \
             {unfinished:?}",
            named.reference
        );

        // The control: nothing is awaited for an `http(s)` media location, so this
        // start is judged while that processing is still running and is refused.
        let refused_job = format!("fast-{row}");
        let refused = call(
            &mounted.router,
            named.start,
            (named.request)(&refused_job, &held, FAST_MEDIA),
        )
        .await;
        refused.refused(case, 400, "BadRequestException");
        call(
            &mounted.router,
            named.read,
            json!({named.name_member: &refused_job}),
        )
        .await
        .refused(case, 400, "BadRequestException");

        // The same start, differing only in that its media is an object this suite's
        // store answers for slowly and that the resource it applies is one nothing
        // holds: that resource's transition is due one span of its own family — shorter
        // than [`MEDIA_HOP`] — after its create, so it falls due during the read, and by
        // the time the record is stored the resource is usable and the start is served.
        let reference = format!("reference-{row}");
        named.reference.create(&mounted, &reference, case).await;
        let job = format!("slow-{row}");
        let reads_before = mounted.slow_reads();
        let served = call(
            &mounted.router,
            named.start,
            (named.request)(&job, &reference, &staged_media(row)),
        )
        .await;
        awaited_the_media_read(case, &mounted, reads_before);
        served.ok(case);
        call(&mounted.router, named.read, json!({named.name_member: &job}))
            .await
            .ok(case);
    }
}

/// A job stored after a slow media read still OWES its transitions: the instants they
/// fall due at are stamped from the moment the record is stored, so the caller that
/// reads it straight back still observes the non-terminal status — which is what the
/// span the service stamps exists to make observable — and the terminal one only once
/// that span has elapsed.
#[tokio::test]
async fn a_job_stored_after_a_slow_media_read_still_owes_its_transitions() {
    for (row, family) in families().into_iter().enumerate() {
        let mounted = Mounted::with_staged_media().await;
        let case = family.case;
        let job = format!("slow-media-{row}");

        // Taken BEFORE the request, so the instants the service stamps on the record can
        // be bounded from it: the store is reached only once the media read has been
        // answered, so a record stamped at the store carries instants at least one
        // [`MEDIA_HOP`] past this one.
        let requested_at = SystemTime::now();
        let reads_before = mounted.slow_reads();
        let started = family
            .start_job(&mounted.router, &job, &staged_media(row))
            .await;
        awaited_the_media_read(case, &mounted, reads_before);

        let answered = started.ok(case)[family.job_member].clone();
        assert_eq!(
            answered[family.status_member],
            json!(IN_PROGRESS),
            "case {case:?}: the start must answer the status the job is in, got {answered:?}"
        );
        // The rule itself: the record's instants — and so the instants its transitions
        // fall due at — come from the clock read at the store, after the media read, and
        // not from the older one the request arrived at. Everything they decide is
        // therefore still ahead of the caller that reads the record straight back.
        stamped_after_the_media_read(case, &answered, requested_at);

        // Read straight back, with the premise that read rests on — a job the service is
        // still working on — held on the record itself, where the instant its completion
        // falls due is stored, so what the read meets is the state a fast host meets
        // rather than whatever this host got through the call in.
        hold_jobs_in_flight(&mounted.engine);
        let status = family.status_of(&mounted.router, &job).await;
        assert_eq!(
            status, IN_PROGRESS,
            "case {case:?}: a job read back straight after the start must still be \
             processing, got {status:?}"
        );
        assert!(
            !family.has_completion_time(&mounted.router, &job).await,
            "case {case:?}: a job that has not completed reports no CompletionTime"
        );

        // Nothing sleeps inside the service and nothing sleeps for the span here: the
        // transition is due at an instant stored on the record, so the test makes it due
        // and looks again until a read reports the transition the clock then owed.
        release_held_job_completions(&mounted.engine);
        let settled = family.settled_status(&mounted.router, &job, case).await;
        assert_eq!(
            settled, COMPLETED,
            "case {case:?}: the job must read back {COMPLETED} once its span elapsed, got \
             {settled:?}"
        );
        assert!(
            family.has_completion_time(&mounted.router, &job).await,
            "case {case:?}: a completed job reports when it completed"
        );
    }
}

/// A concurrency slot the clock released WHILE the start was awaiting the media read is
/// a free slot: the jobs counted against the family's ceiling are the ones it is still
/// working on at the moment the record is stored, so a start whose media read outlasted
/// the jobs holding every slot is served rather than refused the quota error.
///
/// The control is the same start through a media location no object store is asked
/// about, against a family whose ceiling is HELD full: judged while those jobs are all
/// still in flight, it IS refused. The served case leaves its own fill unheld, because
/// what frees those slots is each fill job's completion falling due one
/// `state::JOB_TRANSITION_DELAY` after it was started — inside the longer [`MEDIA_HOP`]
/// the start then spends awaiting its media, whatever speed this host runs at.
#[tokio::test]
async fn a_slot_released_during_the_media_read_is_free() {
    for (row, family) in families().into_iter().enumerate() {
        let case = family.case;

        // The control, on an emulator of its own: every slot of this family taken by a
        // job held in flight as it is started, so the start below is judged against a
        // family that really is at its ceiling rather than against however much of a
        // fill this host got through inside one processing span. The fill names an
        // `http(s)` media location, so no fill start waits for the store, and the loop
        // runs until the SERVICE counts the ceiling's worth of jobs in flight.
        let mounted = Mounted::with_staged_media().await;
        let mut index = 0;
        while jobs_in_flight(&mounted.engine) < family.ceiling {
            family
                .start_job(&mounted.router, &format!("fill-{index}"), FAST_MEDIA)
                .await
                .ok_status(&format!("{case}: job {index} of the ceiling"), 200);
            hold_jobs_in_flight(&mounted.engine);
            index += 1;
        }
        family
            .start_job(&mounted.router, "ceiling-probe-fast", FAST_MEDIA)
            .await
            .refused(case, 400, "LimitExceededException");

        // The same start whose media the store answers for slowly, on a fresh emulator
        // whose fill nothing holds: every slot the fill took falls free during that
        // read, so the job is admitted and processing.
        let mounted = Mounted::with_staged_media().await;
        for index in 0..family.ceiling {
            family
                .start_job(&mounted.router, &format!("fill-{index}"), FAST_MEDIA)
                .await
                .ok_status(&format!("{case}: job {index} of the ceiling"), 200);
        }

        let job = "ceiling-probe-slow";
        let reads_before = mounted.slow_reads();
        let served = family.start_job(&mounted.router, job, &staged_media(row)).await;
        awaited_the_media_read(case, &mounted, reads_before);
        served.ok(case);
        // The admitted job's own completion is held while it is read, for the same
        // reason the read above holds one: what this asserts is the status the start
        // stored, not how much of its span this host spent reaching the read.
        hold_jobs_in_flight(&mounted.engine);
        let status = family.status_of(&mounted.router, job).await;
        assert_eq!(
            status, IN_PROGRESS,
            "case {case:?}: the admitted job must be processing, not waiting, got {status:?}"
        );
    }
}
