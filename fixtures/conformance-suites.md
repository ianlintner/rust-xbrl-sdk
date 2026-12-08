# Conformance suites: provenance and recording

`xbrl-conformance` runs suites from a **local, already-unpacked directory**. This
repository never downloads, vendors or redistributes an official suite, and no
suite content is committed. The only checked-in suite is the authored
[`conformance-smoke/`](conformance-smoke/README.md) mini-suite.

## Provenance classes

Every suite a report is produced from must be labelled as one of:

* `authored` — written for this repository from cited specification text.
* `external-local` — an official suite the operator unpacked themselves,
  identified by URI and SHA-256. Not present in the repository; the report
  records the identity, the bytes stay outside version control.
* `derived` — computed from another artifact in this repository; record the
  command.

A report must never be described as conformance certification. Suites whose
license has not been reviewed stay out of the repository.

## Record template (copy into the run report or a ticket comment)

    suite:              <human name, e.g. XBRL-CONF 2025-07-16>
    provenance:         external-local
    uri:                <https download URL>
    sha256:             <sha256sum of the archive as downloaded>
    unpacked_at:        <absolute local path; never committed>
    index:              <suite-relative path, e.g. testcases.xml>
    runner:             xbrl-conformance <version or git sha>
    date:               <YYYY-MM-DD>
    counts:             passed=<n> failed=<n> unsupported=<n> errored=<n>
    is_clean:           <true|false>
    notes:              <case families run, known gaps, suites skipped and why>

The SHA-256 is taken over the downloaded archive before unpacking:

    sha256sum XBRL-CONF-2025-07-16.zip

A suite whose archive hash does not match the recorded value must not be run
against a previously recorded report.
