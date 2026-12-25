Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: ce267a6245f8f09104169a5a60c9d4508582589b

# UpdateApplication's duplicate-name refusal does not use the create's wording its own comment claims it uses

_Filed: 2026-12-16T02:53:31Z_
_Operation: UpdateApplication | Class: error-response_

> _Note: this issue was identified against the code base at commit `ce267a6245f8f09104169a5a60c9d4508582589b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateApplication` refuses a rename onto a (Namespace, Name) pair another application already holds, and the comment above that branch asserts the refusal reuses `CreateApplication`'s sentence for the same collision: "the wording is the create's, with both values read from the request and the stored record." The code under it does not do that. `CreateApplication`'s sentence is a module constant whose own documentation says it is "entirely FIXED: it names neither the application nor the namespace, so nothing from the request is interpolated into it" — `"Application name is invalid. Name already in use."`. `UpdateApplication` instead formats a different sentence that interpolates both the requested name and the stored namespace. The two sides of the same comment cannot both be true: a wording that is the create's cannot also read "both values from the request and the stored record", because the create's wording reads neither.

So for one and the same collision — a (Namespace, Name) pair already taken — this crate answers two unrelated sentences, and the comment that is supposed to explain the relationship states a rule the code beneath it breaks.

## Evidence

The create's sentence and the documentation of why it carries nothing from the request — `src/ops/create_application.rs:120-129`:

    /// How AppIntegrations refuses a `CreateApplication` whose `Name` is already in use
    /// in the `Namespace` the request names.
    ///
    /// The sentence is entirely FIXED: it names neither the application nor the
    /// namespace, so nothing from the request is interpolated into it.
    ...
    const NAME_ALREADY_IN_USE: &str = "Application name is invalid. Name already in use.";

used verbatim by the create — `src/ops/create_application.rs:236-241`:

            return Err(CreateApplicationErrorModeled::InvalidRequestException(
                InvalidRequestException {
                    message: Some(NAME_ALREADY_IN_USE.to_string()),
                },
            )
            .into());

The update's comment claiming that same wording — `src/ops/update_application.rs:200-203`:

        // of the resource" — where the create declares `DuplicateResourceException` for
        // the same collision, and the wording is the create's, with both values read from
        // the request and the stored record. `UpdateDataIntegration` keeps its own name
        // invariant the same way.

and the message the code under it actually builds, which shares no text with the create's constant — `src/ops/update_application.rs:213-221`:

                return Err(UpdateApplicationErrorModeled::ConflictException(
                    ConflictException {
                        message: Some(format!(
                            "An application named {name} already exists in namespace {namespace}."
                        )),
                    },
                )
                .into());

Test coverage: `tests/all/applications.rs:496` holds the create's constant (`const NAME_ALREADY_IN_USE: &str = "Application name is invalid. Name already in use.";`) while `tests/all/application_updates.rs:568-575` pins the update's different sentence (`"An application named {taken} already exists in namespace shared-namespace."`) — neither test states a reason for the divergence the comment denies exists.

## Steps to Reproduce

1. POST /applications twice in namespace "ns" with Name "taken" — the second call answers HTTP 400 InvalidRequestException with message "Application name is invalid. Name already in use." (src/ops/create_application.rs:129).
2. POST /applications in namespace "ns" with Name "subject" — HTTP 200, note the Id.
3. PATCH /applications/{Id} with {"Name":"taken"} — observe HTTP 409 ConflictException with message "An application named taken already exists in namespace ns."
4. Compare with the comment at src/ops/update_application.rs:202-203, which states the wording of this refusal "is the create's": it shares no text with the create's constant, and the create's constant is documented as interpolating nothing from the request, so the same comment's "with both values read from the request and the stored record" contradicts it too.
