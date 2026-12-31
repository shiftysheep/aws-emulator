// SPDX-License-Identifier: CC0-1.0

//! The bounded, in-process DOWNLOAD of a caller-named Amazon S3 archive.
//!
//! Two creates build a resource from an archive the request names —
//! `CreateApplicationVersion$SourceBundle` and
//! `CreatePlatformVersion$PlatformDefinitionBundle` — and each has to read what
//! that archive CONTAINS to reach the verdict it reports (the pre-processing a
//! version settles in, the build a platform version settles in). The read
//! itself is the same read for both, so it is written ONCE here: the archive is
//! fetched over the in-process callback, held inside [`MAX_ARCHIVE_BYTES`] and
//! inside [`MAX_ARCHIVE_READ_SPAN`], and handed to the caller as bytes to
//! interpret — [`super::version_processing`] validates a source bundle's manifest
//! and configuration files, [`super::platform_build`] a platform definition's
//! manifest.
//!
//! The read is on the path of the create's own ANSWER, so it is bounded in TIME
//! as well as in bytes: a create reaches its verdict by reading the archive, and
//! a read that never concludes is a create that never answers and a declared
//! resource that never reaches a terminal status. Both bounds end the read with
//! no verdict rather than with a verdict nothing reached.
//!
//! The read is a read: it changes nothing a later caller sees, in this service's
//! store or in object storage. Exactly one `GetObject` per request, no loop,
//! nothing retained — the bytes are dropped once the verdict has been reached.
//!
//! Split out of [`super`], which holds the store and the existence check the
//! create performs first ([`super::archive_download_refusal`], a `HeadObject`
//! that needs no body).

use super::*;

/// How many bytes of a caller-named archive this emulator reads.
///
/// A bound on CALLER content: the archive is downloaded into this process, so
/// its size is capped rather than trusted. An archive past the cap is not read
/// at all, which is why nothing is reported as validated for it either — a
/// verdict is only ever reached by reading the files it is about.
pub const MAX_ARCHIVE_BYTES: usize = 32 * 1024 * 1024;

/// How long ONE read of a caller-named archive may take, start to finish — the
/// bound in TIME beside [`MAX_ARCHIVE_BYTES`]'s bound in bytes.
///
/// A create that builds a resource FROM an archive reaches its verdict by
/// reading that archive while it is served, so the read is on the path of the
/// answer: a read that never hands the last byte over is a create that never
/// answers, and a resource a client declared through it that never reaches a
/// terminal status. The client this service reads with is deliberately given no
/// retry, no timeout and no stalled-stream watch — the transport is in process
/// ([`s3_client`]) — so the bound is HERE, where the read is performed, and a
/// read that passes it is treated as one that learned nothing about the object
/// ([`DownloadedArchive::NotRead`]): the create concludes, reporting no verdict
/// it did not reach.
///
/// CHOSEN: far longer than an in-process hand-over of at most
/// [`MAX_ARCHIVE_BYTES`] takes, and far shorter than any client's own patience,
/// so it ends only a read that was not going to finish.
pub const MAX_ARCHIVE_READ_SPAN: Duration = Duration::from_secs(10);

/// The instant one read of a caller-named archive has to have concluded by:
/// [`MAX_ARCHIVE_READ_SPAN`] from now.
///
/// Taken ONCE per read and carried through every await that read is made of, so
/// what is bounded is the whole read rather than each of its parts — a stream
/// that hands over one byte per await is inside every per-chunk bound and past
/// this one.
pub(super) fn archive_read_deadline() -> ::tokio::time::Instant {
    ::tokio::time::Instant::now() + MAX_ARCHIVE_READ_SPAN
}

/// Await `work`, giving it until `deadline` — `None` for work that had not
/// concluded by then.
///
/// The ONE place the bound above is applied, so the existence check and the
/// download of the same archive cannot be bounded differently.
pub(super) async fn concluded_by<F: ::std::future::Future>(
    deadline: ::tokio::time::Instant,
    work: F,
) -> Option<F::Output> {
    ::tokio::time::timeout_at(deadline, work).await.ok()
}

/// How many bytes of text this emulator parses out of ONE archive, in total —
/// the second bound on caller content, applied to what is DECOMPRESSED so a
/// small archive cannot expand into this process.
pub const MAX_VALIDATED_TEXT_BYTES: usize = 4 * 1024 * 1024;

/// How deeply a YAML document out of a caller-named archive may NEST.
///
/// The third bound on caller content, and the one a byte bound cannot give: a
/// YAML parser costs a level of RECURSION per nested collection, and a level of
/// nesting costs as little as one byte, so a few kilobytes of nested
/// collections would otherwise walk the parser past this process's stack —
/// which is no catchable failure. Generous for the files an Elastic Beanstalk
/// source bundle really carries (an environment manifest, a configuration
/// file), and far below the depth a parse could not survive.
pub const MAX_VALIDATED_NESTING: usize = 256;

/// What reading one YAML document out of a caller-named archive produced.
#[derive(Debug)]
pub enum BoundedYaml {
    /// The documents the text parsed to.
    Documents(Vec<::yaml_rust2::Yaml>),
    /// The text is not a YAML document: the parser said so.
    NotYaml,
    /// The text nests deeper than [`MAX_VALIDATED_NESTING`], so NOTHING parsed
    /// it — the bound is taken BEFORE the parse, because a bound a parse has
    /// already walked past is not a bound.
    PastNestingBound,
    /// The text uses a YAML ALIAS, so nothing parsed it either: a loader
    /// resolves an alias by COPYING the anchored node, so a small, shallow
    /// document can expand into orders of magnitude more nodes while it is
    /// being loaded — an expansion neither a byte bound nor a nesting bound
    /// says anything about. Nothing an Elastic Beanstalk source bundle's
    /// manifest or configuration file expresses needs one.
    Aliased,
}

/// Read the YAML documents `text` carries, inside the bounds this emulator
/// parses caller content within.
///
/// `text` is a file of a caller-named archive — an environment manifest, a
/// configuration file — so three things are decided BEFORE a tree is built from
/// it, because by the time there is a tree the work is already done:
///
/// * how deeply it NESTS, by the ONE scan this workspace states that bound in
///   ([`::service_common::yaml_nesting::nesting_depth_bound`], which parses
///   nothing and allocates nothing per level);
/// * whether it uses an ALIAS, read off the parser's own EVENT STREAM, which
///   copies nothing and builds no tree — the same way the other readers of a
///   caller's YAML in this workspace refuse one;
/// * and then, only for text that passed both, whether it parses at all.
///
/// Shared by the readers of that content, so neither parses an unbounded
/// document.
pub fn read_bounded_yaml(text: &str) -> BoundedYaml {
    if ::service_common::yaml_nesting::nesting_depth_bound(text, MAX_VALIDATED_NESTING)
        > MAX_VALIDATED_NESTING
    {
        return BoundedYaml::PastNestingBound;
    }
    if uses_alias(text) {
        return BoundedYaml::Aliased;
    }
    match ::yaml_rust2::YamlLoader::load_from_str(text) {
        Ok(documents) => BoundedYaml::Documents(documents),
        Err(failure) => {
            ::tracing::debug!(
                detail = %failure,
                "a file of a caller-named archive is not a YAML document",
            );
            BoundedYaml::NotYaml
        }
    }
}

/// Whether `text` uses a YAML alias, read off the parser's own event stream.
///
/// The stream reports an alias as an EVENT, so the question is answered without
/// a node being copied and without a tree being built: the receiver below holds
/// one flag and keeps nothing. Text the parser cannot read at all is not
/// aliased — whether it parses is the next question, asked by the caller.
fn uses_alias(text: &str) -> bool {
    #[derive(Default)]
    struct Guard {
        /// Whether an alias was reported, whose expansion copies a node.
        saw_alias: bool,
    }
    impl ::yaml_rust2::parser::EventReceiver for Guard {
        fn on_event(&mut self, event: ::yaml_rust2::parser::Event) {
            if matches!(event, ::yaml_rust2::parser::Event::Alias(_)) {
                self.saw_alias = true;
            }
        }
    }

    let mut guard = Guard::default();
    // The event walk itself is bounded by the text, which this module's byte
    // budget already holds, and by the nesting bound the caller checked above.
    let _ = ::yaml_rust2::parser::Parser::new_from_str(text).load(&mut guard, true);
    guard.saw_alias
}

/// What a read of a caller-named archive handed back.
#[derive(Debug)]
pub enum DownloadedArchive {
    /// The archive's bytes, within [`MAX_ARCHIVE_BYTES`].
    Bytes(Vec<u8>),
    /// Object storage said something about the OBJECT and that answer was not
    /// the archive: it is not there, or not readable (see
    /// [`answer_is_about_the_object`]). The archive the caller named cannot be
    /// read at all, which is a verdict about it rather than silence.
    NotReadable,
    /// NOTHING was read, and nothing about the caller's archive was learned:
    /// the location names no object at all, the archive is past
    /// [`MAX_ARCHIVE_BYTES`], the read did not conclude inside
    /// [`MAX_ARCHIVE_READ_SPAN`], or object storage answered something that says
    /// nothing about the object (an emulator assembled without object storage
    /// answers the router's own `UnknownService`, a transport failure answers
    /// nothing). An operation that reaches a verdict by reading reports none
    /// for this.
    NotRead,
}

/// Download the archive at `location` from object storage, in process.
///
/// `subject` names what the archive IS for the log line a read that learned
/// nothing leaves behind ("an application version's source bundle"), so the
/// warning says which create could not read its archive.
pub async fn download_caller_archive(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &S3Location,
    subject: &str,
) -> DownloadedArchive {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let bucket = location.s3_bucket.as_deref().unwrap_or_default();
    let key = location.s3_key.as_deref().unwrap_or_default();
    // A location that names no bucket, or no key, names no Amazon S3 object at
    // all: such a create is refused before anything is recorded, so there is
    // nothing here to read and nothing to conclude.
    if bucket.is_empty() || key.is_empty() {
        return DownloadedArchive::NotRead;
    }
    // The whole read — the call and every chunk of the body below — has to have
    // concluded by this instant ([`MAX_ARCHIVE_READ_SPAN`]).
    let deadline = archive_read_deadline();
    let answered = concluded_by(
        deadline,
        s3_client(ctx, region)
            .get_object()
            .bucket(bucket)
            .key(key)
            .send(),
    )
    .await;
    let Some(answered) = answered else {
        ::tracing::warn!(
            bucket,
            key,
            subject,
            "the Amazon S3 read of a caller-named archive did not conclude inside the span this \
             emulator reads one in, so nothing was read from it",
        );
        return DownloadedArchive::NotRead;
    };
    let read = match answered {
        Ok(read) => read,
        Err(failure) => {
            let status = failure
                .raw_response()
                .map(|response| response.status().as_u16());
            let code = failure.code().unwrap_or_default().to_string();
            if answer_is_about_the_object(status, &code) {
                return DownloadedArchive::NotReadable;
            }
            ::tracing::warn!(
                bucket,
                key,
                subject,
                code = %code,
                status = ?status,
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                "the Amazon S3 read of a caller-named archive answered nothing about the object, \
                 so nothing was read from it",
            );
            return DownloadedArchive::NotRead;
        }
    };
    // The length the object REPORTS, before a single byte of it is held.
    if read
        .content_length()
        .is_some_and(|length| length > MAX_ARCHIVE_BYTES as i64)
    {
        ::tracing::warn!(
            bucket,
            key,
            subject,
            "a caller-named archive is past the bytes this emulator reads, so nothing was read \
             from it",
        );
        return DownloadedArchive::NotRead;
    }
    // The body is read CHUNK BY CHUNK and the bound applied before each chunk is
    // kept, so an object that reported no length — or a smaller one than it
    // sends — cannot grow this process past the cap: the read is abandoned the
    // moment the next chunk would carry it past, with nothing retained. Never
    // `collect()`, which would buffer the whole object before any bound could
    // look at it.
    let mut body = read.body;
    let mut bytes: Vec<u8> = Vec::new();
    loop {
        let handed = concluded_by(deadline, body.next()).await;
        let Some(handed) = handed else {
            ::tracing::warn!(
                bucket,
                key,
                subject,
                "a caller-named archive was still being handed over when the span this emulator \
                 reads one in ran out, so nothing was read from it",
            );
            return DownloadedArchive::NotRead;
        };
        let chunk = match handed {
            // The object has been handed over in full, within the bound.
            None => break,
            Some(Ok(chunk)) => chunk,
            Some(Err(failure)) => {
                ::tracing::warn!(
                    bucket,
                    key,
                    subject,
                    detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
                    "a caller-named archive was handed over and then stopped, so nothing was \
                     read from it",
                );
                return DownloadedArchive::NotRead;
            }
        };
        if bytes.len().saturating_add(chunk.len()) > MAX_ARCHIVE_BYTES {
            ::tracing::warn!(
                bucket,
                key,
                subject,
                "a caller-named archive is past the bytes this emulator reads, so nothing was \
                 read from it",
            );
            return DownloadedArchive::NotRead;
        }
        bytes.extend_from_slice(&chunk);
    }
    DownloadedArchive::Bytes(bytes)
}

/// What reading one archive entry as text reached. See
/// [`archive_entry_text`].
#[derive(Debug)]
pub enum ArchiveEntryText {
    /// The entry's decompressed text, within the budget it was read inside.
    Text(String),
    /// The entry's text is past what this emulator parses, so NOTHING parsed
    /// it and nothing is concluded from it.
    PastBudget,
    /// The entry cannot be text at all — one the archive reader will not hand
    /// over, or bytes that are not UTF-8 — which is a validation failure of
    /// the file it is.
    NotText,
}

/// The text of the archive entry `entry`, decompressed inside what is left of
/// `budget` and read as UTF-8 — the one place an archive's own bytes become
/// text this emulator parses. What was read is taken out of `budget`, so one
/// archive's entries are parsed inside ONE allowance however many of them there
/// are.
pub fn archive_entry_text<R: ::std::io::Read>(
    entry: &mut R,
    budget: &mut usize,
) -> ArchiveEntryText {
    // One byte past the budget at most: `take` is what stops a stream that
    // claims to be small and is not.
    let mut text: Vec<u8> = Vec::new();
    if ::std::io::Read::read_to_end(
        &mut ::std::io::Read::take(entry, *budget as u64 + 1),
        &mut text,
    )
    .is_err()
    {
        return ArchiveEntryText::NotText;
    }
    if text.len() > *budget {
        return ArchiveEntryText::PastBudget;
    }
    *budget -= text.len();
    match String::from_utf8(text) {
        Ok(text) => ArchiveEntryText::Text(text),
        Err(_) => ArchiveEntryText::NotText,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One shape of read, stated as how long the work takes against the span one
    /// read of a caller-named archive is given.
    struct Row {
        case: &'static str,
        /// How long the work takes, `None` for work that never concludes at all —
        /// the stalled hand-over no byte bound says anything about.
        takes: Option<Duration>,
        /// Whether the read is expected to have CONCLUDED, which is what decides
        /// whether the create reading the archive reaches a verdict or reports
        /// none.
        concludes: bool,
    }

    /// RULE: a read of a caller-named archive concludes, whatever the hand-over
    /// does — work inside [`MAX_ARCHIVE_READ_SPAN`] is handed back, and work that
    /// is still going at that instant is ended with nothing, never waited on.
    ///
    /// The rows span what the rule generalises over: how long the work takes
    /// against the span, at the span's own edges and past them, and the work that
    /// never finishes. Time is DRIVEN here rather than waited out — the test runs
    /// on a paused clock, so no row sleeps and nothing depends on how fast the
    /// host is.
    #[tokio::test(start_paused = true)]
    async fn every_read_of_a_caller_named_archive_concludes() {
        let rows = [
            Row {
                case: "work that is already done",
                takes: Some(Duration::ZERO),
                concludes: true,
            },
            Row {
                case: "work that concludes just inside the span",
                takes: Some(MAX_ARCHIVE_READ_SPAN - Duration::from_millis(1)),
                concludes: true,
            },
            Row {
                case: "work that concludes just past the span",
                takes: Some(MAX_ARCHIVE_READ_SPAN + Duration::from_millis(1)),
                concludes: false,
            },
            Row {
                case: "work that concludes long past the span",
                takes: Some(MAX_ARCHIVE_READ_SPAN * 10),
                concludes: false,
            },
            Row {
                case: "a hand-over that never concludes",
                takes: None,
                concludes: false,
            },
        ];

        for row in rows {
            let case = row.case;
            let deadline = archive_read_deadline();
            let handed = match row.takes {
                Some(takes) => {
                    concluded_by(deadline, async move {
                        ::tokio::time::sleep(takes).await;
                        "the archive"
                    })
                    .await
                }
                None => {
                    concluded_by(deadline, async {
                        ::std::future::pending::<()>().await;
                        "the archive"
                    })
                    .await
                }
            };
            assert_eq!(
                handed.is_some(),
                row.concludes,
                "case {case:?}: expected the read to be handed back {:?}, got {handed:?}",
                row.concludes
            );
        }
    }
}
