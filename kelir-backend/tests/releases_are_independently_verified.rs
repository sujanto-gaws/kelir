//! A release tag whose commit does not already carry its record, citing a new
//! pass, is red — on the next run, and on the tag push itself
//! ([#392](https://github.com/sujanto-gaws/kelir/issues/392), Sprint 16 item 1;
//! hardened by [#412](https://github.com/sujanto-gaws/kelir/issues/412), Sprint
//! 17 item 2; tied to the tag by [#484](https://github.com/sujanto-gaws/kelir/issues/484),
//! Sprint 21 row 4) — and so is a pass whose named reader wrote any of the
//! release's construction ([#549](https://github.com/sujanto-gaws/kelir/issues/549),
//! Sprint 21 row 19). **This detects and does not prevent**: no test can stop
//! `git tag` or `git push --tags`.
//!
//! [Sprint plan](../../projects/planning/01.%20Sprint%20Plan.md) §2 has said
//! since 2026-09-04 that the project manager dispatches an independent pass at
//! mid-sprint refinement and that it does not wait to be asked. **It has never
//! once happened on that rule.** Eight sprints, eight failures, and
//! [retrospective 12](../../projects/retrospectives/12.%20Sprint%2014%20Retrospective.md)
//! withdrew permission to restate it a sixth time.
//!
//! `sprint_reports_are_verified.rs` was Sprint 15's answer and it works exactly
//! as designed: a report now either cites a record or says `author-verified`.
//! **What it cannot do is make the pass run**, and it says so in its own module
//! doc. That is not a defect in it — the thing it checks is a record, and the
//! missing thing is an act.
//!
//! # Why this one can
//!
//! **Every control this project keeps enforces an artefact that already
//! exists.** A pass that never runs produces none, so no test of that shape
//! reaches it. This test does not try: it attaches the requirement to something
//! the project cannot skip and already wants — **the tag**.
//!
//! [Sprint plan](../../projects/planning/01.%20Sprint%20Plan.md) §2's last
//! bullet: *every phase ends with a tagged release*. A release is written down
//! as a record in `projects/releases/`, and a record goes `Final` when the
//! release is done. **So the gate is: a `Final` release record cites a
//! verification record, and at least one it cites is new** — written, since
//! [#412](https://github.com/sujanto-gaws/kelir/issues/412), *after every
//! record any earlier release cited*, which is a stronger reading of *new* than
//! the one this file shipped with and the reason rule 7 exists.
//!
//! The cost is stated rather than hidden: **this fires once per phase, not once
//! per sprint**, which is less than §2 asks for and more than §2 has ever got.
//! §2 is corrected in the same change to say so, because a rule that keeps
//! claiming the per-sprint dispatch would be the ninth restatement.
//!
//! # The rules
//!
//! Rules 1–4 are the gate as [#392](https://github.com/sujanto-gaws/kelir/issues/392)
//! and [#406](https://github.com/sujanto-gaws/kelir/pull/406) left it. Rules
//! 5–9 are [#412](https://github.com/sujanto-gaws/kelir/issues/412), and each
//! one shuts a door the [Sprint 16 independent pass](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
//! walked through with a synthetic record while the suite stayed green.
//!
//! 1. **A governed release record cites at least one verification record.**
//!    From [`FIRST_PASS_ROW_RELEASE`] on, rules 1, 2 and 7 read only the
//!    links in its Pre-flight *Independent pass* row — see *Rules 1, 2 and 7,
//!    the Independent pass row, 2026-10-29* below.
//! 2. **At least one record it cites is cited by no earlier release.** Rule 1
//!    alone is satisfied by pointing at a pass from three phases ago; this is
//!    what makes each release bring a reading of its own. A citation is the
//!    record it points at, not its spelling — see *Rules 2, 6 and 7, where a
//!    citation points, 2026-09-26* below.
//! 3. **The walk finds what exists and governs something**, because a walk over
//!    nothing passes every assertion above it.
//! 4. **Every release record states a status in its header**, so the gate
//!    cannot be escaped by deleting the line it reads.
//! 5. **Every file in `projects/releases/` is the template or a record in the
//!    house shape.** Door B: a name the walk cannot parse is governed by
//!    nothing *and nothing notices it is ungoverned*.
//! 6. **Every verification record a release cites exists on disk**, directly
//!    inside `projects/verifications/`. Door A: the citations are hand-typed
//!    percent-encoded relative paths, and a typo in one used to read as a new
//!    pass. Since [#483](https://github.com/sujanto-gaws/kelir/issues/483), a
//!    path that reaches a file somewhere else is refused too.
//! 7. **A governed release cites a record written after every record cited
//!    before it.** Finding 7: rule 2's pool of never-cited records grows with
//!    every sprint, and eight of them were old enough to have read nothing in
//!    the release naming them. Since [#483](https://github.com/sujanto-gaws/kelir/issues/483),
//!    a release that cites something and points at no numbered record is
//!    refused rather than skipped. From `v0.5.0`, it reads the *Independent
//!    pass* row's links ([#568](https://github.com/sujanto-gaws/kelir/issues/568)).
//! 8. **A release record's header status is a word the process defines.** Door
//!    C: a status the detector could not parse left the record ungoverned
//!    rather than red.
//! 9. **A release record states its status once.** Finding 8: the template's
//!    own header and the specimen header it carries are two `**Status:**`
//!    lines, so a verbatim copy was decided by the wrong one.
//!
//! Rule 10 is [#445](https://github.com/sujanto-gaws/kelir/issues/445), Sprint
//! 18 item 3, and it is the first rule here that reads a record's *body* rather
//! than its header, its name or its citations.
//!
//! 10. **A `Final` record names an issue for every follow-up its Aftermath
//!     filed**, or says `none`. [Record 07](../../projects/releases/07.%20Release%20v0.7.0.md)
//!     went `Final` carrying a **reproduced** defect under the words
//!     `not yet filed` and stayed that way for four days, because nothing reads
//!     an Aftermath list. The row had to **open** with its issue link: the bad
//!     row cited the guard that was bypassed and the row above it cited another
//!     issue for context, so *mentions an issue* would have passed it. Governed
//!     from [`FIRST_AFTERMATH_GOVERNED_RELEASE`] rather than from the floor
//!     above, because the section shape is younger than most of the records.
//!     **Hardened by [#467](https://github.com/sujanto-gaws/kelir/issues/467)**
//!     (Sprint 19 item 2b): `none` is the whole answer, and the walk reads every
//!     row in the block — see *Rule 10, hardened 2026-09-16* below. **And by
//!     [#486](https://github.com/sujanto-gaws/kelir/issues/486)** (Sprint 21
//!     row 2): a row starts at any CommonMark list marker, not only `- ` — see
//!     *Rule 10, every list marker, 2026-09-26* below. **And by
//!     [#563](https://github.com/sujanto-gaws/kelir/issues/563)** (Sprint 25
//!     row 14): a lazy line at column 0 does not end the block — see *Rule 10,
//!     a lazy line at column 0, 2026-10-29* below.
//!
//! Rules 11 and 12 are [#484](https://github.com/sujanto-gaws/kelir/issues/484),
//! Sprint 21 row 4, and they are the first that read `git` rather than the
//! working tree. **Rules 1–10 close the record, not the tag**: a record goes
//! `Final` only after its tag is pushed, so they can turn red only once the tag
//! exists. These two read the tag.
//!
//! 11. **Every release tag from [`FIRST_TAG_GOVERNED_RELEASE`] on carries its
//!     release record in its own tree**, in the house shape.
//! 12. **That record, as it stood at the tag, already cites its pass**: a
//!     status the process defines (`Draft` is expected, `Final` is never
//!     required), and a citation that resolves, is new and is above the
//!     high-water mark. See *Rules 11 and 12, 2026-09-26* below. Rules 1, 2
//!     and 7 are read here from the *Independent pass* row, from `v0.5.0` on,
//!     and rule 6 reads every citation.
//!
//! Rules 13 and 14 are [#549](https://github.com/sujanto-gaws/kelir/issues/549),
//! Sprint 21 row 19: [#448](https://github.com/sujanto-gaws/kelir/issues/448)'s
//! instrument. Rules 1–12 ask whether a pass was *recorded*; these are the
//! first to ask whether its reader stood outside the work, which is
//! [sprint plan](../../projects/planning/01.%20Sprint%20Plan.md) §2's own
//! criterion and until now was asserted by each record's §1 and checked by
//! nobody.
//!
//! 13. **A verification record from record 19 on names its reader** in a
//!     `**Reader session:**` line carrying a session ID. Records 01–18
//!     predate the field: they are exempt by number, and counted.
//! 14. **No reader a cited record names appears in a `Claude-Session:` line
//!     of a construction commit in the release's range** — from the previous
//!     release tag to the release's own, or to `HEAD` before it is tagged. A
//!     commit that changes only `projects/verifications/` is the reading's own
//!     record, and is not construction. **A tagged release is read as it stood
//!     at its tag**, as rules 11 and 12 are: each cited record's readers come
//!     from the tag's tree as well as from `HEAD`, and a record cited at the
//!     tag that the tag's tree does not hold is refused. See *Rules 13 and 14,
//!     2026-09-29* below.
//!
//! # The floor, and why it is not the next release
//!
//! [`FIRST_GOVERNED_RELEASE`] is `v0.3.0` rather than `v0.7.0`, and the
//! difference matters: a floor at the next release would govern **zero**
//! existing records, so the test could only ever be red against something
//! planted. At `v0.3.0` it governs five, and they pass — the practice has been
//! real since Sprint 6 and what was missing was the check. `v0.1.0` and
//! `v0.2.0` cite nothing and predate any verification record.
//!
//! # What a record can still do that this file will not notice
//!
//! Stated rather than implied, because a control whose edge is undrawn gets
//! trusted past it — which is how [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
//! found three doors in a file that had already been hardened twice.
//!
//! - **Claim a pass that never ran.** Every rule here reads records. The act is
//!   `sprint_reports_are_verified.rs`'s limit too, for the same reason: §2's
//!   own independence criterion needs `git log`, and CI cloned at depth 1
//!   ([finding 4](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)).
//!   Since [#453](https://github.com/sujanto-gaws/kelir/issues/453) the backend
//!   job fetches full history, and since [#549](https://github.com/sujanto-gaws/kelir/issues/549)
//!   rule 14 reads a named reader against the range's trailers — which is
//!   whether the reader was independent, not whether the reading happened.
//!   See *Rules 13 and 14* below for what it still cannot see.
//! - **Cite a record that is new, resolves, is numbered above the high-water
//!   mark, and read none of this release's work.** Rule 7 sharpens rule 2's
//!   *new* and does not make it *relevant*. Matching a release to the sprints
//!   inside it needs a mapping no file carries, and a test that guessed it
//!   would fail on the project's real shape — record 09 is *Sprint 11* and
//!   record 13 is *Sprint 13*, numbered independently of both releases and
//!   sprints.
//! - **Cite a verification record that is empty, or is about something else.**
//!   Rule 6 resolves the path; judging the document is what the document is
//!   for.
//! - **Push a tag the gate has not seen.** Rules 11 and 12 read the tag after
//!   it exists, in `release-tag-gate.yml` on the push and in CI on the next
//!   run. A red there means the tag must be moved; nothing refuses the push.
//! - **Go `Final` without the tag ever being pushed.** Rules 11 and 12 walk the
//!   tags that exist, so a record whose tag is missing is read by rules 1–10
//!   alone.
//! - **Carry a tag the walk does not read as a release.** `v1.0.0-rc1`, `v1.2`
//!   and `V1.0.0` are not `vX.Y.Z`, so they are skipped, and need no record.
//!   See *Rules 11 and 12* below for the other stated limits.
//! - **Renumber itself.** The walk sorts by the version in the name, not by the
//!   `NN.` prefix, so `08. Release v0.7.1.md` landing before `07.` changes no
//!   answer. Rule 5 requires the prefix to be two digits; it does not require
//!   the series to be dense or ordered.
//! - **Cite a record by a link this file does not read as a citation.** In
//!   [`citations`], which rules 6, 13 and 14 read, a citation is a path
//!   containing `verifications/` in lower case, bounded by
//!   `(`, `)`, a space, a tab or a line end, or a `:` before it, whose path
//!   part, before any `?query` or `#fragment`, ends `.md`. So
//!   `../Verifications/…`, `..\verifications\…`, a path in a code span with
//!   no space around it and one ending `/` are not citations, as they were not before
//!   [#483](https://github.com/sujanto-gaws/kelir/issues/483). **Since
//!   [#623](https://github.com/sujanto-gaws/kelir/issues/623) three more
//!   spellings are citations**: what stands between `<` and `>` on one line,
//!   which is an angle-bracket destination `(<…>)` and lets the path hold
//!   spaces; the value of an `href`; and a citation ending a CRLF line, read
//!   without its `\r`. **For rules 1, 2 and
//!   7 below [`FIRST_PASS_ROW_RELEASE`] a citation not read can only cost a
//!   release**: it cannot be rule 2's new record or rule 7's high one, and
//!   a release left citing nothing is refused by rule 1. **Rule 14 reads it
//!   too, and there a citation not read is a reader not checked.** What is
//!   still not read there: the four spellings this bullet opens with; a
//!   destination or an `href` holding a character reference where the scan
//!   looks for `verifications/` or `.md`, such as `&#46;md` or `..&#47;`,
//!   **which a renderer decodes and links**; a path with the folder's name
//!   percent-encoded; and an angle-bracket path cut by a line end or holding
//!   `\>`. A renderer links none of those first four, and no record `main`
//!   holds has any of these. **Since
//!   [#1192](https://github.com/sujanto-gaws/kelir/issues/1192) two more are
//!   read**: a destination with a backslash escape, `Pass.md\#top` or
//!   `verifications\/20…`, read as the character it escapes; and an
//!   angle-bracket path whose query or fragment holds `href=`, which was
//!   taken for a tag. Whether GitHub links the escaped forms was not checked
//!   in a browser; CommonMark does. See
//!   *Rule 14, a citation the scan could not parse* below.
//! - **Link a record in its *Independent pass* row in a form the row reader
//!   does not read** ([#568](https://github.com/sujanto-gaws/kelir/issues/568)).
//!   From [`FIRST_PASS_ROW_RELEASE`] on, rules 1, 2 and 7 read
//!   [`pass_row_citations`]: a `## Pre-flight` table row opening with `|`
//!   whose first cell is *Independent pass*, and in it the inline and
//!   reference links a renderer draws. An angle-bracket destination `(<…>)`
//!   and an HTML `href` are not read, and a row with no opening `|`, or with
//!   a first cell spelt `_Independent pass_`, is not found. **For the release
//!   whose row it is, that costs the release, not a pass**: rules 1, 2 and 7
//!   read nothing else, so a link they miss cannot be the new one or the high
//!   one. **For a later release it can be a pass**: a record an earlier row
//!   links in such a form is not in the *seen* set, so citing it again is new
//!   to rule 2, and rule 7 accepts it when it is above the earlier rows'
//!   readable citations. **And some shapes are read that a renderer would
//!   not link, which can be a pass**: a reference definition is read wherever
//!   it stands outside a fence or a comment, inside a paragraph or at any
//!   indentation; a row indented four spaces, a code block, is read as a row;
//!   a row or a definition inside an HTML block other than a comment, such as
//!   `<details>` or `<div>`, is read, where a renderer shows it as raw text;
//!   and a heading in setext form, `Notes` over `-----`, ends no section, so
//!   an *Independent pass* row under it is read as Pre-flight's. Each needs
//!   CommonMark's block structure — paragraph continuation, the HTML block
//!   start conditions — which this file does not parse. In the other
//!   direction, costing the release: a link whose text holds an image,
//!   `[![badge](…)](…)`, a definition inside a block quote or a list item, and
//!   a Pre-flight heading at level 3, in setext form or with closing `#`s, are
//!   not read. No record `main` holds has any of these.
//! - **Point a symbolic link at an old record.** Rule 6 refuses a record that
//!   is itself a link, by the directory entry's own type, and [`normalised_citation`]
//!   resolves `..` lexically, so a linked folder on the path is not followed.
//!   **On this project's Windows checkouts the question does not arise**:
//!   `core.symlinks` is `false`, so git writes a link as a plain file holding
//!   its target, which rule 6 accepts as a file — and judging what a record
//!   holds is the record's job, not this file's. No link is tracked today.
//! # Seen to fail (coding standard §2.9)
//!
//! Three mutations, run 2026-09-09, all three red — recorded in the pull
//! request that adds this file.
//!
//! **Three more on 2026-09-10, when the detector was hardened (#406):**
//!
//! - `says_final` reverted to the body substring → `a_record_that_only_quotes_
//!   the_header_is_not_governed` red. This is the pre-#406 behaviour, so the
//!   mutation is the defect itself rather than a stand-in for it.
//! - The `**Status:**` line deleted from record 05 → `every_release_record_
//!   states_a_status_in_its_header` red, **and rule 3 red with it**: taking a
//!   record out of the gate drops the governed count below its floor.
//! - `says_final` accepts any status the header states → the same regression
//!   test red, which is what pins `Draft` from `Final` rather than merely
//!   pinning *has a header*.
//!
//! **One came back green and is recorded rather than replaced**: removing the
//! `trim_start` after the label changed no answer, because the return already
//! trims. The dead call is gone and the note sits on [`header_status`].
//!
//! **Five synthetic records on 2026-09-12, one per new rule (#412).** Each was
//! written into `projects/releases/` alone, run against
//! `cargo test --test releases_are_independently_verified`, and deleted. **The
//! positive control ran last** — [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)'s
//! own method, turned around to prove the doors are shut. Baseline first: **12
//! passed, nothing planted.**
//!
//! | The record | Red |
//! |---|---|
//! | **A** — `Final`, house shape, citing `99.%20A%20Pass%20That%20Was%20Never%20Written.md` | `a_cited_verification_record_exists` |
//! | **B** — the `v` dropped (`09. Release 9.9.10.md`), `Final`, citing nothing | `every_file_in_the_releases_directory_is_a_record_or_the_template` |
//! | **C** — the `·` separator replaced by a pipe, `Final`, citing nothing | `a_release_record_states_a_status_the_process_defines` |
//! | **D** — `Final`, house shape, citing record 01 and nothing newer | `each_release_cites_a_record_written_after_every_earlier_citation` |
//! | **E** — the template copied byte for byte, specimen header set to `Final` | `a_release_record_states_a_status_the_process_defines` **and** `a_release_record_states_its_status_once` |
//! | **Control**, last — `Final`, house shape, citing a record numbered 16 | **none. 12 passed** |
//!
//! **Each of A–D reddened its own rule and no other**, which is what says the
//! rules are independent rather than one rule wearing five names. **E reddened
//! two**, and that is recorded rather than tuned away: finding 8 offered two
//! remedies and this change took both, so a template copied whole is refused
//! for its status *and* for having two of them. Either alone would shut the
//! door; the pair is what keeps it shut if the template's preamble is ever
//! reworded.
//!
//! **The control is what makes the other six mean something.** It is `Final`,
//! in the house shape, cites a record above the high-water mark — a synthetic
//! `16. A Probe Pass.md`, removed with it — and passes all twelve. A gate that
//! refused it would be refusing releases rather than governing them.
//!
//! # Rule 10, seen red 2026-09-14 (#445)
//!
//! **Against the record that earned it, not against a stand-in.**
//! [Record 07](../../projects/releases/07.%20Release%20v0.7.0.md)'s rollback row
//! was restored to its wording at `00a27b4` — `**not yet filed**`, where it
//! stood for four days — and `a_final_record_names_an_issue_for_every_follow_up`
//! went red naming the record and quoting the row. **The other twelve rules
//! stayed green**, so the mutation landed on the line rule 10 claims to cover
//! rather than somewhere beneath it. The record was restored byte-exact
//! afterwards; [#445](https://github.com/sujanto-gaws/kelir/issues/445) does
//! not amend it.
//!
//! **Six probes the same day, run against rule 10 alone and deleted, positive
//! control last.** Alone is deliberate: a synthetic `v0.8.0` cites no
//! verification record, so rules 1, 2, 6 and 7 would refuse it for reasons that
//! have nothing to do with what is being probed — and a probe that reddens for
//! the wrong reason is [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
//! §7's finding wearing a different hat.
//!
//! | The Aftermath | Gate |
//! |---|---|
//! | A row that **contains** an issue link but does not open with one | **refused** |
//! | A row opening with a `/pull/` link rather than `/issues/` | **refused** |
//! | No `- **Follow-ups filed:**` line at all | **refused** |
//! | The label promises follow-ups and no rows follow it | **refused** |
//! | A withdrawn follow-up opening with a struck-through issue link | accepted |
//! | **Control**, last — a row opening with an issue link | accepted |
//!
//! **The first probe is the one that matters.** It is the shape record 07's bad
//! row actually had — prose first, a link later — and a rule asking *does this
//! row mention an issue* would have accepted it. The two accepted rows are what
//! stop the rule from being *refuses everything*: one of them is a real shape
//! [record 01](../../projects/releases/01.%20Release%20v0.1.0.md) already uses.
//!
//! **Those six are committed now** (2026-09-16, #467): the four refusals in
//! `record_07_at_00a27b4_and_the_earlier_probes_are_still_refused`, the two
//! acceptances in `the_shapes_rule_10_accepts_are_still_accepted`. What the
//! 2026-09-14 table records is what was run then; the tests are what holds it.
//!
//! # Rule 10, hardened 2026-09-16 (#467)
//!
//! **Six probes and every one of them was a shape rule 10 already had an
//! answer for.** [Record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md)
//! finding 4 sent four it had not, each a synthetic `v0.8.0` carrying record
//! 07's unfiled row verbatim from `00a27b4`, and **all four passed** while the
//! control — the same row, alone under `one:` — failed:
//!
//! | # | The Aftermath | Before #467 | Now, and the test that sends it |
//! |---|---|---|---|
//! | A | Answer `one, and none of it filed yet:`, then the row | passed | **refused** — `an_answer_that_contains_none_is_not_the_answer_none` |
//! | B | Answer `one:`, the row ending `— recorded nonetheless` | passed | **refused** — `a_row_that_contains_none_is_still_a_follow_up` |
//! | C | Answer `two:`, a filed row, **a blank line**, the row | passed | **refused** — `a_blank_line_does_not_hide_the_rows_after_it` |
//! | D | Answer `two:`, a filed row, **a wrapped line**, the row | passed | **refused** — `a_wrapped_line_does_not_hide_the_rows_after_it` |
//!
//! **Two causes.** A and B: `says_none` was `contains("none")`, applied to the
//! label line and to every row, and *nonetheless* contains *none*. C and D: the
//! rows were a `take_while` over indented `- ` lines, so the first blank or
//! wrapped line ended the walk. The fixes are [`says_none`] matching the whole
//! answer and [`follow_up_block`] ending only at a line back at column 0. **A
//! third change came out of reading the second:** a `none` answer used to skip
//! the rows beneath it, so an *exact* `none` over record 07's row passed as
//! surely as shape A did. [`read_aftermath`] now judges the rows under any
//! answer, and no row is excused for saying `none`.
//!
//! **The shapes are committed text, not files.** [`read_aftermath`] is rule
//! 10's judgement of one body, apart from the walk that finds the records, so
//! a synthetic record is a string in this file and nothing is planted in
//! `projects/releases/`. Record 07 is read and never written: the `00a27b4`
//! control swaps its row in memory.
//!
//! **The controls still hold**: record 07 as it is on `main` passes; record 07
//! with its row restored to `00a27b4` is refused, quoting the row; a withdrawn
//! struck-through issue row, a row opening with an issue link, and the answer
//! `none` alone are accepted — as are C and D with both rows filed, which is
//! what shows a blank line or a wrapped line is not itself what is refused.
//!
//! **Seen red, 2026-09-16.** Ten mutations to the rule, each applied alone to
//! this file, the suite run, and the file restored:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | [`says_none`] back to `contains("none")` | `an_answer_that_contains_none_is_not_the_answer_none` (A's answer alone), `says_none_matches_the_whole_answer` |
//! | 2 | A blank line ends the walk | `a_blank_line_does_not_hide_the_rows_after_it` (C) |
//! | 3 | A wrapped line ends the walk | `a_wrapped_line_does_not_hide_the_rows_after_it` (D), and the wrapped-`none` case |
//! | 4 | A `none` answer skips the rows again | `an_answer_of_none_does_not_excuse_the_rows_under_it` |
//! | 5 | Rows excused by `contains("none")` again | `a_row_that_contains_none_is_still_a_follow_up` (B) |
//! | 6 | Rows excused by a whole-answer `none` | `a_row_that_contains_none_is_still_a_follow_up` (a row of `none`) |
//! | 7 | A wrapped line before any row dropped rather than joined to the answer | `an_answer_that_contains_none_is_not_the_answer_none` (wrapped `none`) |
//! | 8 | A column-0 line no longer ends the block | `the_shapes_rule_10_accepts_are_still_accepted` (the next top-level item's rows) |
//! | 9 | 1 and 4 together | shape A itself, plus 1's and 4's reds |
//! | 10 | 1, 2, 3, 4 and 5 together — the rule as #455 shipped it | all six new tests; **15 passed**, the controls among them |
//!
//! **Mutation 1 does not redden shape A's own fixture, and that is recorded
//! rather than tuned away**: with the rows judged under any answer, A's row is
//! refused whatever [`says_none`] says. Mutation 9 turns both guards off and A
//! goes red, which is what shows the fixture is connected; the answer-alone
//! case is what pins the match by itself.
//!
//! **Two came back green on the first run and were closed, not replaced.**
//! Mutation 6 left all nineteen tests green, because shape B's row is not
//! `none` under either match, so nothing sent the row `- none` that
//! [`read_aftermath`]'s doc says is refused. Mutation 8 left them green,
//! because no fixture put an indented list under the *next* top-level item —
//! record 02's shape — so the column-0 edge [`follow_up_block`] draws was
//! written and not tested. Both inputs are now sent, and both mutations were
//! re-run red. Mutation 10 is the pre-#467 rule, and its reds are the four
//! shapes above going back to passing.
//!
//! # Rule 10, every list marker, 2026-09-26 (#486)
//!
//! [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md)
//! finding 5: [`follow_up_block`] started a row only at an indented `- ` or
//! `~~`, and joined every other indented line to the row above it. Under
//! `two:`, record 07's filed row and then its unfiled row written under `* `,
//! `+ `, `2. ` or `-` and a tab — four list items to CommonMark — **passed**,
//! while the same row under `- ` was refused. None of the four was among rule
//! 10's stated limits.
//!
//! **The fix is [`after_list_marker`]**: `-`, `*` or `+`, or one to nine
//! digits and `.` or `)`, followed by a space or a tab, starts a row, and
//! [`row_opens_with_issue_link`] strips any such marker before looking for the
//! link — without the second half, a filed row under `* ` would be refused.
//!
//! **Probes, committed** in `a_follow_up_under_any_list_marker_is_a_row`: the
//! unfiled row after a filed one under each of `- ` (the control the old rule
//! already refused), `* `, `+ `, `2. `, `2) `, `-`+tab, `*`+tab, `1. `, `10) `
//! and `3.`+tab — every one refused, quoting the row — and a filed row under
//! each, every one accepted; plus a `~~` row followed by a `* ` row, read as
//! two rows. **The false positives, committed** in
//! `a_line_that_only_looks_like_a_marker_continues_the_row`: a filed row's
//! wrapped line opening `**bold**`, `*emphasis*`, `2026-09-17`, `2.5`, `404 `,
//! a ten-digit `1234567890.`, `-1`, `--force` or `+1`, or carrying markers
//! later in the line, is joined to the row and the record passes. **A marker
//! with a space and nothing after it**, committed in
//! `a_marker_with_only_a_space_after_it_starts_a_row`: `* `, `- `, `2. ` or
//! `+`+tab ending its line starts a row, and the line below is its text — record
//! 07's unfiled row there is refused, a filed row accepted. Added after the
//! row's gate found this file's first account of that shape untrue.
//!
//! **Seen red.** Baseline before the change: 21 passed. After: 24. Seven
//! mutations, each applied alone to this file, the suite run, and the file
//! restored — every one red on the test it names and nothing else:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | The start-of-row predicate back to `starts_with("- ")` — the rule as #479 left it | `a_follow_up_under_any_list_marker_is_a_row` (the `* ` row, joined and unread) |
//! | 2 | The row's marker stripped by `trim_start_matches("- ")` again | the same test (a filed row under `* ` refused) |
//! | 3 | No space or tab required after the marker | `a_line_that_only_looks_like_a_marker_continues_the_row` (`**bold**` read as a row) |
//! | 4 | A space after the marker, not a tab | `a_follow_up_under_any_list_marker_is_a_row` (`-`+tab) |
//! | 5 | Any number of digits | `a_line_that_only_looks_like_a_marker_continues_the_row` (`1234567890.`) |
//! | 6 | Bullet markers only | `a_follow_up_under_any_list_marker_is_a_row` (`2. `) |
//! | 7 | [`follow_up_block`] hands [`after_list_marker`] the trimmed line | `a_marker_with_only_a_space_after_it_starts_a_row` (`* ` then the unfiled row, unread) |
//!
//! Mutations 1 and 2 together are the pre-#486 rule entire, and redden the
//! same test.
//!
//! **Historic sweep.** `projects/releases/` and `projects/verifications/` were
//! restored from each of the 62 first-parent `main` commits that touched them,
//! and this file's suite run over each tree with the test binary before the
//! change and after it. **No test's verdict differed on any of the 62.** The
//! twelve trees since `f455986` are green under both; older trees are red under
//! both, for rules and fixtures younger than the tree — record 07 read from
//! disk, and at `879d497` and `00a27b4` record 07's own `not yet filed` row,
//! the defect rule 10 was written for.
//!
//! **Positive control, last.** A row `* **A probe follow-up …** · **reproduced**
//! · **not yet filed**` written under record 08's filed `#503` row on disk:
//! `a_final_record_names_an_issue_for_every_follow_up` red, quoting the row,
//! and the other 22 of the 23 then written green. The binary before the change
//! passed the same tree, 21 of 21 — finding 5 on the real walk, not only on a
//! string. Record 08 was restored byte-exact.
//!
//! # Rules 2, 6 and 7, where a citation points, 2026-09-26 (#483)
//!
//! [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md)
//! finding 2: rules 2 and 7 compared the text after `verifications/` as a raw
//! string and read the record number off it, while rule 6 decoded and resolved
//! it. So `../verifications/./15…`, `../verifications/%31%35…` and
//! `../verifications/../releases/07.%20Release%20v0.7.0.md`, each planted as a
//! `Final` `v0.8.0` when record 07 already cited record 15, **passed all 21
//! tests**. Rule 2 read each as a string no release had cited; rule 7's
//! [`record_number`] read no number from any of them, and the release was
//! skipped by a `continue`; rule 6 found each file on disk.
//!
//! **The fix is [`normalised_citation`], one reading of a citation that rules
//! 2, 3, 6 and 7 all take.** [`citations`] now keeps the whole path, since a
//! path cannot be resolved without its prefix, and starts it after a `:` too,
//! so a reference definition written `[r]:../verifications/…` is read. The
//! normaliser cuts at the first `?` or `#`, as a browser does, percent-decodes once with rule 6's own [`percent_decoded`],
//! resolves `.` and `..` from `projects/releases/`, and answers the file name
//! only when the result is directly inside `projects/verifications/`. Rule 6
//! matches that name against [`verification_files`], the folder's listing.
//! Rule 7 refuses a release that cites something and points at no numbered
//! record. **Compared byte for byte, as CI's Linux does**: `Verifications/`
//! and `15. sprint 16 …` are refused here, though Windows would open both.
//!
//! **Probes, committed.** In `a_citation_is_read_as_the_record_it_points_at`,
//! finding 2's `./15` and `%31%35`, plus `..%2F…`, `..%2f…`, `../../projects/…`,
//! `..//…`, a `#fragment`, a `?plain=1` query, a query shaped like a path to
//! record 19 and no encoding, all read as record 15. In
//! `a_citation_outside_the_verifications_folder_is_refused`, finding 2's
//! `../releases/07`, the same with `%2F`, a subfolder, `Verifications/`, above
//! the root, an absolute path, one with its `/` encoded, a URL, a drive and an
//! encoded backslash are all refused, `%2531%2535` decodes once to a name that
//! is not on disk, and rule 6 refuses a lower-case name.
//! `rules_2_and_7_refuse_a_record_already_cited_under_another_spelling` plants
//! each shape after a `v0.7.0` citing record 15, and a fourth,
//! `99.%20A%20Pass/../15…`: the old reading took 99 from it and the path
//! opens record 15. A fifth, `15…md?/../../verifications/19…md`, is record 15
//! with a query and is refused. Record 16, and record 16 beside `./15`, are
//! accepted. `a_citation_is_read_whole_from_the_link` reads `…md?plain=1` and
//! a reference definition `[r]:../verifications/19…` without its `[r]:`.
//! `a_release_with_no_numbered_citation_is_refused` sends a release whose only
//! citation is `../releases/07`, an unnumbered name, `%2531%2535` or a
//! subfolder: all four are red on rule 7, and the two outside the folder on
//! rule 2. A release citing nothing is left to rule 1.
//!
//! **Seen red.** Baseline before the change: 24 passed. After: 29. Twelve
//! mutations, each applied to this file, the suite run, and the file restored.
//! Every one was red, and only on this change's tests:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | Rule 2 compares the raw strings | `rules_2_and_7_refuse_…_under_another_spelling`, `a_release_with_no_numbered_citation_is_refused` |
//! | 2 | Rule 7 reads [`record_number`] off the raw text after `verifications/` | `rules_2_and_7_refuse_…_under_another_spelling` (`99.%20A%20Pass/../15`) |
//! | 3 | The `continue` on no number, back | the same two as 1 |
//! | 4 | A path outside the folder answers its last component | `a_citation_outside_…_is_refused`, and the same two as 1 |
//! | 5 | The `#fragment` kept | `a_citation_is_read_as_the_record_it_points_at`, `a_citation_is_read_whole_from_the_link` |
//! | 6 | Decoded twice | `a_citation_outside_…_is_refused`, `a_release_with_no_numbered_citation_is_refused` (`%2531%2535` read as 15) |
//! | 7 | Rule 6 by `is_file()` rather than the listing | `a_citation_outside_…_is_refused` (the lower-case name). **Red only on a case-insensitive filesystem**, which this Windows checkout is; on Linux the two answers agree |
//! | 8 | A backslash not refused | `a_citation_outside_…_is_refused` |
//! | 9 | An absolute path, URL or drive not refused | `a_citation_outside_…_is_refused` |
//! | 10 | 1, 2 and 3 together: the comparisons as #412 shipped them | the same two as 1 |
//! | 11 | The path cut at `#` only, not at `?` | `rules_2_and_7_refuse_…_under_another_spelling` (the query read as record 19), `a_citation_is_read_as_the_record_it_points_at`, `a_citation_is_read_whole_from_the_link` |
//! | 12 | The start bound back to `(`, `)`, space and line end | `a_citation_is_read_whole_from_the_link` (`[r]:` kept on the path, which is then refused) |
//!
//! **Mutation 2 came back green on the first run and was closed, not
//! replaced.** Each of finding 2's shapes read no number under the old
//! reading, so the new refusal of a release with no number caught every one of
//! them, whatever rule 7 read. The fourth shape is one where the old reading
//! finds a *higher* number than the target's, and it is red. **So was mutation
//! 7**, because rule 6 walks the disk and no test reached its lookup;
//! [`unresolved`] is now rule 6's judgement of one citation, and the test sends
//! it the lower-case name.
//!
//! **Mutations 11 and 12 came from the row's gate**, which found both defects
//! in the first version of this change: a `?` query shaped like a path was
//! resolved as one, so `15…md?/../../verifications/19…md` read as record 19,
//! which a browser does not open; and `[r]:../verifications/19…`, valid
//! CommonMark that the reading before #483 accepted, kept `[r]:` on the path
//! and was refused by rules 2, 6 and 7. Both are fixed and both probes are
//! committed. The fix touches only the path cut and the start bound, and the
//! sweep below was re-run over it, with the same result.
//!
//! **Historic sweep.** `projects/releases/` and `projects/verifications/` were
//! restored from each of the 63 first-parent `main` commits that touched them,
//! up to `cb5ed37`, and the suite run over each tree with the test binary from
//! before the change and after it. **No test the two share changed verdict on
//! any of the 63.** The first sweep found seven: on the trees from `9d67e37`
//! back there is no `projects/verifications/`, and [`verification_files`]
//! panicked where the old rule 6 never opened the folder. A missing folder now
//! holds nothing, and the rerun is the one recorded. The thirteen trees since
//! `f455986` are green under both binaries, and older trees are red under both,
//! as #486's sweep found. Of the new tests,
//! `a_citation_outside_the_verifications_folder_is_refused` is red on the 43
//! trees before `42b5122`, which added record 15, because it reads that record
//! from disk.
//!
//! **Positive control, last.** Record 08 cites records 16 and 17, so the
//! high-water mark is 17. A `Final` `09. Release v0.9.0.md` was planted with an
//! Aftermath of `none` and one citation, run against both binaries, and
//! removed. First, the accepted control, record 19 in the house spelling: 24
//! of 24 before, 29 of 29 after. Then finding 2's shapes, pointed at record 17
//! and record 08:
//!
//! | Citation | Before | After |
//! |---|---|---|
//! | `../verifications/./17.%20…` | 24 of 24 | red: `each_release_brings_a_pass_no_earlier_release_cited`, `each_release_cites_a_record_written_after_every_earlier_citation` |
//! | `../verifications/%31%37.%20…` | 24 of 24 | red: the same two |
//! | `../verifications/../releases/08.%20Release%20v0.8.0.md` | 24 of 24 | red: the same two, and `a_cited_verification_record_exists` |
//!
//! Nothing else was red. The file was removed, and the tree was left as it was.
//!
//! # Rules 11 and 12, the tag carries its record, 2026-09-26 (#484)
//!
//! [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md)
//! finding 3: this file opened *"A release does not tag without a pass that
//! read the work in it"*, and read only `Final` records, which go `Final` after
//! the tag. **A record is never `Final` at its own tag**: its Ship rows and
//! Aftermath are written after it. So rules 11 and 12 read the tag's tree with
//! `git ls-tree` and `git show`, and pass the record's body to the functions
//! rules 1, 2, 4, 6, 7, 8 and 9 already use, through [`refused_at_tag`].
//!
//! **Everything rule 12 reads comes from the tag's own tree**: the record's
//! name, its body, the earlier releases and the verification folder. The
//! earlier releases are every record of a lower version there, **whatever its
//! status**, because the previous record is often still `Draft` when the next
//! tag is cut — record 07 went `Final` two days after `v0.7.0` — and counting
//! only `Final` ones let a tag recycle that record's citations. The folder is
//! the tag's `git ls-tree`, so a checkout older than the tag does not refuse a
//! correct one. **Two guards**: a shallow clone is refused, and fewer than two
//! tags from the floor on is red, since `git tag` answering nothing would
//! otherwise pass both rules.
//!
//! **At the tags**, green: `v0.7.0`'s record 07, `Draft`, cites records 03, 06,
//! 09, 10, 13, 14 and 15, and 15 is above the high-water mark of 14. `v0.8.0`'s
//! record 08, `Draft`, cites records 16 and 17, above 15.
//!
//! **Seen red.** Baseline before the change: 29 passed. After: 36. Each
//! mutation applied alone, the suite run, the file restored:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | [`FIRST_TAG_GOVERNED_RELEASE`] lowered to `v0.6.0` | both rules, naming `v0.6.0`: *the tag's tree has no record* |
//! | 2 | [`refused_at_tag`] accepts an empty citation set | `rule_12_judges_a_record_at_its_tag` (the body citing nothing) |
//! | 3 | [`refused_at_tag`] requires `Final` | rule 12, naming `v0.7.0` and `v0.8.0`, both `Draft`; and the three fixtures' controls |
//! | 4 | [`tags`] finds nothing | both rules, on the count guard |
//! | 5 | 4, with the count guard removed | **none: 36 passed**, which is the vacuous pass the guard exists for |
//! | 6 | [`earlier_releases`] counts only `Final` records | `rule_12_counts_an_earlier_release_whatever_its_status` |
//! | 7 | Rule 12 resolves against HEAD's [`verification_files`], with a local probe tag `v0.9.0` | rule 12, naming `v0.9.0`'s citation of a record only its tree holds |
//!
//! **The probe for 7** was a commit never on a branch: HEAD's tree plus
//! `20. A Probe Pass.md` and a `Draft` `09. Release v0.9.0.md` citing it,
//! tagged `v0.9.0` locally and deleted after. Unmutated, the suite passed
//! with it, though HEAD holds neither file. The same tag with the record
//! citing only record 17 was red on rule 12, as it should be.
//!
//! **Stated limits.**
//!
//! - **A tag not in `vX.Y.Z` form is skipped** — `V0.9.0`, `v0.9.0-rc1`,
//!   `v0.9` — and `release-tag-gate.yml`'s `v*` filter is case-sensitive, so
//!   `V0.9.0` does not run it either.
//! - **The count guard does not notice a missing newest tag.** It asks for
//!   two, and a checkout holding `v0.7.0` and `v0.8.0` but not a later one
//!   passes it.
//! - **The shallow-clone refusal was not run.** It guards a depth-1 checkout,
//!   where a tag's name can arrive without the tree it points at, and asks the
//!   question `sprint_reports_are_verified.rs` already asks there.
//!
//! # Rules 13 and 14, the reader against the trailers, 2026-09-29 (#549)
//!
//! [#448](https://github.com/sujanto-gaws/kelir/issues/448): §2 counts a
//! reader as independent when their session *appears in no construction
//! commit trailer in the range*, and nothing in the tree read a trailer.
//! [Record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
//! is the case — its reader carried the `Claude-Session:` line of `aa3af07`,
//! `64c2e89`, `1cd3f99` and `191662e`, the release run it read, and rules
//! 1–10 were green on it. #448 took branch A, the amendment, and left branch
//! B, this, to Phase 9 for want of a field: record 15 names its session in
//! prose. **[Record 19](../../projects/verifications/19.%20Sprint%2020%20Independent%20Pass.md)
//! is the first record with the field**, because [construction plan 17](../../projects/planning/17.%20Sprint%2021%20Phase%209%20Pre-Release%20Construction%20Plan.md)
//! §7 step 3 asked for one *so that row 19 has a field to parse*. Branch B's
//! fetch-depth cost was paid by #453 and #484: both workflows that run this
//! file fetch full history and tags, and [`tags`] refuses a shallow clone.
//!
//! **The range** is [`release_range`]'s: from the highest `vX.Y.Z` tag below
//! the release's version to its own tag, the tags rules 11 and 12 read. **A
//! release record with no tag yet runs to `HEAD`**, so a `Draft` for the next
//! release citing a record whose reader wrote something since the last tag is
//! red on the pull request that cites it — before the tag, as #484 made rules
//! 11 and 12. Every release record from [`FIRST_GOVERNED_RELEASE`] on is read,
//! whatever its status, and a tagged one's citations are read at `HEAD` and at
//! its tag. **A cited record's readers are the union of the record at the
//! release's tag and at `HEAD`**, so neither an edit after the tag nor a
//! deletion changes a tagged release's answer; an untagged release reads
//! `HEAD` alone. The row's gate found the first version reading `HEAD` only —
//! see *Fixed at the row's gate* below.
//!
//! **"Construction" is §2's word, and it is load-bearing.** Read literally, *a
//! `Claude-Session` line in the release's range* would refuse `v0.9.0` for
//! citing record 19: its reader is in `13e1e76`, the commit that adds record
//! 19 and nothing else, because a top-level reader commits its own reading. So
//! [`is_construction`] excludes a commit whose every path is inside
//! `projects/verifications/`, and nothing else — a commit that also touches
//! any other path is construction, and so is one that touches none, such as a
//! merge.
//!
//! **The exemption, and why it is by number.** Records 01–18 carry no
//! `**Reader session:**` line, and rule 13 requires one only from
//! [`FIRST_READER_SESSION_RECORD`], record 19, on. #448's branch B asks for *a
//! reader a test can parse*, and until record 19 no record had one: recovering
//! a session from prose would be guessing at settled records, and amending
//! them is what [`FIRST_AFTERMATH_GOVERNED_RELEASE`] already declines to ask.
//! **The exemption is named, not silent**: a test counts the eighteen, so it
//! cannot grow, and a record that gains a line is read by rule 14 like any
//! other. **Its cost, stated**: record 15 fails the criterion by its own
//! finding 4 and is exempt — its §7 re-read by a second session is what met
//! the criterion, and `v0.7.0` is settled. **And rule 14 governs no release on
//! `main` today**, because no release cites record 19 yet; `v0.9.0`'s record
//! will be the first. Rule 13 governs record 19 now, and the tests that read
//! the real trailers — record 15's case over `v0.6.0..v0.7.0`, record 19's
//! reader over `v0.8.0..13e1e76` — are what keep the walk connected until then.
//!
//! **The parsing is tolerant in the directions rules 2 and 10 were taught.**
//! [`after_reader_label`] reads the label in any case, with the colon inside
//! or outside the bold, joined by a space or a hyphen, after indentation, `>`,
//! `|` and any list marker. [`session_ids`] reads a UUID in either case and a
//! claude.ai session as its `session_…` token, as a URL, a bare token, a link
//! or in backticks. A citation is read through [`normalised_citation`], so
//! `./20…` and `%32%30…` are record 20. **Every reader line counts**, so a
//! second reader cannot hide behind a first, and a line naming no session —
//! `<your id>`, a truncated ID, the nil UUID — is refused by rule 13.
//!
//! **Probes, committed.** `a_reader_line_is_read_under_any_spelling_or_marker`
//! sends 22 spellings of record 19's line and three of record 15's session,
//! and five mentions that are not labels, record 19's own §1 sentence among
//! them. `every_reader_line_is_read_and_each_names_a_session` sends two
//! readers under two spellings and eight lines naming nothing.
//! `rule_13_judges_a_record_by_its_number` holds 19, 20 and 99 and exempts 15
//! and 18, and reads record 19 on disk as exactly its reader.
//! `a_session_line_is_read_as_its_session` reads three session lines — any
//! case, indented, CRLF — and not one quoted mid-line.
//! `only_a_commit_confined_to_verification_records_is_not_construction` and
//! `a_release_range_runs_from_the_previous_tag_to_its_own` pin the two
//! definitions. **Against the real trailers**:
//! `record_15_s_reader_is_found_in_the_trailers_of_v0_7_0_s_range` finds all
//! four of finding 4's commits for a synthetic record naming record 15's
//! reader; `rule_14_refuses_a_draft_citing_a_range_author_before_its_tag`
//! refuses a synthetic `Draft` `v0.9.0` citing a record whose reader wrote
//! #560–#562, under three spellings of the citation, over `v0.8.0..HEAD`;
//! `rule_14_reads_a_tagged_release_over_its_range_and_at_its_tag` refuses
//! record 15's reader over `v0.6.0..v0.7.0` through a citation only the tag's
//! record holds. Each has its control: a session in no commit, record 19
//! cited, a release below the floor, the record at `HEAD` citing nothing.
//!
//! **Seen red.** Baseline before the change: 36 passed. After: 49. Fourteen
//! mutations, each applied alone to this file, the suite run, and the file
//! restored — every one red:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | Every commit is construction | `only_a_commit_…_is_not_construction`, `record_19_s_reader_recorded_its_reading_and_built_nothing`, `rule_14_refuses_a_draft_…` (record 19 cited) |
//! | 2 | A commit changing no path is not construction | `only_a_commit_…_is_not_construction` |
//! | 3 | The label matched in its house case only | `a_reader_line_is_read_under_any_spelling_or_marker` |
//! | 4 | No list marker stripped before the label | the same, `every_reader_line_is_read_…`, `record_15_s_reader_is_found_…` |
//! | 5 | Only the first reader line read | `every_reader_line_is_read_…` |
//! | 6 | The nil UUID read as a session | `every_reader_line_is_read_…` |
//! | 7 | A claude.ai session not read | five: the three parser tests, `record_15_s_reader_is_found_…`, `rule_14_reads_a_tagged_release_…` |
//! | 8 | The `Claude-Session` key in its house case only | `a_session_line_is_read_as_its_session` |
//! | 9 | The range from the lowest tag below | `a_release_range_…`, both `rule_14_…` walk tests |
//! | 10 | An untagged release runs to the newest tag, not `HEAD` | `a_release_range_…`, `rule_14_refuses_a_draft_…` |
//! | 11 | A tagged release's citations at the tag ignored | `rule_14_reads_a_tagged_release_…` |
//! | 12 | [`FIRST_READER_SESSION_RECORD`] raised to 20 | `rule_13_judges_a_record_by_its_number` |
//! | 13 | Rule 14 reads `Final` records only | `rule_14_refuses_a_draft_…` |
//! | 14 | A `>` or `|` not stripped before the label | `a_reader_line_is_read_under_any_spelling_or_marker` |
//!
//! **Probes on disk**, each a synthetic `20. A Probe Pass.md` and a `Draft`
//! `09. Release v0.9.0.md` citing it, planted, run against the binary before
//! the change and after it, and removed. The range author is
//! `8b90e70f-…-b04e6f3336c4`, construction plan 17's author, in the
//! `Claude-Session:` lines of #560, #561, #562 and nine commits before them
//! since `v0.8.0`:
//!
//! | Record 20, and the citation | Before | After |
//! |---|---|---|
//! | The range author under a `- ` marker, the label spelt `**Reader Session**:`, the ID in backticks | 36 of 36 | red: rule 14, twelve commits named |
//! | The house line; cited as `./20.%20…` | 36 of 36 | red: rule 14 |
//! | The house line; cited as `%32%30.%20…` | 36 of 36 | red: rule 14 |
//! | A clean reader, then the range author on a second line under `* ` | 36 of 36 | red: rule 14 |
//! | The label upper-case in a table row, the UUID upper-case | 36 of 36 | red: rule 14 |
//! | No reader line | 36 of 36 | red: rule 13, *no `**Reader session:**` line* |
//! | `**Reader session:** <your id>` | 36 of 36 | red: rule 13, quoting the line |
//! | Record 19 cited, not record 20 | 36 of 36 | 49 of 49 |
//! | A session in no commit | 36 of 36 | 49 of 49 |
//!
//! **Positive control, last**: record 20 with the house line naming the range
//! author, cited in the house spelling — the shape #549's *Done when* names.
//! Before: 36 of 36. After: red on
//! `no_reader_of_a_cited_record_wrote_the_release_s_construction` alone,
//! naming `970ee0c`, `2748312`, `ab51a03` and the rest over `v0.8.0..HEAD`,
//! and the other 48 green. Both files were removed and the tree left as it
//! was.
//!
//! **Added at the row's gate**, each seen red under a mutation and restored:
//! `a_session_line_matches_the_reader_whichever_form_each_side_writes` joins
//! the two parsers at the seam — a URL trailer against a bare-token reader and
//! the reverse, an upper-case UUID against one in braces and the reverse, the
//! key in lower case, before a space and colon, with trailing whitespace — and
//! holds four non-matches: a token's case, a UUID without hyphens,
//! `Claude-Session-Id:`, a bulleted line (red: a URL's token not read; a token
//! lower-cased). `a_squash_s_every_session_line_is_read_from_the_log` reads
//! `886ab70`, a real squash of two sessions, from `git log` (red: only a
//! message's first session line read).
//! `a_record_cited_by_two_releases_is_read_against_each_range` holds one
//! record under two releases, its reader clean in the first range and a
//! builder in the second (red: the range ignores the previous tag).
//!
//! **Fixed at the row's gate**, three findings in rule 14 as first written:
//!
//! - **F1: a test that went red on the tag it was written for.**
//!   `rule_14_refuses_a_draft_citing_a_range_author_before_its_tag` read the
//!   real tags and asserted the range `v0.8.0..HEAD` for a synthetic `Draft`
//!   `v0.9.0`. With a `v0.9.0` tag present the range is `v0.8.0..v0.9.0`, so
//!   the suite — and `release-tag-gate.yml` — would have gone red on the real
//!   tag push and every run after. `judge_readers` now reads only the tags
//!   below a version the test names. **Seen**: a `git clone --shared` scratch
//!   copy with a lightweight `v0.9.0` on `HEAD`, both binaries run against it
//!   through `GIT_DIR`, the real repository untagged. The binary before the
//!   fix: the test red, naming `970ee0c` and the rest *in v0.8.0..v0.9.0*.
//!   After: the test green, and 52 of 54 — the two red are rules 11 and 12,
//!   rightly, because that scratch tag's tree holds no record 09.
//! - **F2: a tagged release read its cited records at `HEAD`.** An edit to the
//!   reader line after the tag, or deleting the record, turned a release red
//!   at its tag green. [`readers_who_built`] now takes the union of the record
//!   at the tag and at `HEAD`, and refuses a record cited at the tag that the
//!   tag's tree does not hold. `rule_14_reads_a_tagged_release_s_record_as_it_stood_at_the_tag`
//!   sends the gate's T-a (edited at `HEAD`) and T-b (deleted at `HEAD`), a
//!   line added after the tag, a record missing from the tag, and the
//!   controls: a reading cited only after the tag, read from `HEAD`, clean and
//!   not.
//! - **F3: the range log was split on `\x1e` and `\x1d`**, which a message
//!   may carry: a `\x1d` above the `Claude-Session:` line sent the session to
//!   the paths. [`range_commits`] now runs two `-z` logs, and git refuses a
//!   NUL in a message. `a_separator_byte_in_a_message_does_not_hide_its_session`
//!   sends [`parsed_range_log`] such a message, and a merge with no paths.
//!
//! **Re-run after the fixes: all fourteen mutations above are still red**, and
//! some redden more tests than they did: 1 also the separator test; 7 six
//! tests; 8 the gate's seam test; 9 four; 10 three and 13 two, the gate's
//! two-release test among them. Four more, each alone:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 15 | Rule 14 as it was before the gate: `HEAD` only, a missing record skipped | `rule_14_reads_a_tagged_release_s_record_as_it_stood_at_the_tag` |
//! | 16 | A record cited at the tag and missing there skipped | the same |
//! | 17 | A message cut at its first `\x1d` or `\x1e`, as the old split read it | `a_separator_byte_in_a_message_does_not_hide_its_session` |
//! | 18 | `judge_readers` reads every tag | **none, 54 passed** — no `v0.9.0` tag exists yet; the scratch-clone run above is what shows it |
//!
//! **The positive control, re-run last after the fixes**: the same planted
//! record 20 and `Draft` record 09 as above, red on
//! `no_reader_of_a_cited_record_wrote_the_release_s_construction` alone,
//! naming the same twelve commits over `v0.8.0..HEAD`, with the other 53
//! green. Both files were removed.
//!
//! **Stated limits.**
//!
//! - **A reader in no `Claude-Session:` line cannot be matched.** A person, or
//!   a commit carrying no line: `check-commit-messages.sh` has refused a
//!   commit co-authored by Claude without one since
//!   [#475](https://github.com/sujanto-gaws/kelir/issues/475), and a commit
//!   not co-authored by Claude carries none.
//! - **A record that names the wrong session passes.** Rule 14 reads what the
//!   record says; the reader's §1 prints `CLAUDE_CODE_SESSION_ID` before it
//!   reads, and the record copies it. A subagent carries its dispatcher's ID
//!   (§2 (b)), so a dispatched reader names its dispatcher — and is refused
//!   when the dispatcher built anything in the range, which is right.
//! - **The release's range, not the range the record read.** A reader who
//!   built something in the release outside what it read is refused. That is
//!   stricter than §2's *the sprint's range*, and costs a refusal, not a pass.
//! - **A commit that touches a verification record and anything else is
//!   construction**, however small the other change; and a `Claude-Session:`
//!   line quoted at the start of a line in a message counts as that commit's.
//!   Both cost a refusal, not a pass.
//! - **The exemption is by folder, not by "the reader's own record"**: any
//!   commit confined to `projects/verifications/` is excluded, so a reader
//!   whose findings drove fixes others wrote can still read the release.
//! - **A line that opens with the label and names no session is refused**,
//!   including prose that happens to start `Reader session:`. From record 19
//!   on that costs a refusal by rule 13. Below it, rule 14 skips such a
//!   record, as it skips one with no line.
//!
//! # Rule 10, a lazy line at column 0, 2026-10-29 (#563)
//!
//! The `test-engineer` gate on [#486](https://github.com/sujanto-gaws/kelir/issues/486):
//! [`follow_up_block`] ended the block at the first non-blank line not
//! indented with a space or a tab, and so at a wrapped line written back at
//! column 0. **CommonMark reads that line as a lazy continuation** of the row
//! above it, and the list goes on. Under `two:`, record 07's filed row, a
//! column-0 wrapped line and record 07's unfiled row under `  * ` (P27) or
//! `  - ` (P28) **passed**, and so did the same with the wrapped line indented
//! only by a non-breaking space (P29). The stated limit named a column-0
//! sibling item, and none of the three is one. **It predates #486**: P28's
//! marker is the `- ` the rule has always read.
//!
//! **The fix is [`starts_a_block`].** A line at column 0 still ends the block
//! after a blank line, which is where records 06 to 09 put their closing
//! paragraph, and when it starts a block of its own: a list marker, `>`, an
//! ATX heading, a fence or a thematic break. Any other line is joined to the
//! item above it, and the walk reads on. A line led by a non-breaking space or
//! other Unicode whitespace is at column 0, as it is to CommonMark, so it is
//! text whatever follows the whitespace.
//!
//! **Probes, committed.** `a_lazy_line_at_column_0_does_not_hide_the_rows_after_it`
//! sends P27, P28 and P29, then P29 with two em spaces, P29 with a `* ` after
//! the non-breaking space, a column-0 `#404`, which is not a heading, and
//! `<details>`, a stated limit. Each is refused, quoting the row, and each has
//! a control with the later row filed, which is accepted. It also sends two
//! lazy lines under the answer. `a_column_0_line_that_ends_the_list_still_ends_the_block`
//! sends P30, a column-0 line after a blank line (plain, and led by a
//! non-breaking space), and fourteen block starts directly after a row. Each
//! is accepted, with the unfiled row under it unread.
//!
//! **Seen red.** Baseline before the change: 54 passed. The two new tests run
//! against it: the first was red on P27 with `Unfiled([])`. Run one by one,
//! every probe in it passed the old rule, and the answer with lazy lines read
//! `Unreadable`. The second was green, because it holds edges the old rule
//! already drew; mutations 3, 4, 8 and 9 below are its reds. After: 56. Nine
//! mutations, each applied alone, the suite run, and the file restored:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | A column-0 line ends the block, as before | `a_lazy_line_…` |
//! | 2 | A lazy line read as a row | `a_lazy_line_…` (a second unfiled row) |
//! | 3 | A blank line before column 0 no longer ends the block | `a_column_0_line_…` (P30) |
//! | 4 | A column-0 list marker no longer ends it | `a_column_0_line_…`, and `the_shapes_rule_10_accepts_are_still_accepted` (record 02's next item) |
//! | 5 | [`starts_a_block`] reads a block after Unicode whitespace | `a_lazy_line_…` (`* ` after a non-breaking space) |
//! | 6 | Unicode whitespace read as indentation | both new tests |
//! | 7 | Any line opening `#` is a heading | `a_lazy_line_…` (`#404`) |
//! | 8 | A bare marker not read | `a_column_0_line_…` (`-`) |
//! | 9 | No thematic break | `a_column_0_line_…` |
//!
//! **Historic sweep.** `projects/releases/` and `projects/verifications/`
//! were restored from each of the 86 first-parent `main` commits that touched
//! them, up to `e2b0c4d`, into a scratch tree, and the suite run over each
//! with the test binary before the change and after it. **No test the two
//! share changed verdict on any of the 86**, and both new tests were green on
//! every tree, since neither reads a file. The 25 trees since `13e1e76` are
//! green under both binaries; older trees are red under both, for rules and
//! fixtures younger than the tree, as #486's and #483's sweeps found.
//!
//! **Positive control, last.** A wrapped line at column 0 and then
//! `  * **A probe follow-up, unfiled** · **reproduced** · **not yet filed**`,
//! written under record 09's last row in a scratch copy of the tree: the
//! binary before the change passed it, 54 of 54. After: `a_final_record_names_an_issue_for_every_follow_up`
//! red, quoting the row, and the other 55 green. With a line holding only a
//! non-breaking space put above the wrapped line, both binaries passed it,
//! which is the first stated limit rule 10 now names.
//!
//! # Rules 1, 2 and 7, the Independent pass row, 2026-10-29 (#568)
//!
//! The `test-engineer` gate on [#483](https://github.com/sujanto-gaws/kelir/issues/483):
//! rules 2 and 7 read every `verifications/` path in a record's body. A
//! record whose *Independent pass* row copied record 15, which `v0.7.0` had
//! cited, passed both whenever record 19's path stood anywhere else in it —
//! in a padded code span in prose (the gate's P3: 29 of 29 green), a link's
//! title, a second `(…)` after a link, a fenced block, or a prose link. **It
//! predates #483**: the rules read the whole body before it too.
//!
//! **The fix is a second reader, not a narrower [`citations`].**
//! [`pass_row_citations`] finds the `## Pre-flight` table's rows whose first
//! cell is *Independent pass* ([`pass_rows`]), outside fences, and reads in
//! them only the destinations a renderer links ([`link_destinations`]): an
//! inline link's, its title skipped, and a reference link's, from its
//! definition, with code spans blanked first. (The `test-engineer` gate
//! tightened it: see the next section.) Rules 1, 2 and 7 read it from
//! [`FIRST_PASS_ROW_RELEASE`], `v0.5.0`, the first record with the row; rule
//! 12's forms of them read it through [`refused_at_tag`] and
//! [`earlier_releases`]; and so the *seen* set and the high-water mark are
//! rows too. Records 03 and 04 cite their pass elsewhere and are read whole,
//! as before. **[`citations`] is unchanged**, and rules 6, 13 and 14 keep it:
//! rule 14 must not read less, because a narrower reader there could miss a
//! reader who built the release. A record with no row is refused by rule 1
//! naming the row, rather than as citing nothing.
//!
//! **Probes, committed.** `rules_2_7_and_12_read_only_the_independent_pass_row`
//! sends a `v0.8.0` whose row copies record 15 after a `v0.7.0` citing it,
//! with record 19 in ten places a reader does not follow as the row's link:
//! P3's padded code span in prose, a title, a second target, a fenced fake
//! row, a padded code span and a link in a code span in the row, a prose
//! link, a definition the row does not use, a *Tag pushed* row naming the
//! pass row (record 09's Ship row has the shape), and an *Independent pass*
//! row in another section. Each is refused by rules 2, 7 and 12. The
//! controls, a new link inline, beside the copied one and by reference, are
//! accepted, and so is a `v0.8.0` citing record 16 that `v0.7.0` linked only
//! in prose. `the_independent_pass_row_is_read_from_the_pre_flight_section`
//! reads the row in every reference form and its first cell in any case, and
//! reads no image, angle-bracket destination, fenced definition or undefined
//! label; it finds no row under another label, in another section or in a
//! fence, and pins the four stated limits. `the_records_from_v0_5_0_on_cite_their_pass_in_the_row`
//! reads records 05 to 09 from disk as their rows cite, 09 to 21, and finds
//! no row in 03 or 04. `a_record_is_read_by_its_row_from_v0_5_0_on` sends
//! record 03's and record 04's shapes, accepted at `v0.3.0` and `v0.4.0`, and
//! refused from `v0.5.0` by rules 1 and 12 naming the row.
//! `rule_14_reads_a_citation_outside_the_independent_pass_row` holds rule
//! 14's reach: a row citing record 19 and a prose link to a record whose
//! reader built the range.
//!
//! **Seen red.** Baseline before the change: 56 passed. With
//! [`pass_row_citations`] stubbed to answer the whole body — the reading rules
//! 1, 2 and 7 did — four of the five new tests were red. Run one by one, all
//! ten probes passed rules 2, 7 and 12, and record 05's row read 09 and 10.
//! The rule 14 test was green, as it must be against rule 14 unchanged; its
//! red is mutation 12. After: 61. Fifteen mutations, each applied alone, the
//! suite run, and the file restored:
//!
//! | # | Mutation | Red |
//! |---|---|---|
//! | 1 | The row reader reads the whole body | four of the new tests |
//! | 2 | A title read with the destination | `rules_2_7_and_12_…` |
//! | 3 | Code spans read | `rules_2_7_and_12_…` |
//! | 4 | Fenced lines read as rows | `rules_2_7_and_12_…`, `the_independent_pass_row_…` |
//! | 5 | Fenced definitions read | `the_independent_pass_row_…` |
//! | 6 | Rows read past `## Pre-flight` | `rules_2_7_and_12_…`, `the_independent_pass_row_…` |
//! | 7 | Any cell naming the pass row | the same two |
//! | 8 | [`FIRST_PASS_ROW_RELEASE`] lowered to `v0.3.0` | `a_governed_release_cites_a_verification_record`, naming records 03 and 04, and `a_record_is_read_by_its_row_…` |
//! | 9 | [`earlier_releases`] reads the whole body | `rules_2_7_and_12_…` (record 16 in `v0.7.0`'s prose) |
//! | 10 | [`refused_at_tag`] compares the whole body | `rules_2_7_and_12_…` |
//! | 11 | [`refused_at_tag`] asks only whether the body cites anything | `a_record_is_read_by_its_row_…` |
//! | 12 | Rule 14 reads the row | `rule_14_reads_a_citation_outside_…` |
//! | 13 | Every definition read | `rules_2_7_and_12_…` |
//! | 14 | An image read as a link | `the_independent_pass_row_…` |
//! | 15 | A second target read | `rules_2_7_and_12_…` |
//!
//! **Mutation 11 had nothing to redden it in the first version of the
//! tests**, found by reading [`refused_at_tag`] rather than by running it: a
//! record with no row and a prose citation would have passed rule 12. The
//! rule 12 assertion in `a_record_is_read_by_its_row_…` was added for it.
//!
//! **Historic sweep, over both changes**: the same 86 trees, the binary from
//! before #563 against the binary after this change. **No test the two share
//! changed verdict on any of the 86**, and the 25 trees since `13e1e76` are
//! green under the binary before. Two new tests read the disk and are red on
//! older trees, as #483's `a_citation_outside_the_verifications_folder_is_refused`
//! was: `the_records_from_v0_5_0_on_cite_their_pass_in_the_row` on the 79
//! before `f42a4c4`, where record 09's row first cited record 21, and
//! `rules_2_7_and_12_read_only_the_independent_pass_row` on the 61 before
//! `13e1e76`, which added record 19: its controls cite record 19, and rule 12
//! resolves it on disk.
//!
//! **Positive control, last.** In a scratch copy of the tree, a synthetic
//! `25. A Probe Pass.md` whose reader is in no commit, and a `Final`
//! `10. Release v0.10.0.md` with the Aftermath `none`, run against the binary
//! before both changes and after them:
//!
//! | Record 10 | Before | After |
//! |---|---|---|
//! | The row links record 25 | 54 of 54 | 61 of 61 |
//! | The row copies record 21, and prose links record 25 | 54 of 54 | red: `each_release_brings_a_pass_no_earlier_release_cited`, `each_release_cites_a_record_written_after_every_earlier_citation` |
//! | No *Independent pass* row, and prose links record 25 | 54 of 54 | red: `a_governed_release_cites_a_verification_record`, naming the row |
//!
//! Nothing else was red, and the scratch copy was removed.
//!
//! # The `test-engineer` gate on #563 and #568, 2026-10-29
//!
//! Each shape below was rendered by GitHub's own Markdown endpoint and set
//! beside what the readers took in.
//!
//! **Eight rows the row reader read a link from where GitHub draws none**,
//! each a copied row that passed rules 2, 7 and 12 with record 19 beside it:
//! a `|` in a link's text or in its title, which splits the cell before any
//! link is read; an HTML comment, or a tag's attribute, in the row; a fake
//! row in an HTML comment block; a fake row after a fence line with text
//! after it, or after one indented four spaces, neither of which closes the
//! block; and a row under a heading indented two spaces, which ended no
//! section. **Fixed**: [`cells`] splits the row as GitHub does,
//! [`without_code_or_html`] blanks raw HTML as well as code spans,
//! [`rendered_lines`] skips comment blocks and closes a fence only as
//! CommonMark does, and [`section_title`] reads a heading indented up to
//! three spaces. **And one for rule 10**: a column-0 ```` ```a`b ```` is text,
//! since a backtick fence's info string holds no backtick, yet it ended the
//! follow-up block and hid the row after it; [`opening_fence`] decides now.
//! Each is a probe in `rules_2_7_and_12_…` or `a_lazy_line_…`, red before the
//! fix. The shapes left unparsed are in the stated limits.
//!
//! **Mutations.** Forty-six, each applied alone and the suite run: the
//! criteria's eleven, all red, and thirty-five more drawn from where
//! CommonMark and the code could part. Twenty-four survived the tests as
//! built. Twenty-two are red now, on probes added to the five tests, and
//! `governed_from` was split from [`governed`] so that a fixture reaches rules
//! 2 and 7 at `HEAD`: reading the whole body there had survived every test.
//! Two are equivalent. Reading an angle-bracket destination differs only for
//! `(<…verifications/NN….md#f>)`, which GitHub does link, so it would read a
//! link the stated limit ~~leaves to~~ left to
//! [#623](https://github.com/sujanto-gaws/kelir/issues/623), which read it for
//! rule 14 and not for the row (restated 2026-12-19). Leaving a
//! destination's parentheses unbalanced differs only for a name holding `(`
//! before `.md`, which no verification record has, and rule 6, reading every
//! citation, refuses such a citation either way. Seven more undo the fixes one
//! at a time, and each is red.
//!
//! # Rule 14, a citation the scan could not parse, 2026-12-19 (#623)
//!
//! [Record 20](../../projects/verifications/20.%20Sprint%2021%20Independent%20Pass.md)'s
//! finding 6, from attacking #596 as a control. **Rule 14 checks the readers
//! of the records [`citations`] reads, and it read two spellings as
//! nothing**: `[x](<../verifications/NN. Name.md>)`, where the scan stopped at
//! the first space, and `<a href="…">`, where a quote followed `.md`. GitHub
//! links both. A record cited that way beside one cited the house way kept
//! every rule green, whoever its reader was: probe P5 cited a record whose
//! reader had twelve construction commits in the range, and rule 14 passed.
//!
//! **[`citations`] reads both now**, through [`angle_bracketed`] and
//! [`href_values`], and reads a citation ending a CRLF line without its `\r`.
//! Rules 6 and 13 read the same set, so a record cited in these forms must
//! exist and its reader is checked. **The row reader is not changed**:
//! [`pass_row_citations`], rules 1, 2 and 7's from [`FIRST_PASS_ROW_RELEASE`]
//! on, still reads neither form, and its stated limit above stands.
//!
//! **Seen red.** With the two new readers' results dropped and `\r` taken
//! out of the bounds, *a citation in angle brackets or an href is read*,
//! *rule 6 resolves a citation in angle brackets or an href* and *rule 14
//! reads a record cited in angle brackets or an href* fail, and the other 74
//! tests pass.
//!
//! **No record changes verdict.** The old scan and the new one were run over
//! the 10 release records at `HEAD` and over all 64 files in
//! `projects/releases/` at the 10 tags, `v0.1.0` to `v1.0.0`, and read the
//! same citations from every one.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::process::Command;

/// The first release governed, as `(major, minor, patch)`.
///
/// `v0.3.0` is the first release whose record cites a verification record, and
/// every release since has cited one no earlier release did. **Lowering this is
/// a claim that `v0.1.0` or `v0.2.0` should have cited a record that did not
/// exist when they were tagged.**
const FIRST_GOVERNED_RELEASE: (u32, u32, u32) = (0, 3, 0);

/// The first release whose Aftermath is governed by rule 10, as
/// `(major, minor, patch)`.
///
/// **Higher than [`FIRST_GOVERNED_RELEASE`], and it has to be.** Rule 10 reads
/// a section shape that did not exist for most of this project's life:
///
/// - `05` has **no Aftermath section at all**.
/// - `04`'s Aftermath is a numbered list of prose findings, no issue links.
/// - `02` and `03` put their follow-ups inline on the `- **Follow-ups filed:**`
///   line, with no rows beneath it.
/// - `01` and `06` have rows, and most of them open with bold prose rather than
///   with an issue — `**A frontend image has no version identity.**` is a
///   follow-up that became [#362](https://github.com/sujanto-gaws/kelir/issues/362)
///   months later, and the row never learned.
///
/// **The template's own rule is that a settled record is not amended** — it
/// says so twice, about record 06 and about the status line — so a floor low
/// enough to reach those records would demand exactly the edit the house
/// forbids, and would be red on the tree as it stands rather than on anything
/// anybody did wrong.
///
/// `v0.7.0` is the first record written after
/// [#382](https://github.com/sujanto-gaws/kelir/pull/382) put *reproduced or
/// only observed* in the template, which is the convention this rule extends.
///
/// # The honest cost: this governs one record today
///
/// The module doc above says a floor at the next release would govern **zero**
/// records and could only ever be red against something planted. **One is not
/// zero, and the difference is the whole argument for this floor:** record 07
/// is the case that earned the rule, it was **red** at `00a27b4` where the row
/// read `not yet filed`, and it is **green** now that the row cites
/// [#440](https://github.com/sujanto-gaws/kelir/issues/440). A real red and a
/// real green on a real record, rather than a synthetic pair.
///
/// **Raising this is a claim that a settled record should be edited. Lowering
/// it is the same claim about an older one.**
const FIRST_AFTERMATH_GOVERNED_RELEASE: (u32, u32, u32) = (0, 7, 0);

/// The first tag rules 11 and 12 read, as `(major, minor, patch)`.
///
/// **Higher than [`FIRST_GOVERNED_RELEASE`], because the order it checks was
/// not kept before it.** `git ls-tree v0.6.0 projects/releases/` lists records
/// 01–05: record 06 was written after its tag, so `v0.6.0`'s commit carries no
/// record to read. `v0.7.0`'s carries record 07 as a `Draft` citing record 15,
/// and `v0.8.0`'s carries record 08 as a `Draft` citing records 16 and 17.
///
/// **Lowering this is a claim that a settled tag should be moved.** Raising it
/// is a claim that `v0.7.0` or `v0.8.0` did not cite its pass before it tagged,
/// and both did.
const FIRST_TAG_GOVERNED_RELEASE: (u32, u32, u32) = (0, 7, 0);

/// The first release whose citations rules 1, 2 and 7 read from its
/// *Independent pass* row alone, as `(major, minor, patch)`
/// ([#568](https://github.com/sujanto-gaws/kelir/issues/568)). Rules 6, 13
/// and 14 read every citation in the body, at any version.
///
/// **Higher than [`FIRST_GOVERNED_RELEASE`], because the row is younger than
/// the gate.** [Record 03](../../projects/releases/03.%20Release%20v0.3.0.md)
/// cites its pass in a prose link below its Ship table, and
/// [record 04](../../projects/releases/04.%20Release%20v0.4.0.md) in its *Docs
/// current* row. Neither has an *Independent pass* row, so reading only the
/// row would leave both citing nothing, and rule 1 would refuse two settled
/// records. [Record 05](../../projects/releases/05.%20Release%20v0.5.0.md) is
/// the first with the row, and from it on every record's row cites its pass:
/// 05 cites record 09, 06 cites 13, 07 cites 15, 08 cites 16 and 17, and 09
/// cites 19, 20 and 21.
///
/// **Lowering this is a claim that records 03 and 04 should be amended.
/// Raising it lets a record from `v0.5.0` on pass rules 2 and 7 on a citation
/// outside its row again.**
const FIRST_PASS_ROW_RELEASE: (u32, u32, u32) = (0, 5, 0);

/// The Aftermath heading rule 10 looks for.
const AFTERMATH_HEADING: &str = "## Aftermath";

/// The line beneath it that rule 10 reads, and the rows it governs are the ones
/// indented under this one.
const FOLLOW_UPS_LABEL: &str = "- **Follow-ups filed:**";

/// The prefix of an issue link, as the records write it.
///
/// **`/issues/` and not `/pull/`, deliberately.** A follow-up is an issue
/// somebody can be assigned and can close; a pull request is the change that
/// closed one. Record 07's own bad row cited
/// [#367](https://github.com/sujanto-gaws/kelir/pull/367) — *the guard that was
/// bypassed* — which is a useful thing to say and is not a filed follow-up.
const ISSUE_URL: &str = "https://github.com/sujanto-gaws/kelir/issues/";

/// A record is governed once it says the release happened.
///
/// **A record is `Draft` while the run is in flight and `Final` when it is
/// done**, so governing `Final` alone is what makes this a gate rather than an
/// obstruction: the checklist can be worked through with the pass still
/// outstanding, and the record cannot be closed until it is not.
const FINAL: &str = "Final";

/// Every status a release record's header may state.
///
/// # Why a vocabulary, and why these two words
///
/// Before [#412](https://github.com/sujanto-gaws/kelir/issues/412) the detector
/// read whatever the header said and compared it to `Final`. **Anything else
/// was ungoverned rather than wrong**, so a record that replaced the `·`
/// separator with a pipe left `Final | **Last updated:** …` in the status, did
/// not equal `Final`, and shipped outside the gate with every rule green. That
/// is door C of [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// finding 3, and rule 8 is the answer: a status this file cannot recognise is
/// a failure naming the record, not a free pass.
///
/// **The words are `Draft` and `Final`, and somebody had to choose.** The
/// checklist template said three different things at once — its own header read
/// `Template`, the specimen header it hands every copy read `In progress`, and
/// its note under the Pre-flight table said *`Draft` is where a release run
/// lives while it is worked*. [Record 07](../../projects/releases/07.%20Release%20v0.7.0.md)
/// used `Draft`. **`In progress` was borrowed from the wrong vocabulary**: it
/// is [sprint plan](../../projects/planning/01.%20Sprint%20Plan.md) §2's word
/// for a sprint item whose author is also its only verifier, which is a
/// judgement about a piece of work rather than a stage of a release run. The
/// template was corrected to the note it already carried, in the change that
/// added this rule.
///
/// `Template` is deliberately outside the vocabulary. The template file itself
/// is never walked — rule 5 exempts it by name — so the only file this can
/// refuse is a *copy* that kept the preamble, which is exactly finding 8.
const RECORD_STATUSES: [&str; 2] = ["Draft", FINAL];

/// The label a record's header status line opens with.
const STATUS_LABEL: &str = "**Status:**";

/// The one file in `projects/releases/` that is not a release record.
const RELEASE_TEMPLATE: &str = "00. Release Checklist Template.md";

/// Where the records a release cites are looked for.
const VERIFICATIONS: &str = "projects/verifications";

/// Where the release records live, and so what their relative links start
/// from.
const RELEASES: &str = "projects/releases";

/// A release as the walks below carry it: version, file name, and the
/// verification records it cites.
type Release = ((u32, u32, u32), String, BTreeSet<String>);

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate has a parent")
        .to_path_buf()
}

/// The version a release record's file name states, if the name is in the
/// house shape `NN. Release vX.Y.Z.md`.
///
/// # Why this is strict
///
/// It searched the name for the substring `Release v` until
/// [#412](https://github.com/sujanto-gaws/kelir/issues/412), and anything that
/// did not contain it answered `None` — which the walk read as *this file is
/// not a release record* and skipped in silence. **`09. Release 9.9.10.md`,
/// with the `v` dropped, was therefore in no walk at all**: not in
/// [`release_records`], so not in rules 1, 2 or 3, and not in rule 4 either, so
/// nothing observed that a release record had escaped every rule. That is door
/// B of [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// finding 3.
///
/// `None` still means *skip*; what changed is that rule 5 walks the directory
/// separately and refuses anything it finds that is neither the template nor a
/// name this function accepts. **A `None` is now a failure somewhere**, which
/// is the property door B exploited the absence of.
fn release_version(name: &str) -> Option<(u32, u32, u32)> {
    let stem = name.strip_suffix(".md")?;
    let (number, title) = stem.split_once(". ")?;

    if number.len() != 2 || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    let digits = title.strip_prefix("Release v")?;
    let mut parts = digits.split('.');

    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;

    if parts.next().is_some() {
        return None;
    }

    Some((major, minor, patch))
}

/// The `NN` a numbered record's file name opens with.
///
/// Both folders number their records in the order they are written, which is
/// what rule 7 compares. It reads the same answer off
/// `15.%20Sprint%2016%20Independent%20Pass.md` and
/// `15. Sprint 16 Independent Pass.md`, and since
/// [#483](https://github.com/sujanto-gaws/kelir/issues/483) rule 7 hands it
/// the second: the name [`normalised_citation`] resolved, not the text of the
/// link, which read nothing off `./15…` or `%31%35…`.
fn record_number(name: &str) -> Option<u32> {
    let (number, _) = name.split_once('.')?;

    if number.len() != 2 || !number.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }

    number.parse().ok()
}

/// One hexadecimal digit as a number.
fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// A percent-encoded link target as the file name it points at.
///
/// The links in the records are written by copying a path out of the editor,
/// so the spaces arrive as `%20` and nothing else is ever encoded. This decodes
/// any `%XX` all the same, and leaves a stray `%` alone rather than failing —
/// **a citation this cannot decode should be reported by rule 6 as a file that
/// does not exist, which names the path, rather than by a panic here, which
/// names this function.**
///
/// Bytes rather than `str` slicing on purpose: `&path[at + 1..at + 3]` panics
/// when the `%` is followed by a multi-byte character, and a malformed citation
/// is the one input this is guaranteed to meet.
fn percent_decoded(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;

    while at < bytes.len() {
        if bytes[at] == b'%' && at + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (hex_digit(bytes[at + 1]), hex_digit(bytes[at + 2])) {
                out.push(high * 16 + low);
                at += 3;
                continue;
            }
        }

        out.push(bytes[at]);
        at += 1;
    }

    String::from_utf8_lossy(&out).into_owned()
}

/// The status a record's **header line** states, if it states one.
///
/// # Why the line rather than the body
///
/// This asked whether the body *contained* `**Status:** Final` until
/// [#406](https://github.com/sujanto-gaws/kelir/pull/406). A record that quoted
/// that string in prose — as every copy of the checklist template did, in the
/// closing line telling the reader to set it — **enrolled itself in this gate
/// before the release happened**, and then failed rule 2 against citations it
/// was only listing. [Record 07](../../projects/releases/07.%20Release%20v0.7.0.md)
/// is where that was found, on the first record copied since this file landed.
///
/// **The template escaped and its copies did not**, because [`release_version`]
/// reads a version out of the file name and the template has none. So the
/// defect was invisible in the file that carried it.
///
/// # What matching the line buys
///
/// A record can now say anything it likes about the header — quote the rule,
/// explain the gate, carry a note like this one — and only the line that *is*
/// the header decides. A blockquoted mention (`> **Status:** Final`) does not
/// match either, because the marker must open the trimmed line and `>` is not
/// trimmed away. **That claim is now asserted rather than only written down**
/// ([finding 9](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)):
/// a mutation that also stripped a leading `>` left all six tests green,
/// because the regression test's blockquoted line failed the label match with
/// or without it.
///
/// # "The first matching line is the header" is now a rule rather than an
/// assumption
///
/// It used to be justified by construction — the header sits under the title,
/// above everything a record has to say. **A verbatim copy of the checklist
/// template has two**, its own and the specimen's, and this read the wrong one:
/// finding 8. [Rule 9](crate) refuses a record with more than one, so taking
/// the first is now safe because there is only ever one to take.
///
/// **The label is not trimmed after stripping and does not need to be**: the
/// return trims both ends, which a mutation found by coming back green — the
/// inner `trim_start` it removed changed no answer, because it was dead. That
/// is the finding §2.9 asks to be recorded rather than tidied away.
fn header_status(body: &str) -> Option<&str> {
    let line = body
        .lines()
        .find(|line| line.trim_start().starts_with(STATUS_LABEL))?;

    let rest = &line.trim_start()[STATUS_LABEL.len()..];
    let end = rest.find('\u{b7}').unwrap_or(rest.len());

    Some(rest[..end].trim())
}

/// How many lines of a record open with the header label.
fn header_status_lines(body: &str) -> usize {
    body.lines()
        .filter(|line| line.trim_start().starts_with(STATUS_LABEL))
        .count()
}

/// Whether a record's header says the release is done.
fn says_final(body: &str) -> bool {
    header_status(body) == Some(FINAL)
}

/// Every name `projects/releases/` holds, the template included.
fn release_directory() -> Vec<String> {
    let directory = repository_root().join("projects/releases");

    fs::read_dir(&directory)
        .expect("the releases directory is readable")
        .map(|entry| {
            entry
                .expect("a directory entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect()
}

/// `projects/releases/NN. Release vX.Y.Z.md`, oldest first.
///
/// `00. Release Checklist Template.md` states no version and is skipped here;
/// **rule 5 is what makes that an exemption rather than a hole**, by naming the
/// template as the only file in the directory allowed to be skipped.
fn release_records() -> Vec<((u32, u32, u32), String, String)> {
    let directory = repository_root().join("projects/releases");
    let mut records = Vec::new();

    for name in release_directory() {
        let Some(version) = release_version(&name) else {
            continue;
        };

        let body =
            fs::read_to_string(directory.join(&name)).expect("the release record is readable");

        records.push((version, name, body));
    }

    records.sort_by_key(|record| record.0);
    records
}

/// Every `projects/verifications/…` path a record links to, **as written**.
///
/// A citation is the whole path around a `verifications/` — from the `(`,
/// `)`, `:`, space, tab or line start before it to the `(`, `)`, space, tab or
/// line end after it — whose path part, before any `?query` or `#fragment`,
/// ends `.md`. The links are percent-encoded
/// relative paths (`../verifications/13.%20Sprint%2013%20Independent%20Pass.md`).
///
/// # Who reads this, since #568
///
/// **Rules 6, 13 and 14 at any version, and rules 1, 2 and 7 below
/// [`FIRST_PASS_ROW_RELEASE`].** It reads a path anywhere in the body — in a
/// title, a second `(…)` after a link, a padded code span, a fenced block or
/// prose — which is what let a copied *Independent pass* row pass rules 2 and
/// 7 ([#568](https://github.com/sujanto-gaws/kelir/issues/568)). From the
/// floor on those rules read [`pass_row_citations`] instead. **This is not
/// narrowed in place**, because rule 14 reads it: a reader there that read
/// less could miss a reader who built the release.
///
/// # The spelling is not the identity
///
/// Until [#483](https://github.com/sujanto-gaws/kelir/issues/483) this kept
/// only the text after `verifications/`, and rules 2 and 7 compared that text
/// as the record's identity, on the reasoning that *there is only ever one
/// spelling because the links are written by copying*. [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md)
/// finding 2 wrote three others — `./15…`, `%31%35…` and `../releases/07…` —
/// and each was a new record to rule 2 and no record to rule 7. **What a
/// citation is, is where it points**: [`normalised_citation`] says where, and
/// every rule that compares citations compares that.
///
/// So the prefix is kept now, because a path cannot be resolved without it.
/// **For rules 1, 2 and 7 below [`FIRST_PASS_ROW_RELEASE`], a token this does
/// not keep can only cost a release**: it is not a citation, so it cannot be
/// the new one rule 2 wants or the high one rule 7 wants, and a release left
/// citing nothing is refused by rule 1. **Rules 6, 13 and 14 read this too**,
/// and there a token not kept is a link not resolved and a reader not checked.
/// So [#623](https://github.com/sujanto-gaws/kelir/issues/623) added the two
/// spellings a renderer links and the scan dropped, an angle-bracket
/// destination and an `href`, and a citation ending a CRLF line.
///
/// # Why this still does not check that the file exists
///
/// [#412](https://github.com/sujanto-gaws/kelir/issues/412) asked for a
/// citation that does not resolve to be an error, and the tempting shape was to
/// drop it here. **That would have made a typo look like a different defect**:
/// a record whose one citation is misspelt would arrive at rule 1 citing
/// nothing, and rule 1's message tells the reader to dispatch a pass when the
/// pass ran and the link is wrong. So extraction stays verbatim and
/// [`a_cited_verification_record_exists`] does the resolving, with a message
/// that names the record and the path it could not find.
fn citations(body: &str) -> BTreeSet<String> {
    // Read as a renderer reads a destination: `\#`, `\?` and `\/` are the
    // characters they escape (#1192).
    let body = &without_escapes(body);
    let mut found = BTreeSet::new();
    // `\r` bounds a token as `\n` does, so a citation ending a CRLF line is
    // read without the `\r` (#623).
    let bounds = ['(', ')', ' ', '\t', '\n', '\r'];
    // A reference definition may put its destination straight after the
    // colon, `[r]:../verifications/…`, and a colon is never part of a relative
    // path; a URL's `https:` then leaves `//…`, which is still refused.
    let start_bounds = ['(', ')', ' ', '\t', '\n', '\r', ':'];

    for (at, _) in body.match_indices("verifications/") {
        let start = body[..at].rfind(start_bounds).map_or(0, |bound| bound + 1);
        let end = body[at..].find(bounds).map_or(body.len(), |len| at + len);
        let cited = &body[start..end];

        if path_part(cited).ends_with(".md") {
            found.insert(cited.to_owned());
        }
    }

    // The two spellings a renderer links and the scan above drops, because a
    // space or a quote stands where it looks for a bound (#623).
    for cited in angle_bracketed(body).into_iter().chain(href_values(body)) {
        if cited.contains("verifications/") && path_part(cited).ends_with(".md") {
            found.insert(cited.to_owned());
        }
    }

    found
}

/// `text` with each CommonMark backslash escape replaced by the character it
/// escapes: a `\` before ASCII punctuation
/// ([#1192](https://github.com/sujanto-gaws/kelir/issues/1192)).
///
/// A link destination may escape any of them, so `Pass.md\#top`,
/// `Pass.md\?plain=1` and `verifications\/20…` are links a renderer draws,
/// and [`citations`] read none: the path part ended `.md\`, or no
/// `verifications/` stood there to find. **A backslash before anything else
/// stays**, so `..\verifications\20.md` is still no citation, and a backslash
/// a path keeps is still refused by [`normalised_citation`]. Applied to the
/// whole body, a code span included, where a renderer shows the backslash:
/// that reads more than is linked, as [`citations`] does on purpose.
fn without_escapes(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();

    while let Some(character) = characters.next() {
        if character == '\\' && characters.peek().is_some_and(char::is_ascii_punctuation) {
            continue;
        }
        kept.push(character);
    }

    kept
}

/// Whether what stands between `<` and `>` is a tag carrying an `href`: a tag
/// name, then space, then somewhere an `href` with a value
/// ([#1192](https://github.com/sujanto-gaws/kelir/issues/1192)).
///
/// **The name is asked for, and not only the `href`.** A path whose fragment
/// or query holds `href=`, as `<../verifications/20. A Probe Pass.md#href=1>`
/// does, was read as a tag and dropped, and `href_values` then read `1`. A
/// path opens with no bare name followed by a space.
fn is_a_tag_with_an_href(span: &str) -> bool {
    let name = span
        .split(|c: char| c.is_ascii_whitespace())
        .next()
        .unwrap_or("");
    let named = name.len() < span.len()
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');

    named && !href_values(span).is_empty()
}

/// What stands between each `<` and the `>` that closes it on its line, less
/// the space around it ([#623](https://github.com/sujanto-gaws/kelir/issues/623)).
///
/// **For a destination in angle brackets**, `[x](<../verifications/20. A
/// Probe Pass.md>)`, which CommonMark has so that a path may hold spaces, and
/// which [`citations`]'s scan cuts at the first of them. **Read wherever it
/// stands, not only after `](`**: in a reference definition, `[r]: <…>`, in a
/// code span or in prose. That reads more than a renderer links, and
/// [`citations`] reads more on purpose.
///
/// A `<` before the closing `>` starts the span again, a line end ends it, and
/// a `\>` is not read as an escape: the path is cut there, no longer ends
/// `.md`, and is no citation. **A span that is a tag holding an `href`
/// attribute is left to [`href_values`]** ([`is_a_tag_with_an_href`]). Any other tag is read as a path, so
/// `<img src="../verifications/20.md#top">` is a citation that resolves
/// nowhere, and rule 6 refuses it: a red, and not a reader unread.
fn angle_bracketed(body: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut open = None;

    for (at, byte) in body.bytes().enumerate() {
        match byte {
            b'<' => open = Some(at + 1),
            b'>' => {
                if let Some(span) = open.take().map(|start| body[start..at].trim()) {
                    // A tag carrying an `href` is [`href_values`]'s: read
                    // here, `a href="…md#f"` would be a path ending `.md`.
                    if !is_a_tag_with_an_href(span) {
                        found.push(span);
                    }
                }
            }
            b'\n' | b'\r' => open = None,
            _ => {}
        }
    }

    found
}

/// The value of each `href` attribute, in any letter case: between its quotes,
/// double or single, or to the next space or `>` when it has none, less the
/// space around it ([#623](https://github.com/sujanto-gaws/kelir/issues/623)).
///
/// **For `<a href="../verifications/…">`**, which a renderer links as it
/// links `[x](…)`, and which [`citations`]'s scan drops for the quote after
/// `.md`. **Any `href`, whatever tag it is on and wherever it stands**, a code
/// span and prose included, for the reason [`angle_bracketed`] gives. A quoted
/// value may run over a line end, as HTML lets it.
///
/// **A character reference is not decoded**, here or in a Markdown
/// destination: `&#46;md` is not `.md` and `..&#47;verifications` holds no
/// `verifications/` the scan finds, so `href="…Pass&#46;md"` is still a
/// citation this does not read, though a renderer links it.
fn href_values(body: &str) -> Vec<&str> {
    let lower = body.to_ascii_lowercase();
    let bytes = body.as_bytes();
    let mut found = Vec::new();

    for (at, _) in lower.match_indices("href") {
        let mut next = at + "href".len();
        let skip_space = |next: &mut usize| {
            while bytes.get(*next).is_some_and(u8::is_ascii_whitespace) {
                *next += 1;
            }
        };

        skip_space(&mut next);
        if bytes.get(next) != Some(&b'=') {
            continue;
        }
        next += 1;
        skip_space(&mut next);

        let value = match bytes.get(next) {
            Some(quote @ (b'"' | b'\'')) => {
                let rest = &body[next + 1..];
                rest.find(char::from(*quote)).map(|end| &rest[..end])
            }
            Some(_) => {
                let rest = &body[next..];
                let end = rest
                    .find(|ends: char| ends.is_ascii_whitespace() || ends == '>')
                    .unwrap_or(rest.len());
                Some(&rest[..end])
            }
            None => None,
        };

        if let Some(value) = value {
            found.push(value.trim());
        }
    }

    found
}

/// A link target without its `?query` or `#fragment`, cut at the first of
/// either, as a browser cuts it.
///
/// `15.%20…%20Pass.md#7-findings` and `15.%20…%20Pass.md?plain=1` cite record
/// 15 as surely as the bare path does; before
/// [#483](https://github.com/sujanto-gaws/kelir/issues/483) neither was a
/// citation, because neither ended `.md`. **And the cut is what the link
/// opens**: `15…md?/../../verifications/19…md` is record 15 with a query, not
/// record 19.
fn path_part(cited: &str) -> &str {
    cited.split(['?', '#']).next().unwrap_or(cited)
}

/// Why a citation names no record in `projects/verifications/`, whatever file
/// it reaches on disk.
#[derive(Debug, PartialEq)]
enum Refusal {
    /// An absolute path, a URL or a drive: not a path from the record.
    NotRelative,
    /// A backslash, which Windows reads as a separator and Linux as a character
    /// of the name — so the citation would name two different files.
    Backslash,
    /// It resolves somewhere other than directly inside
    /// `projects/verifications/`: another folder, a subfolder, or above the
    /// repository.
    OutsideVerifications,
}

/// The record a citation points at: the file name, directly inside
/// `projects/verifications/`, that the link resolves to from
/// `projects/releases/`, where every record it is read from lives
/// ([#483](https://github.com/sujanto-gaws/kelir/issues/483)).
///
/// **This is the one reading of a citation**, and rules 2, 3, 6 and 7 all take
/// it. The fragment comes off, the path is percent-decoded **once**, and `.`
/// and `..` are resolved against the path's own components — so `./15…`,
/// `%31%35…` and `..%2Fverifications%2F15…` are all record 15, and
/// `../verifications/../releases/07…` is refused rather than counted.
///
/// # What it decides, and what it leaves to rule 6
///
/// - **Once, not until it stops changing.** A browser decodes a link once, so
///   `%2531` is the name `%31…`, which exists nowhere, has no number, and is
///   refused by rules 6 and 7 rather than read as `15`.
/// - **Byte for byte.** `projects` and `verifications` are matched exactly and
///   the name is returned as spelt, because CI reads the tree on Linux, where
///   `Verifications/` is a different folder; Windows would open it. Rule 6
///   matches the name against the folder's listing for the same reason.
/// - **Lexically.** `..` removes the component before it, whether or not that
///   is a symbolic link on disk, which is what a Markdown renderer does too.
///   Rule 6 refuses a record that is itself a link.
/// - **Not whether it exists.** A well-formed name that is not there is rule
///   6's, so door A still reddens the rule that names it.
fn normalised_citation(cited: &str) -> Result<String, Refusal> {
    let decoded = percent_decoded(path_part(cited));

    if decoded.starts_with('/') || decoded.contains(':') {
        return Err(Refusal::NotRelative);
    }
    if decoded.contains('\\') {
        return Err(Refusal::Backslash);
    }

    let mut resolved: Vec<&str> = RELEASES.split('/').collect();

    for component in decoded.split('/') {
        match component {
            "" | "." => {}
            ".." => {
                resolved.pop().ok_or(Refusal::OutsideVerifications)?;
            }
            name => resolved.push(name),
        }
    }

    match resolved.as_slice() {
        [projects, verifications, name]
            if [*projects, *verifications] == ["projects", "verifications"] =>
        {
            Ok((*name).to_owned())
        }
        _ => Err(Refusal::OutsideVerifications),
    }
}

/// Every regular file directly inside `projects/verifications/`, by exact name.
///
/// A listing rather than `is_file()`, because Windows answers `is_file()` for
/// `15. sprint 16 independent pass.md` and Linux, where CI runs, does not. And
/// the entry's own type rather than its target's, so a symbolic link named as
/// a new record and pointing at an old one is not a record.
///
/// **A folder that is not there holds nothing**, rather than panicking: rule 6
/// then names every citation as missing, and a tree that cites nothing — every
/// tree before the folder existed — passes it, as it did before
/// [#483](https://github.com/sujanto-gaws/kelir/issues/483).
fn verification_files() -> BTreeSet<String> {
    let directory = match fs::read_dir(repository_root().join(VERIFICATIONS)) {
        Ok(directory) => directory,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return BTreeSet::new(),
        Err(error) => panic!("the verifications directory is unreadable: {error}"),
    };

    directory
        .map(|entry| entry.expect("a directory entry"))
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Rule 6's judgement of one citation against the folder's listing: `None`
/// when it names a record there, and otherwise why it does not.
fn unresolved(cited: &str, on_disk: &BTreeSet<String>) -> Option<String> {
    match normalised_citation(cited) {
        Ok(record) if on_disk.contains(&record) => None,
        Ok(_) => Some(format!("which is not in {VERIFICATIONS}/")),
        Err(refusal) => Some(format!(
            "which names no record in {VERIFICATIONS}/ ({refusal:?})"
        )),
    }
}

/// The Aftermath's follow-up blocks: for each `Follow-ups filed` label line,
/// its answer and every row indented under it.
///
/// **Every label is read, not the first**
/// ([#974](https://github.com/sujanto-gaws/kelir/issues/974)). Record 25's
/// probe R1 ([record 25](../../projects/verifications/25.%20Sprint%2025%20Independent%20Pass.md)
/// finding 5) passed record 07's unfiled row under a second label below a first
/// answering `none`, and under the real label below a fenced example of it: the
/// walk read only the first block, and a fenced example counted. **Now every
/// label line is judged** ([`follow_ups_label`]), fenced or not, inside an HTML
/// comment block or not, under any list marker or quote prefix: each block runs
/// to where it ends, the next label is looked for from there, and
/// [`read_aftermath`] judges every block. A fenced example is judged as a label,
/// which can cost a refusal and never excuses a real label's rows. **A block-quoted label is unreadable**:
/// its rows are quoted too, and the walk does not read inside a quote.
///
/// Empty means the record has no such line inside an `## Aftermath` section —
/// which rule 10 treats as a failure rather than an exemption, for door B's
/// reason: **a shape the walk cannot find must not be a shape the walk
/// ignores.**
///
/// # Where the block ends, and where it does not
///
/// **It ends at a line back at column 0 that CommonMark ends the list at**:
/// one after a blank line, such as the closing paragraph every record carries
/// after its Aftermath, or one that starts a block of its own
/// ([`starts_a_block`]) — the next top-level item, the block-quoted note, a
/// heading, a fence or a thematic break — so that note is not mistaken for a
/// follow-up.
///
/// **It does not end at a lazy continuation line**, and until
/// [#563](https://github.com/sujanto-gaws/kelir/issues/563) it did: it ended
/// at the first non-blank line back at column 0. A wrapped line at column 0
/// directly under a row joins the row's paragraph, and the list goes on under
/// it, so the rows below it are follow-ups a reader sees. **A line indented
/// only with a non-breaking space or other Unicode whitespace is at column 0**,
/// as it is to CommonMark, which indents with spaces and tabs alone: it is text
/// joined to the item above it, never a row, whatever it opens with.
///
/// **It does not end at a blank line or at an indented line that is not a list
/// item**, and until [#467](https://github.com/sujanto-gaws/kelir/issues/467) it
/// did. The rows were a `take_while` over indented `- ` and `~~` lines, so
/// [record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md)
/// finding 4 put a blank line (shape C) or a wrapped sentence (shape D) after a
/// filed row and every row beneath the break was out of view. Markdown renders
/// C as one loose list and D as one wrapped item, so **the break a reader never
/// sees was the break the walk stopped at.**
///
/// - An indented line opening with a list marker ([`after_list_marker`]) or
///   `~~` starts a row. **A nested item under a row is a row too**, and must
///   open with its own issue link: the strict reading, because an unfiled
///   follow-up tucked under a filed one is the shape C and D were.
/// - Any other indented line continues whatever came before it — the previous
///   row, or the answer when no row has started yet — so a wrapped answer is
///   judged whole, `none` and the words after it together.
///
/// **Until [#486](https://github.com/sujanto-gaws/kelir/issues/486) the only
/// marker was `- `.** [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md)
/// finding 5 wrote record 07's unfiled row under `* `, `+ `, `2. ` and `-` with
/// a tab, and each was joined to the filed row above it as a wrapped line and
/// passed — four list items to a reader, one row to the walk.
fn follow_up_block(body: &str) -> Vec<(String, Vec<String>)> {
    let Some((_, after_heading)) = body.split_once(AFTERMATH_HEADING) else {
        return Vec::new();
    };

    // Stop at the next section, so a `- **Follow-ups filed:**` line further
    // down the document cannot stand in for a missing one here.
    let section = match after_heading.split_once("\n## ") {
        Some((section, _)) => section,
        None => after_heading,
    };

    let mut lines = section.lines().peekable();
    let mut blocks = Vec::new();

    // #974: every label line, each from where the last block ended.
    while let Some((answer, quoted)) = lines.find_map(follow_ups_label) {
        if quoted {
            // An empty answer with no rows is unreadable, which fails closed.
            blocks.push((String::new(), Vec::new()));
            continue;
        }

        let mut answer = answer.trim().to_owned();
        let mut rows: Vec<String> = Vec::new();
        let mut after_blank = false;

        while let Some(&line) = lines.peek() {
            let trimmed = line.trim();

            // #563: a line not indented with a space or a tab is at column 0,
            // and only a lazy continuation line keeps the list going there.
            // The line that ends the block is left for the next label search.
            let indented = line.starts_with([' ', '\t']);
            if !trimmed.is_empty() && !indented && (after_blank || starts_a_block(line)) {
                break;
            }
            lines.next();

            if trimmed.is_empty() {
                // Shape C: a blank line makes the list loose, and does not end it.
                after_blank = true;
                continue;
            }
            after_blank = false;

            if indented && (after_list_marker(line).is_some() || trimmed.starts_with("~~")) {
                rows.push(trimmed.to_owned());
            } else {
                // Shape D, and a lazy line: a wrapped line belongs to the item
                // above it.
                let item = rows.last_mut().unwrap_or(&mut answer);
                item.push(' ');
                item.push_str(trimmed);
            }
        }

        blocks.push((answer, rows));
    }

    blocks
}

/// The answer on a `Follow-ups filed` label line, and whether the line is
/// block-quoted ([#974](https://github.com/sujanto-gaws/kelir/issues/974)):
/// any indent, any `>` prefixes, any list marker ([`after_list_marker`]),
/// spaces or tabs, and then the label's words. Not a mention mid-line.
///
/// **A quoted line needs no list marker**
/// ([#1064](https://github.com/sujanto-gaws/kelir/issues/1064)): behind its
/// `>` prefixes the label's words alone make it a label, and so `Unreadable`.
/// Asking it for a marker made `> **Follow-ups filed:** one:` no label at all,
/// and a clean label above it passed the record. **An unquoted line still needs
/// one**: a bare `**Follow-ups filed:**` paragraph is not the template's label
/// (#1047's look-alike).
fn follow_ups_label(line: &str) -> Option<(&str, bool)> {
    let mut rest = line.trim_start();
    let mut quoted = false;
    while let Some(inner) = rest.strip_prefix('>') {
        rest = inner.trim_start_matches([' ', '\t']);
        quoted = true;
    }

    let words = &FOLLOW_UPS_LABEL["- ".len()..];
    let rest = match after_list_marker(rest) {
        Some(item) => item.trim_start_matches([' ', '\t']),
        None if quoted => rest,
        None => return None,
    };
    rest.strip_prefix(words).map(|answer| (answer, quoted))
}

/// The text after the CommonMark list marker `line` opens with, if it opens
/// with one ([#486](https://github.com/sujanto-gaws/kelir/issues/486)).
///
/// A marker is `-`, `*` or `+`, or one to nine digits and then `.` or `)` —
/// CommonMark's bullet and ordered markers — **followed by a space or a tab**.
/// The character after the marker is what keeps a wrapped line from being read
/// as a row: `**bold**` is not a `*` marker, `2026-09-17` and `2.5 hours` are
/// not ordered ones, and a marker later in the line is not at its start.
///
/// # What it does not do
///
/// - **It does not track indentation.** CommonMark lets an ordered item start
///   inside a paragraph only when its number is `1`, so a row's wrapped line
///   indented to its text and opening `2. ` is paragraph text to a reader and a
///   row here. **That costs a refusal, not a pass**: the walk quotes the line,
///   and rewrapping it ends the refusal.
/// - **It does not read a bare marker ending its line**, an empty item whose
///   text starts on the line below, because nothing follows the marker. A
///   marker followed by a space or a tab and then nothing *is* read:
///   [`follow_up_block`] hands this the untrimmed line, so `  * ` starts a row
///   and the line below joins it as the row's text.
fn after_list_marker(line: &str) -> Option<&str> {
    let line = line.trim_start();

    let rest = match line.strip_prefix(['-', '*', '+']) {
        Some(rest) => rest,
        None => {
            let digits = line.bytes().take_while(u8::is_ascii_digit).count();
            if !(1..=9).contains(&digits) {
                return None;
            }
            line[digits..].strip_prefix(['.', ')'])?
        }
    };

    rest.strip_prefix([' ', '\t'])
}

/// Whether a line at column 0 starts a block of its own, and so ends the
/// follow-up list rather than continuing the row above it lazily
/// ([#563](https://github.com/sujanto-gaws/kelir/issues/563)).
///
/// The blocks CommonMark starts there under a list item: a list marker —
/// any, since the line is no longer inside the item, so a bare marker and
/// `2. ` start a list too — a `>`, an ATX heading, a fence, or a thematic
/// break. **A line that opens with whitespace starts none of them**: a space
/// or a tab never reaches here, and a non-breaking space is text.
///
/// **An HTML block is not among them**, and that costs a refusal, not a
/// pass: a row after `<details>` is read, where CommonMark would render it as
/// raw HTML.
fn starts_a_block(line: &str) -> bool {
    if line.starts_with(char::is_whitespace) {
        return false;
    }

    let bare = line.trim_end();
    let hashes = bare.bytes().take_while(|&byte| byte == b'#').count();
    let heading = (1..=6).contains(&hashes)
        && matches!(bare.as_bytes().get(hashes), None | Some(b' ' | b'\t'));
    let marks: Vec<char> = bare.chars().filter(|c| !matches!(c, ' ' | '\t')).collect();
    let thematic_break =
        marks.len() >= 3 && ['*', '-', '_'].iter().any(|m| marks.iter().all(|c| c == m));

    // A bare marker ending its line is read with the space it lacks.
    after_list_marker(line).is_some()
        || after_list_marker(&format!("{bare} ")) == Some("")
        || bare.starts_with('>')
        || heading
        || opening_fence(line).is_some()
        || thematic_break
}

/// Whether a follow-up row **opens with** a link to an issue.
///
/// # Why opening with one, rather than containing one
///
/// **Record 07's bad row contained an issue-shaped link and was still the
/// defect this rule exists to catch.** As it stood at `00a27b4` the row read
///
/// ```text
///   - **`deploy.sh`'s rollback command exits 1 …** · **reproduced** ·
///     **not yet filed** · the guard is [#367](…/pull/367)'s `/version.json` assertion
/// ```
///
/// and the row above it in the same list ends `([#335](…/issues/335))`, citing
/// a *different* issue as context. **A rule that asked whether the row
/// mentioned an issue anywhere would pass both**: the first on a pull-request
/// link, the second on somebody else's issue number. What makes a row a filed
/// follow-up is that the issue is the row's subject, and the subject is what a
/// row opens with — which is the shape the template already prints.
///
/// This is the rule's load-bearing half, and it is the half a probe has to
/// attack. [Record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// §7 defeated three earlier probes with one-character edits precisely because
/// they attacked the half that was not carrying anything.
fn row_opens_with_issue_link(row: &str) -> bool {
    // Every leading marker, as `trim_start_matches("- ")` stripped every `- `
    // before #486 — a row reaching its link through an empty nested item is
    // read as it was.
    let mut row = row.trim_start();
    while let Some(rest) = after_list_marker(row) {
        row = rest.trim_start();
    }

    // The row may open with a struck-through link, which is how a withdrawn
    // follow-up is written. The strike is cosmetic and the link beneath it is
    // still the row's subject.
    let row = row.trim_start_matches("~~");

    let Some(rest) = row.strip_prefix('[') else {
        return false;
    };

    // The first `](` closes the link text. Link texts in these rows carry
    // backticks, em dashes and `#NNN`, but never a nested bracket pair.
    let Some((_text, target)) = rest.split_once("](") else {
        return false;
    };

    target.starts_with(ISSUE_URL)
        && target
            .trim_start_matches(ISSUE_URL)
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit())
}

/// Whether an answer says there is nothing to file.
///
/// `none` is the template's own word for it, and rule 10 accepts it as the
/// label line's answer — how a future release with a clean run will write an
/// empty Aftermath.
///
/// # The whole answer, not a substring of it
///
/// This was `to_ascii_lowercase().contains("none")` until
/// [#467](https://github.com/sujanto-gaws/kelir/issues/467), and
/// [record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md)
/// finding 4 passed record 07's unfiled row through it twice: under the answer
/// `one, and none of it filed yet:` (shape A), and with `— recorded
/// nonetheless` appended to the row itself (shape B). *Nonetheless* contains
/// *none*, and so do *none yet* and *none of them*.
///
/// **So the answer is `none` and nothing else**, in any case, with two
/// allowances that cannot carry a word: the backticks the template prints
/// around it, and a closing full stop. `none from this rehearsal`, record 03's
/// own wording, is refused — record 03 is below
/// [`FIRST_AFTERMATH_GOVERNED_RELEASE`], and a governed record that wants to
/// explain an empty Aftermath can do it in a paragraph after the list. **Not
/// on an indented line under the answer**: [`follow_up_block`] joins that to
/// the answer, which is what stops `none` wrapping onto `of it filed yet`.
fn says_none(answer: &str) -> bool {
    let answer = answer.trim();
    let answer = answer.strip_suffix('.').unwrap_or(answer);
    let answer = answer
        .strip_prefix('`')
        .and_then(|inner| inner.strip_suffix('`'))
        .unwrap_or(answer);

    answer.eq_ignore_ascii_case("none")
}

/// What rule 10 finds in one record's Aftermath.
#[derive(Debug, PartialEq)]
enum Aftermath {
    /// No follow-up block, or an answer that is not `none` with no rows under
    /// it.
    Unreadable,
    /// The rows that do not open with an issue link. **Empty is a pass.**
    Unfiled(Vec<String>),
}

/// Rule 10's judgement of one record body, apart from the walk that finds the
/// records — so the shapes [record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md)
/// finding 4 probed can be sent to it as committed text rather than as files
/// planted in `projects/releases/` and deleted.
///
/// Two things changed here under [#467](https://github.com/sujanto-gaws/kelir/issues/467),
/// both on the reading that `none` is an answer to the label and nothing else:
///
/// - **A `none` answer does not excuse the rows under it.** The answer used to
///   be checked first and the record skipped, so an unfiled row under
///   `- **Follow-ups filed:** none` was never read. `none` now means *no rows
///   are required*, and every row there is still judged.
/// - **A row cannot say `none`.** Rows used to pass on `says_none` as well —
///   which is how shape B's `— recorded nonetheless` got through. A row is a
///   follow-up, and a follow-up opens with its issue.
fn read_aftermath(body: &str) -> Aftermath {
    let blocks = follow_up_block(body);
    if blocks.is_empty() {
        return Aftermath::Unreadable;
    }

    // #974: every block is judged, and one unreadable block is enough.
    let mut unfiled = Vec::new();
    for (answer, rows) in blocks {
        // An answer that neither says `none` nor has rows beneath it is the
        // shape record 07 would have had if its row had been deleted rather
        // than left unfiled — which must not be the cheap way out.
        if rows.is_empty() && !says_none(&answer) {
            return Aftermath::Unreadable;
        }

        unfiled.extend(
            rows.into_iter()
                .filter(|row| !row_opens_with_issue_link(row)),
        );
    }

    Aftermath::Unfiled(unfiled)
}

/// The run of fence characters a line opens with, as its character, its
/// length and the text after it: three or more backticks or tildes, indented
/// at most three spaces. Four spaces make an indented code line, not a fence.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let rest = line.trim_start_matches(' ');
    let mark = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let length = rest.chars().take_while(|c| *c == mark).count();

    (line.len() - rest.len() <= 3 && length >= 3).then(|| (mark, length, &rest[length..]))
}

/// The fence a line opens a fenced code block with, as its character and
/// length. **A backtick fence's info string holds no backtick**: ```` ```a`b ````
/// is text, and so a lazy line to [`follow_up_block`].
fn opening_fence(line: &str) -> Option<(char, usize)> {
    let (mark, length, info) = fence(line)?;

    (mark == '~' || !info.contains('`')).then_some((mark, length))
}

/// The lines of `body` a renderer reads as Markdown: outside fenced code
/// blocks and outside HTML comment blocks.
///
/// A fenced block closes at a fence of its own character, at least as long
/// as the one that opened it, **with nothing after it**: ```` ``` text ```` and
/// a fence indented four spaces are lines inside the block, not its end. A
/// comment block opens at a line starting `<!--` and runs to the line holding
/// `-->`, and every line of it is raw HTML, which a renderer hides.
fn rendered_lines(body: &str) -> Vec<&str> {
    let mut open: Option<(char, usize)> = None;
    let mut in_comment = false;
    let mut lines = Vec::new();

    for line in body.lines() {
        if in_comment {
            in_comment = !line.contains("-->");
            continue;
        }

        if let Some((mark, length)) = open {
            let closes = fence(line).is_some_and(|(closing, at_least, after)| {
                closing == mark && at_least >= length && after.trim().is_empty()
            });
            if closes {
                open = None;
            }
            continue;
        }

        let rest = line.trim_start_matches(' ');
        if let Some(opened) = opening_fence(line) {
            open = Some(opened);
        } else if line.len() - rest.len() <= 3 && rest.starts_with("<!--") {
            in_comment = !rest[4..].contains("-->");
        } else {
            lines.push(line);
        }
    }

    lines
}

/// The title of a level-1 or level-2 ATX heading, indented up to three
/// spaces as CommonMark allows: a section boundary.
fn section_title(line: &str) -> Option<&str> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let line = if indent <= 3 { &line[indent..] } else { line };
    let hashes = line.bytes().take_while(|&byte| byte == b'#').count();
    let rest = line.get(hashes..)?;

    ((1..=2).contains(&hashes) && (rest.is_empty() || rest.starts_with([' ', '\t'])))
        .then(|| rest.trim())
}

/// The rows of the `## Pre-flight` table whose first cell reads *Independent
/// pass* ([#568](https://github.com/sujanto-gaws/kelir/issues/568)), outside
/// fenced code and HTML comments ([`rendered_lines`]): the row the template
/// gives the citation.
///
/// The first cell is compared with every `*` and every space taken out, in
/// any case, so `**Independent pass**` (records 07 to 09) and `Independent
/// pass` (records 05 and 06) are both the row. **Only the first cell, and only
/// in that section**: record 09's *Tag pushed* row in its `## Ship` table
/// mentions the *Independent pass* row, and is not it.
fn pass_rows(body: &str) -> Vec<&str> {
    let mut in_pre_flight = false;
    let mut rows = Vec::new();

    for line in rendered_lines(body) {
        if let Some(title) = section_title(line) {
            in_pre_flight = title.eq_ignore_ascii_case("Pre-flight");
            continue;
        }

        let Some(cells) = line.trim_start().strip_prefix('|') else {
            continue;
        };
        let first: String = cells
            .split('|')
            .next()
            .unwrap_or_default()
            .chars()
            .filter(|c| *c != '*' && !c.is_whitespace())
            .collect();

        if in_pre_flight && first.eq_ignore_ascii_case("independentpass") {
            rows.push(line);
        }
    }

    rows
}

/// `text` as characters, with every code span and every piece of raw HTML
/// blanked to spaces, so nothing inside one reads as a link. A run of
/// backticks opens a span that the next run of the same length closes; a run
/// nothing closes is literal. Raw HTML is [`raw_html_end`]'s: a comment, or a
/// tag with whatever its attributes hold, which a renderer does not draw.
fn without_code_or_html(text: &str) -> Vec<char> {
    let mut chars: Vec<char> = text.chars().collect();
    let mut at = 0;

    while at < chars.len() {
        if chars[at] == '\\' {
            at += 2;
            continue;
        }
        if chars[at] == '<' {
            match raw_html_end(&chars, at) {
                Some(end) => {
                    chars[at..end].fill(' ');
                    at = end;
                }
                None => at += 1,
            }
            continue;
        }
        if chars[at] != '`' {
            at += 1;
            continue;
        }

        let run = chars[at..].iter().take_while(|c| **c == '`').count();
        let close = (at + run..chars.len()).find(|&from| {
            chars[from] == '`'
                && chars[from - 1] != '`'
                && chars[from..].iter().take_while(|c| **c == '`').count() == run
        });

        match close {
            Some(close) => {
                chars[at..close + run].fill(' ');
                at = close + run;
            }
            None => at += run,
        }
    }

    chars
}

/// The index after the raw HTML that opens at `open`, a `<`: an HTML
/// comment `<!-- … -->`, or an opening or closing tag, `<span title="…">` or
/// `</span>`, its quoted attribute values read through. `None` when what
/// follows the `<` is neither, and the `<` is text. **An `<a href="…">` is
/// a tag like any other**, so its destination is not read here.
/// [#623](https://github.com/sujanto-gaws/kelir/issues/623) reads it in
/// [`citations`], for rules 6, 13 and 14, and left this reader as it was.
fn raw_html_end(chars: &[char], open: usize) -> Option<usize> {
    let rest = &chars[open..];
    if rest.starts_with(&['<', '!', '-', '-']) {
        return (open + 4..chars.len())
            .find(|&at| chars[at..].starts_with(&['-', '-', '>']))
            .map(|at| at + 3);
    }

    let name = open + 1 + usize::from(chars.get(open + 1) == Some(&'/'));
    if !chars.get(name).is_some_and(char::is_ascii_alphabetic) {
        return None;
    }

    let mut at = name;
    while let Some(&c) = chars.get(at) {
        match c {
            '>' => return Some(at + 1),
            '"' | '\'' => at = chars[at + 1..].iter().position(|q| *q == c)? + at + 1,
            '<' => return None,
            _ => {}
        }
        at += 1;
    }

    None
}

/// The destination of an inline link whose `(` is at `open`, and the index
/// after its closing `)` — or `None` when what follows is not a destination,
/// an optional title and a `)`, and so is not a link at all.
///
/// The destination ends at whitespace or at the `)` that balances the `(`,
/// and **the title after it is skipped, never read**: `[x](15 "see 19")` links
/// to record 15. **A destination in angle brackets, `(<…>)`, is not read**
/// here. [#623](https://github.com/sujanto-gaws/kelir/issues/623) reads it in
/// [`citations`], for rules 6, 13 and 14, and left this reader as it was.
fn inline_destination(chars: &[char], open: usize) -> Option<(String, usize)> {
    let past_spaces = |mut at: usize| {
        while chars.get(at).is_some_and(|c| matches!(c, ' ' | '\t')) {
            at += 1;
        }
        at
    };

    let start = past_spaces(open + 1);
    if chars.get(start) == Some(&'<') {
        return None;
    }

    let mut at = start;
    let mut depth = 0;
    while let Some(&c) = chars.get(at) {
        match c {
            '\\' => at += 1,
            '(' => depth += 1,
            ')' if depth == 0 => break,
            ')' => depth -= 1,
            ' ' | '\t' => break,
            _ => {}
        }
        at += 1;
    }
    let destination: String = chars[start..at.min(chars.len())].iter().collect();

    at = past_spaces(at);
    if let Some(&quote) = chars.get(at).filter(|c| matches!(c, '"' | '\'' | '(')) {
        let closing = if quote == '(' { ')' } else { quote };
        at += 1;
        while chars.get(at).is_some_and(|c| *c != closing) {
            if chars[at] == '\\' {
                at += 1;
            }
            at += 1;
        }
        chars.get(at)?;
        at = past_spaces(at + 1);
    }

    (chars.get(at) == Some(&')')).then(|| (destination, at + 1))
}

/// A link label as CommonMark matches it: in any case, its whitespace runs
/// one space.
fn label_key(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Every reference definition `[label]: destination` in `body`, outside
/// fenced code, by [`label_key`]. The first definition of a label is the one
/// a link uses.
fn reference_definitions(body: &str) -> BTreeMap<String, String> {
    let mut definitions = BTreeMap::new();

    for line in rendered_lines(body) {
        let Some((label, rest)) = line
            .trim_start()
            .strip_prefix('[')
            .and_then(|rest| rest.split_once("]:"))
        else {
            continue;
        };
        let Some(destination) = rest.split_whitespace().next() else {
            continue;
        };

        if !label.trim().is_empty() && !label.contains('[') && !destination.starts_with('<') {
            definitions
                .entry(label_key(label))
                .or_insert_with(|| destination.to_owned());
        }
    }

    definitions
}

/// Every link destination `text` renders, in order
/// ([#568](https://github.com/sujanto-gaws/kelir/issues/568)): an inline
/// link's `](destination)`, and a reference link's — full `[text][label]`,
/// collapsed `[label][]` or shortcut `[label]` — from its definition.
///
/// **Rendered, and nothing else.** Code spans and raw HTML are blanked
/// first, a title is skipped, a second `(…)` after a link is text, and an
/// image is not a link. It reads one table cell: [`pass_row_citations`] hands
/// it the row's cells, and the definitions come from the whole body, because
/// a reference link's destination is written wherever its definition is.
fn link_destinations(text: &str, definitions: &BTreeMap<String, String>) -> Vec<String> {
    let chars = without_code_or_html(text);
    let mut destinations = Vec::new();
    let mut opens: Vec<usize> = Vec::new();
    let mut at = 0;

    while at < chars.len() {
        match chars[at] {
            '\\' => at += 1,
            '[' => opens.push(at),
            ']' => {
                if let Some(open) = opens.pop() {
                    let image = open > 0 && chars[open - 1] == '!';
                    let link_text: String = chars[open + 1..at].iter().collect();
                    let defined = |label: &str| definitions.get(&label_key(label)).cloned();

                    let link = match chars.get(at + 1) {
                        Some('(') => inline_destination(&chars, at + 1),
                        Some('[') => {
                            chars[at + 2..]
                                .iter()
                                .position(|c| *c == ']')
                                .and_then(|length| {
                                    let close = at + 2 + length;
                                    let label: String = chars[at + 2..close].iter().collect();
                                    let label = if label.trim().is_empty() {
                                        &link_text
                                    } else {
                                        &label
                                    };
                                    defined(label).map(|destination| (destination, close + 1))
                                })
                        }
                        _ => defined(&link_text).map(|destination| (destination, at + 1)),
                    };

                    if let Some((destination, end)) = link {
                        if !image {
                            destinations.push(destination);
                        }
                        opens.clear();
                        at = end;
                        continue;
                    }
                }
            }
            _ => {}
        }
        at += 1;
    }

    destinations
}

/// The verification records the *Independent pass* row links to, as written —
/// or `None` when the record has no such row
/// ([#568](https://github.com/sujanto-gaws/kelir/issues/568)).
///
/// [`pass_rows`] finds the row, [`cells`] splits it, and
/// [`link_destinations`] reads what each cell links to; a destination is a citation on [`citations`]' terms, a path through
/// `verifications/` whose path part ends `.md`, so the row's link to the
/// folder itself is not one.
fn pass_row_citations(body: &str) -> Option<BTreeSet<String>> {
    let rows = pass_rows(body);
    if rows.is_empty() {
        return None;
    }

    let definitions = reference_definitions(body);
    Some(
        rows.iter()
            .flat_map(|row| cells(row))
            .flat_map(|cell| link_destinations(cell, &definitions))
            .filter(|cited| cited.contains("verifications/") && path_part(cited).ends_with(".md"))
            .collect(),
    )
}

/// A table row's cells, split as GitHub splits them before it reads any
/// link: at every `|` no backslash escapes, inside a link or a code span
/// too. So `[Record 19 | the pass](…)` is two cells of text, and no link.
fn cells(row: &str) -> Vec<&str> {
    let mut cells = Vec::new();
    let mut from = 0;
    let mut escaped = false;

    for (at, c) in row.char_indices() {
        if c == '|' && !escaped {
            cells.push(&row[from..at]);
            from = at + 1;
        }
        escaped = c == '\\' && !escaped;
    }
    cells.push(&row[from..]);

    cells
}

/// The citations rules 1, 2 and 7 read from a release record: from
/// [`FIRST_PASS_ROW_RELEASE`] on, the *Independent pass* row's alone; below
/// it, every citation in the body.
fn pass_citations(version: (u32, u32, u32), body: &str) -> BTreeSet<String> {
    if version < FIRST_PASS_ROW_RELEASE {
        citations(body)
    } else {
        pass_row_citations(body).unwrap_or_default()
    }
}

/// Rule 1's judgement of one record: why it cites no verification record, or
/// `None` when it cites one. **From [`FIRST_PASS_ROW_RELEASE`] on, a record
/// with no *Independent pass* row is told so**, rather than that it cites
/// nothing, since the row is what to add.
fn uncited(version: (u32, u32, u32), body: &str) -> Option<String> {
    if version >= FIRST_PASS_ROW_RELEASE && pass_row_citations(body).is_none() {
        return Some("has no `Independent pass` row in its `## Pre-flight` table".to_owned());
    }

    pass_citations(version, body).is_empty().then(|| {
        if version >= FIRST_PASS_ROW_RELEASE {
            "its `Independent pass` row links to no verification record".to_owned()
        } else {
            "cites no verification record".to_owned()
        }
    })
}

/// A release record as the rules that compare citations carry it.
fn as_release(version: (u32, u32, u32), name: &str, body: &str) -> Release {
    (version, name.to_owned(), pass_citations(version, body))
}

fn governed() -> Vec<Release> {
    governed_from(release_records())
}

/// The governed releases among `records`, each read by [`as_release`]: the
/// releases rules 2 and 7 judge at `HEAD`.
fn governed_from(records: Vec<((u32, u32, u32), String, String)>) -> Vec<Release> {
    records
        .into_iter()
        .filter(|(version, _, body)| *version >= FIRST_GOVERNED_RELEASE && says_final(body))
        .map(|(version, name, body)| as_release(version, &name, &body))
        .collect()
}

/// The records a release's citations point at — each one [`normalised_citation`]
/// accepts.
fn cited_records(cited: &BTreeSet<String>) -> BTreeSet<String> {
    cited
        .iter()
        .filter_map(|record| normalised_citation(record).ok())
        .collect()
}

/// Rule 2's judgement over releases oldest first, apart from the walk that
/// finds them — so the shapes [#483](https://github.com/sujanto-gaws/kelir/issues/483)
/// names are sent to it as committed text.
///
/// A release that cites something is refused unless one record it points at
/// was pointed at by no earlier release.
fn recycled(releases: &[Release]) -> Vec<String> {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut recycled = Vec::new();

    for (_, name, cited) in releases {
        let records = cited_records(cited);

        if !cited.is_empty() && records.iter().all(|record| seen.contains(record)) {
            recycled.push(format!(
                "{name} — cites only {}",
                cited.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
        }

        seen.extend(records);
    }

    recycled
}

/// Rule 7's judgement over releases oldest first, apart from the walk that
/// finds them.
///
/// A release that cites something is refused unless the highest-numbered
/// record it points at is above every record an earlier release pointed at —
/// **and refused when it points at no numbered record at all**, which until
/// [#483](https://github.com/sujanto-gaws/kelir/issues/483) was a `continue`:
/// a release whose citations were all spelt so [`record_number`] read nothing
/// was not checked.
fn backward(releases: &[Release]) -> Vec<String> {
    let mut high_water: Option<u32> = None;
    let mut backward = Vec::new();

    for (_, name, cited) in releases {
        // Citing nothing at all is rule 1's, so this stays silent about it
        // rather than reporting the same record twice with two remedies.
        if cited.is_empty() {
            continue;
        }

        let highest = cited_records(cited)
            .iter()
            .filter_map(|record| record_number(record))
            .max();

        let Some(highest) = highest else {
            backward.push(format!(
                "{name} — cites {}, and none of it is a numbered record in {VERIFICATIONS}/",
                cited.iter().cloned().collect::<Vec<_>>().join(", ")
            ));
            continue;
        };

        if let Some(floor) = high_water {
            if highest <= floor {
                backward.push(format!(
                    "{name} — its highest citation is record {highest:02}, and releases before \
                     it had already read up to record {floor:02}"
                ));
            }
        }

        high_water = Some(high_water.map_or(highest, |floor| floor.max(highest)));
    }

    backward
}

/// `git`, run at the repository root, with its standard output as text.
fn git(arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(repository_root())
        .output()
        .expect("git runs — rules 11 and 12 read tags and have no answer without it");

    assert!(
        output.status.success(),
        "git {} failed:\n{}",
        arguments.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );

    String::from_utf8(output.stdout).expect("git prints UTF-8")
}

/// Every tag named `v*`, **refusing a shallow clone rather than answering from
/// it**: a depth-1 checkout can hold a tag's name without the tree it points
/// at, and then no tag's record could be read.
fn tags() -> Vec<String> {
    assert_eq!(
        git(&["rev-parse", "--is-shallow-repository"]).trim(),
        "false",
        "this clone is shallow, and rules 11 and 12 read each release tag's tree. Fetch full \
         history and tags — CI checks out with `fetch-depth: 0` and `fetch-tags: true` for this \
         (#484), and `git fetch --unshallow --tags` does the same locally."
    );

    git(&["tag", "-l", "v*"])
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The version a tag names, if it is a release tag `vX.Y.Z` — three parts,
/// digits only. A pre-release or a two-part name is not a release, so it
/// carries no record.
fn tag_version(name: &str) -> Option<(u32, u32, u32)> {
    let parts: Vec<&str> = name.strip_prefix('v')?.split('.').collect();

    let [major, minor, patch] = parts.as_slice() else {
        return None;
    };
    let number = |part: &str| {
        (!part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            .then(|| part.parse().ok())
            .flatten()
    };

    Some((number(major)?, number(minor)?, number(patch)?))
}

/// The release tags rules 11 and 12 read, oldest first: every one at or above
/// [`FIRST_TAG_GOVERNED_RELEASE`].
///
/// **At least two, or it is red**: `v0.7.0` and `v0.8.0` exist, so fewer means
/// the tags were not fetched, and a walk over no tags passes both rules.
fn governed_tags() -> Vec<(String, (u32, u32, u32))> {
    let mut governed: Vec<_> = tags()
        .into_iter()
        .filter_map(|name| Some((tag_version(&name)?, name)))
        .filter(|(version, _)| *version >= FIRST_TAG_GOVERNED_RELEASE)
        .map(|(version, name)| (name, version))
        .collect();
    governed.sort_by_key(|(_, version)| *version);

    assert!(
        governed.len() >= 2,
        "rules 11 and 12 found {} release tags from v{}.{}.{} on, and v0.7.0 and v0.8.0 exist — \
         the tags were not fetched. CI checks out with `fetch-tags: true` (#484); locally, \
         `git fetch --tags`.",
        governed.len(),
        FIRST_TAG_GOVERNED_RELEASE.0,
        FIRST_TAG_GOVERNED_RELEASE.1,
        FIRST_TAG_GOVERNED_RELEASE.2
    );

    governed
}

/// Every name `projects/releases/` holds in a tag's tree.
fn release_directory_at_tag(tag: &str) -> Vec<String> {
    let prefix = format!("{RELEASES}/");

    git(&["ls-tree", "-z", "--name-only", tag, "--", &prefix])
        .split('\0')
        .filter_map(|path| path.strip_prefix(&prefix))
        .map(str::to_owned)
        .collect()
}

/// A file's body in a tag's tree — **an `Err` rather than a panic when the
/// tree has no such file**, so rule 12 names the tag instead of this function.
fn record_body_at_tag(tag: &str, path: &str) -> Result<String, String> {
    let output = Command::new("git")
        .args(["show", &format!("{tag}:{path}")])
        .current_dir(repository_root())
        .output()
        .expect("git runs");

    if !output.status.success() {
        return Err(format!("the tag's tree has no record at {path}"));
    }

    Ok(String::from_utf8(output.stdout).expect("a record is UTF-8"))
}

/// Every regular file directly inside `projects/verifications/` in a tag's
/// tree: [`verification_files`], read at the tag rather than at HEAD. A HEAD
/// older than the tag lacks the record the tag cites, and rule 12 must not
/// refuse a correct tag for that.
fn verification_files_at_tag(tag: &str) -> BTreeSet<String> {
    let prefix = format!("{VERIFICATIONS}/");

    git(&["ls-tree", "-z", tag, "--", &prefix])
        .split('\0')
        .filter_map(|entry| {
            let (meta, path) = entry.split_once('\t')?;
            let mode = meta.split(' ').next()?;
            if mode != "100644" && mode != "100755" {
                return None;
            }
            path.strip_prefix(&prefix).map(str::to_owned)
        })
        .collect()
}

/// The releases before `version`, oldest first, **whatever their status**.
///
/// A record is `Draft` until after its tag, and the next release can tag
/// before it goes `Final`: record 07 went `Final` two days after `v0.7.0`. So
/// counting only `Final` records would let a tag recycle the citations of a
/// release still in `Draft`. Each is read by [`as_release`], so from
/// [`FIRST_PASS_ROW_RELEASE`] on its *Independent pass* row is what it cited.
fn earlier_releases(
    records: &[((u32, u32, u32), String, String)],
    version: (u32, u32, u32),
) -> Vec<Release> {
    let mut earlier: Vec<Release> = records
        .iter()
        .filter(|(at, ..)| *at < version)
        .map(|(at, name, body)| as_release(*at, name, body))
        .collect();
    earlier.sort_by_key(|(at, ..)| *at);
    earlier
}

/// Rule 11's judgement of one tag's `projects/releases/` listing: the name of
/// the one record for `version`, in the house shape, or why there is none.
///
/// Rule 5's shape check, applied to the tree at the tag rather than at HEAD.
fn record_at_tag(version: (u32, u32, u32), listing: &[String]) -> Result<String, String> {
    let stray: Vec<_> = listing
        .iter()
        .filter(|name| *name != RELEASE_TEMPLATE && release_version(name).is_none())
        .cloned()
        .collect();
    if !stray.is_empty() {
        return Err(format!(
            "its tree holds a file in {RELEASES}/ that is neither the template nor a record: {}",
            stray.join(", ")
        ));
    }

    let mut records = listing
        .iter()
        .filter(|name| release_version(name) == Some(version));

    match (records.next(), records.next()) {
        (Some(name), None) => Ok(name.clone()),
        (None, _) => Err(format!(
            "the tag's tree has no record for v{}.{}.{} in {RELEASES}/",
            version.0, version.1, version.2
        )),
        (Some(_), Some(_)) => Err("its tree holds two records for the same version".to_owned()),
    }
}

/// Rule 12's judgement of one record body as it stood at its tag, apart from
/// git — so the shapes no real tag has can be sent as text.
///
/// `earlier` is the releases before this one, oldest first, from
/// [`earlier_releases`], and `on_disk` the verification records a citation
/// may name. The body must
/// state a status the process defines, once — **`Draft` is the expected
/// answer**, since the Ship rows are written after the tag — and must cite a
/// record that resolves, is new against `earlier` and is above its high-water
/// mark: rules 1, 2, 4, 6, 7, 8 and 9, through their own functions. **Rules 1,
/// 2 and 7 read the *Independent pass* row** from [`FIRST_PASS_ROW_RELEASE`]
/// on, as they do at `HEAD`, and rule 6 reads every citation.
fn refused_at_tag(
    label: &str,
    version: (u32, u32, u32),
    body: &str,
    earlier: &[Release],
    on_disk: &BTreeSet<String>,
) -> Vec<String> {
    let mut refused = Vec::new();

    let status = header_status(body);
    let lines = header_status_lines(body);
    if !status.is_some_and(|status| RECORD_STATUSES.contains(&status)) || lines != 1 {
        refused.push(format!(
            "{label} — its header states {status:?} on {lines} line(s)"
        ));
    }

    if let Some(why) = uncited(version, body) {
        refused.push(format!("{label} — {why}"));
        return refused;
    }

    // Rule 6 reads every citation in the body; rules 2 and 7, from the floor
    // on, the Independent pass row's (#568).
    for record in &citations(body) {
        if let Some(why) = unresolved(record, on_disk) {
            refused.push(format!("{label} — cites {record}, {why}"));
        }
    }

    let mut releases = earlier.to_vec();
    releases.push(as_release(version, label, body));
    let own = format!("{label} — ");
    refused.extend(
        recycled(&releases)
            .into_iter()
            .chain(backward(&releases))
            .filter(|refusal| refusal.starts_with(&own)),
    );

    refused
}

/// Rule 1. **A release that shipped says which pass read it.**
///
/// **In its *Independent pass* row** from [`FIRST_PASS_ROW_RELEASE`] on, since
/// [#568](https://github.com/sujanto-gaws/kelir/issues/568): a record with no
/// such row is refused naming the row, and so is a row that links to no
/// verification record, wherever else the body cites one.
#[test]
fn a_governed_release_cites_a_verification_record() {
    let silent: Vec<_> = release_records()
        .into_iter()
        .filter(|(version, _, body)| *version >= FIRST_GOVERNED_RELEASE && says_final(body))
        .filter_map(|(version, name, body)| {
            uncited(version, &body).map(|why| format!("{name} — {why}"))
        })
        .collect();

    assert!(
        silent.is_empty(),
        "a Final release record cites no verification record (sprint plan §2, #392, #568):\n  \
         {}\n\n\
         Add the record the release rests on to projects/verifications/ and link it from the \
         Pre-flight table's `Independent pass` row. A release record goes Final when the \
         release is done, and it is not done while nobody outside the work has read it.",
        silent.join("\n  ")
    );
}

/// Rule 2, and the whole point: **each release brings a reading of its own.**
///
/// Without it, rule 1 is satisfied for ever by citing the same record — which
/// is the failure mode of every version of this rule so far: a control that can
/// be discharged by pointing at something that already happened.
///
/// **Rule 7 implies this one** and the rule is kept anyway, because the two
/// report different defects and one of them is far more likely. *Cites only
/// records an earlier release cited* is what a copied Pre-flight row does;
/// *cites a record older than the high-water mark* is what reaching into the
/// uncited pool does. A reader who trips the first should be told the first.
///
/// **Compared by where a citation points, since [#483](https://github.com/sujanto-gaws/kelir/issues/483)**:
/// through [`normalised_citation`], so `./15…` is record 15 and not a new
/// string, and a citation that points outside `projects/verifications/` is not
/// a new record either. A release whose every citation is refused is red here.
///
/// **Read from the *Independent pass* row, since [#568](https://github.com/sujanto-gaws/kelir/issues/568)**,
/// from [`FIRST_PASS_ROW_RELEASE`] on, for this release and for every earlier
/// one: a path elsewhere in the record is neither the new record nor a spent
/// one.
#[test]
fn each_release_brings_a_pass_no_earlier_release_cited() {
    let recycled = recycled(&governed());

    assert!(
        recycled.is_empty(),
        "a release cites only verification records an earlier release already cited \
         (sprint plan §2, #392):\n  {}\n\n\
         Every record it names was written for work that shipped before it, so nothing \
         read this release. Dispatch a pass and cite it.",
        recycled.join("\n  ")
    );
}

/// Rule 3. **A walk that finds nothing passes every assertion under it**, and a
/// floor above the last release is the same failure wearing a constant.
///
/// The floors are minimums and are deliberately not raised to the current
/// counts. [Record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// finding 3 observed that they are *"exactly slack enough"* to let a planted
/// record through, which was true and is no longer the argument that matters:
/// **door B is shut at the file name by rule 5**, which refuses the planted
/// record outright rather than hoping a count notices it.
#[test]
fn the_walk_finds_what_exists_and_governs_something() {
    let all = release_records();

    assert!(
        all.len() >= 6,
        "the walk found {} release records, which is too few — projects/releases/ moved, \
         or its names stopped saying 'Release vX.Y.Z'",
        all.len()
    );

    let governed = governed();

    assert!(
        governed.len() >= 4,
        "the walk governs {} releases, which is too few — either the floor rose or Final \
         records stopped opening with a {STATUS_LABEL:?} line saying {FINAL:?}",
        governed.len()
    );

    let cited: BTreeSet<_> = governed
        .iter()
        .flat_map(|(.., cited)| cited_records(cited))
        .collect();

    assert!(
        cited.len() >= 4,
        "the governed releases cite {} distinct verification records between them, which is \
         too few for rule 2 to be asserting anything",
        cited.len()
    );
}

/// Rule 4. **Every release record states a status in its header**, so the gate
/// cannot be escaped by omitting the line it reads.
///
/// The detector answers `None` for a record with no `**Status:**` line, and a
/// `None` is ungoverned — which is right for a record still being drafted and
/// wrong as a way out. **Before this rule, deleting one line took a shipped
/// release out of the gate**, and the old body-substring detector had the same
/// hole in the same shape. This is the rule that makes the header line
/// mandatory rather than merely read.
#[test]
fn every_release_record_states_a_status_in_its_header() {
    let silent: Vec<_> = release_records()
        .into_iter()
        .filter(|(.., body)| header_status(body).is_none())
        .map(|(_, name, _)| name)
        .collect();

    assert!(
        silent.is_empty(),
        "a release record states no status in its header (#392, #406):\n  {}\n\n\
         The header line under the title reads `{STATUS_LABEL} <status>`, and this walk \
         reads it to decide whether the record is governed. A record without one is \
         governed by nothing.",
        silent.join("\n  ")
    );
}

/// Rule 5. **A file the walk cannot parse is a failure, not an exemption.**
///
/// Door B of [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// finding 3: `09. Release 9.9.10.md`, the `v` dropped, was invisible to every
/// rule in this file *including rule 4*, because every one of them walks
/// [`release_records`] and that walk skips what it cannot read a version from.
/// **The record was governed by nothing and nothing said so.**
///
/// This is the only rule here that walks the directory rather than the records,
/// and that is the point: it is the rule that decides what a record *is*, so it
/// cannot ask the record-finder what it found.
///
/// The template is exempt by name rather than by the absence of a version.
/// Naming it is what makes the exemption finite — a second unparseable file
/// cannot join it by accident.
#[test]
fn every_file_in_the_releases_directory_is_a_record_or_the_template() {
    let stray: Vec<_> = release_directory()
        .into_iter()
        .filter(|name| name != RELEASE_TEMPLATE && release_version(name).is_none())
        .collect();

    assert!(
        stray.is_empty(),
        "projects/releases/ holds a file that is neither the template nor a release record \
         (#412, record 15 finding 3 door B):\n  {}\n\n\
         A release record is named `NN. Release vX.Y.Z.md` — two digits, the literal \
         `Release v`, and three dot-separated numbers. A name this walk cannot parse is \
         read by no rule in this file, so the record it holds is governed by nothing. \
         Rename it, or move it out of projects/releases/.",
        stray.join("\n  ")
    );
}

/// Rule 6. **A citation names a file that is there.**
///
/// Door A of [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// finding 3: a `Final` record citing
/// `../verifications/99.%20A%20Pass%20That%20Was%20Never%20Written.md` passed
/// every rule, because a novel string satisfied rule 2 by being novel rather
/// than by resolving.
///
/// **This is not a hypothetical evasion; it is the ordinary failure mode of a
/// hand-written link.** [Record 07](../../projects/releases/07.%20Release%20v0.7.0.md)
/// cites record 15 by typing a percent-encoded relative path, and before this
/// rule a typo in it went green — the gate reporting that `v0.7.0` was read by
/// a pass that does not exist.
///
/// Every record is checked rather than only the governed ones. A broken link in
/// a `Draft` record is the same defect one day earlier, and catching it while
/// the run is still open is the whole value.
///
/// **And it names one inside `projects/verifications/`**, since
/// [#483](https://github.com/sujanto-gaws/kelir/issues/483): record 17 finding 2
/// cited `../verifications/../releases/07.%20Release%20v0.7.0.md`, which is on
/// disk and is not a verification record. The path is read through
/// [`normalised_citation`] and the name matched against
/// [`verification_files`], byte for byte, as CI's filesystem would.
#[test]
fn a_cited_verification_record_exists() {
    let on_disk = verification_files();
    let mut missing = Vec::new();

    for (_, name, body) in release_records() {
        for cited in citations(&body) {
            if let Some(why) = unresolved(&cited, &on_disk) {
                missing.push(format!("{name} — cites {cited}, {why}"));
            }
        }
    }

    assert!(
        missing.is_empty(),
        "a release record cites a verification record that does not exist \
         (#412, record 15 finding 3 door A):\n  {}\n\n\
         The citations are hand-typed percent-encoded relative paths, so this is most \
         often a typo rather than an invention — check the spelling against \
         projects/verifications/. Until it resolves, the gate cannot tell a pass that \
         was written from one that was not.",
        missing.join("\n  ")
    );
}

/// Rule 7. **A release reaches forward for its reading, never back.**
///
/// [Record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// §7 finding 7: `projects/verifications/` holds fifteen records and **eight of
/// them are cited by no release**, so rule 2's *new to this release* was
/// satisfiable by reaching into a pool of old readings. `v0.7.0` could have
/// gone `Final` citing record 12, a Sprint 12 read of work that shipped in
/// `v0.6.0`, with no new reading at all. **Rule 6 does not reach this** — all
/// eight resolve — and the pool grows with every sprint record a release leaves
/// uncited.
///
/// The rule: *a governed release cites a record numbered above every record any
/// earlier release cited.* Records are numbered in the order they are written,
/// so a number above the high-water mark is a record written after the last
/// release read anything. It held against the five governed releases when it
/// landed —
/// `v0.3.0` → 03; `v0.4.0` → 06 > 03; `v0.5.0` → 09, 10 > 06; `v0.6.0` → 13, 14
/// > 10; `v0.7.0` → 15 > 14 — and it refuses the probe, which cites 01.
///
/// **Since [#568](https://github.com/sujanto-gaws/kelir/issues/568) it reads
/// the *Independent pass* row** from [`FIRST_PASS_ROW_RELEASE`] on, and holds
/// against all seven: `v0.3.0` and `v0.4.0` are read whole, as before, then
/// `v0.5.0` → 09 > 06; `v0.6.0` → 13 > 09; `v0.7.0` → 15 >
/// 13; `v0.8.0` → 16, 17 > 15; `v0.9.0` → 19, 20, 21 > 17.
///
/// A release citing nothing at all is rule 1's, not this one's, so this stays
/// silent about it rather than reporting the same record twice with two
/// remedies. **A release that cites something and points at no numbered
/// record is this one's**, since [#483](https://github.com/sujanto-gaws/kelir/issues/483)
/// — see [`backward`].
#[test]
fn each_release_cites_a_record_written_after_every_earlier_citation() {
    let backward = backward(&governed());

    assert!(
        backward.is_empty(),
        "a release cites no verification record written since the last release read one \
         (#412, record 15 §7 finding 7):\n  {}\n\n\
         projects/verifications/ is numbered in the order its records are written, so a \
         release whose highest citation is below the high-water mark is resting on a \
         reading that predates the previous release. Rule 2 calls that new because no \
         release had cited it; it is not new to this release. Dispatch a pass and cite it.",
        backward.join("\n  ")
    );
}

/// Rule 8. **A status this file cannot recognise is red, not exempt.**
///
/// Door C of [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// finding 3: [`header_status`] truncates at the `·` separator, so a record
/// using any other separator left the whole rest of the line inside its status.
/// The comparison to `Final` then failed and the record was **ungoverned while
/// rule 4 passed**, because a status line was present. One character, and a
/// shipped release stepped outside the gate.
///
/// It is also the second half of finding 8's remedy. A verbatim copy of the
/// checklist template carries the template's own `**Status:** Template` first,
/// and `Template` is outside the vocabulary on purpose.
#[test]
fn a_release_record_states_a_status_the_process_defines() {
    let unknown: Vec<_> = release_records()
        .into_iter()
        .filter_map(|(_, name, body)| {
            let status = header_status(&body)?;

            (!RECORD_STATUSES.contains(&status)).then(|| format!("{name} — says {status:?}"))
        })
        .collect();

    assert!(
        unknown.is_empty(),
        "a release record's header states a status this gate does not define \
         (#412, record 15 finding 3 door C):\n  {}\n\n\
         A release record is {:?} while the run is in flight and {FINAL:?} when it is done, \
         and nothing else. A status the detector cannot match leaves the record governed by \
         no rule here, which is why an unrecognised one is a failure rather than a skip — \
         and the most likely cause is a separator other than the house `·`, which lands the \
         rest of the header line inside the status.",
        unknown.join("\n  "),
        RECORD_STATUSES[0]
    );
}

/// Rule 9. **A record states its status once, so the first line is the header.**
///
/// [Record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// §7 finding 8: the checklist template's first line says *"Copy this file to
/// `NN. Release vX.Y.Z.md`"*, and **the file has two header status lines** —
/// its own on line 3 and the specimen release's further down. [`header_status`]
/// takes the first. A byte-for-byte copy with the specimen set to `Final` and
/// citing nothing passed all six rules; the same record without the preamble
/// failed rule 1.
///
/// **This door was reached by following the template's instruction rather than
/// by editing anything**, which is why the template was corrected in the same
/// change to say what to copy. This rule is the backstop: the correction stops
/// the next copy being wrong, and this stops a wrong copy being silent.
///
/// It also turns [`header_status`]'s *"the first matching line is the header by
/// construction"* from an assumption into something asserted. Records 03–07 all
/// dropped the preamble, so nothing has gone through this door yet.
#[test]
fn a_release_record_states_its_status_once() {
    let ambiguous: Vec<_> = release_records()
        .into_iter()
        .filter(|(.., body)| header_status_lines(body) > 1)
        .map(|(_, name, body)| format!("{name} — {} header lines", header_status_lines(&body)))
        .collect();

    assert!(
        ambiguous.is_empty(),
        "a release record opens more than one line with {STATUS_LABEL:?} \
         (#412, record 15 §7 finding 8):\n  {}\n\n\
         This gate reads the first such line and calls it the header. Two of them means the \
         record has a header the reader sees and a header the gate reads, and they can \
         disagree. The usual cause is copying `{RELEASE_TEMPLATE}` whole rather than the \
         checklist below its divider — delete the preamble. To quote the header string \
         without stating it, put the line in a blockquote or indent it under a list item.",
        ambiguous.join("\n  ")
    );
}

/// **A record may say what it likes about the header; only the header decides.**
///
/// This is the regression test for the defect [#406](https://github.com/sujanto-gaws/kelir/pull/406)
/// found: the checklist template's closing line quoted the header string, so
/// every record copied from it enrolled itself in this gate while still being
/// drafted. The template escaped its own trap because it carries no version in
/// its file name; the copies did not.
///
/// Synthetic bodies rather than files, because the point is the detector's
/// rule and not any record's present contents — a record edited tomorrow must
/// not be able to quietly retire this.
#[test]
fn a_record_that_only_quotes_the_header_is_not_governed() {
    let drafting = "\
# Release v9.9.9 — 2099-01-01\n\
\n\
**Status:** Draft · **Last updated:** 2099-01-01\n\
\n\
Set this document's header to `**Status:** Final` when the release is verified.\n\
\n\
> The gate reads `**Status:** Final` and refuses a record citing nothing new.\n";

    assert_eq!(
        header_status(drafting),
        Some("Draft"),
        "the header line decides, and this record's header says Draft"
    );
    assert!(
        !says_final(drafting),
        "a Draft record quoting the header string in prose enrolled itself in the gate \
         before #406 — that is the defect this test exists to keep closed"
    );

    let shipped = "\
# Release v9.9.9 — 2099-01-01\n\
\n\
**Status:** Final · **Last updated:** 2099-01-01\n\
\n\
Nothing here quotes the header at all.\n";

    assert!(
        says_final(shipped),
        "a record whose header says Final is governed — the fix must not have narrowed \
         the gate to nothing"
    );

    assert_eq!(
        header_status("# Release v9.9.9\n\nNo status line at all.\n"),
        None,
        "a record with no header status line states no status, which rule 4 refuses"
    );

    assert_eq!(
        header_status("**Status:** Final\n"),
        Some("Final"),
        "a status line with no trailing separator still states its status"
    );

    // Record 15 finding 9: `header_status`'s doc comment has always claimed a
    // blockquoted mention does not match, and no test sent one — a mutation
    // that also stripped a leading `>` left all six tests green. The
    // blockquoted line above cannot tell the difference, because it fails the
    // label match either way.
    assert_eq!(
        header_status("> **Status:** Final\n"),
        None,
        "a blockquoted header line is a mention rather than a header, which is what lets a \
         record explain this gate without enrolling in it"
    );
}

/// **The names, the versions and the shapes this walk accepts and refuses.**
///
/// Rules 5 and 7 are enforced over the files that happen to be in the
/// repository today, and both would keep passing if [`release_version`] or
/// [`record_number`] quietly went back to being permissive — the present files
/// are all well-named. This pins the parsers themselves, against the three
/// spellings [record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// used and the ones next door to them.
#[test]
fn the_parsers_refuse_the_shapes_the_walk_must_not_skip() {
    assert_eq!(
        release_version("07. Release v0.7.0.md"),
        Some((0, 7, 0)),
        "the house shape is accepted, or rule 5 refuses every record at once"
    );

    assert_eq!(
        release_version("09. Release 9.9.10.md"),
        None,
        "door B: the `v` dropped. This must answer None so rule 5 names the file, rather \
         than a version so the record is governed under a name nobody writes"
    );
    assert_eq!(
        release_version("7. Release v0.7.0.md"),
        None,
        "the folder numbers with two digits, and a one-digit prefix sorts wrongly in every \
         listing the project reads"
    );
    assert_eq!(
        release_version("Release v0.7.0.md"),
        None,
        "a record with no number is not in the series"
    );
    assert_eq!(
        release_version("07. Release v0.7.md"),
        None,
        "a version is three parts; `v0.7` names no release this project has tagged"
    );
    assert_eq!(
        release_version("07. Release v0.7.0.0.md"),
        None,
        "four parts is not a version either, and `take_while` used to read the first three \
         and discard the rest in silence"
    );
    assert_eq!(
        release_version(RELEASE_TEMPLATE),
        None,
        "the template states no version — rule 5 exempts it by name, and this is why it \
         needs exempting"
    );

    assert_eq!(
        record_number("15.%20Sprint%2016%20Independent%20Pass.md"),
        Some(15),
        "the number reads the same off a percent-encoded name"
    );
    assert_eq!(
        record_number("15. Sprint 16 Independent Pass.md"),
        Some(15),
        "and off the file name as it is on disk, so the two agree"
    );
    assert_eq!(
        record_number("99.%20A%20Pass%20That%20Was%20Never%20Written.md"),
        Some(99),
        "door A's invention parses — which is the point: rule 7 would let it through, and \
         rule 6 is what refuses it"
    );

    assert_eq!(
        percent_decoded("15.%20Sprint%2016%20Independent%20Pass.md"),
        "15. Sprint 16 Independent Pass.md",
        "rule 6 resolves the link against the disk, so the encoding has to come off"
    );
    assert_eq!(
        percent_decoded("100%.md"),
        "100%.md",
        "a stray percent is left alone rather than panicking, so rule 6 reports the path"
    );
}

/// The releases below the floor are named rather than implied by it.
///
/// `v0.1.0` and `v0.2.0` cite nothing, and the exemption is finite: it cannot
/// grow, because every release from the floor on is governed, and if it
/// *shrinks* somebody has edited a settled record.
#[test]
fn the_pre_rule_releases_are_named_rather_than_silently_skipped() {
    let ungoverned: Vec<_> = release_records()
        .into_iter()
        .filter(|(version, ..)| *version < FIRST_GOVERNED_RELEASE)
        .map(|(version, name, body)| (version, name, citations(&body)))
        .collect();

    assert_eq!(
        ungoverned.len(),
        2,
        "the set of releases below the floor is expected to be exactly v0.1.0 and v0.2.0, \
         and the walk found {}",
        ungoverned.len()
    );

    for (version, name, cited) in ungoverned {
        assert!(
            cited.is_empty(),
            "{name} (v{}.{}.{}) is below the floor and cites {} verification record(s) — \
             if a pre-rule release did cite one, the floor is wrong rather than the record",
            version.0,
            version.1,
            version.2,
            cited.len()
        );
    }
}

/// Rule 10. **A `Final` release record names an issue for every follow-up its
/// Aftermath filed**, or says `none`.
///
/// [Record 07](../../projects/releases/07.%20Release%20v0.7.0.md) went `Final`
/// on 2026-09-12 carrying a **reproduced** defect in the rollback path under
/// the words `not yet filed`, and stayed that way for four days. Nothing
/// noticed, because nothing reads an Aftermath list. It became
/// [#440](https://github.com/sujanto-gaws/kelir/issues/440) only when
/// [retrospective 14](../../projects/retrospectives/14.%20Sprint%2016%20Retrospective.md)
/// went looking at the record — and `v0.6.0` was `v0.7.0`'s only rollback
/// target, so the first operator to follow the script's own instruction after
/// that release would have got a red rollback that was not one.
///
/// # What the existing rule does, and what it does not
///
/// [Retrospective 12](../../projects/retrospectives/12.%20Sprint%2014%20Retrospective.md)'s
/// fifth action put **reproduced or only observed** in the template, carried
/// since [#382](https://github.com/sujanto-gaws/kelir/pull/382). **It worked**:
/// all three of record 07's rows carry the word. **It governs a follow-up's
/// description and not its existence** — an honest description of an unfiled
/// follow-up is still an unfiled follow-up, and `not yet filed` is the template
/// being obeyed.
///
/// # What this rule will not notice
///
/// Stated rather than implied, on the module doc's own terms.
///
/// - **An issue that is closed, or labelled to no sprint.** A follow-up that
///   was filed and then dealt with is not a defect, and requiring more than
///   existence is a separate judgement ([#445](https://github.com/sujanto-gaws/kelir/issues/445),
///   *Not in scope*).
/// - **An issue number that does not exist on GitHub.** Rule 6 resolves
///   verification citations because they are paths on disk; an issue link
///   resolves over the network, and a test that needed the network would be a
///   test that fails when GitHub does.
/// - **A follow-up nobody wrote down at all.** Every rule in this file reads
///   what a record says. A run that saw something and recorded nothing is
///   invisible here and always was.
///
/// Three more, drawn 2026-09-16 when [#467](https://github.com/sujanto-gaws/kelir/issues/467)
/// closed shapes A–D, because a wider walk has a new edge and the edge should be
/// on the page:
///
/// - **A follow-up written back at column 0**, as a sibling of the
///   `- **Follow-ups filed:**` item rather than a row under it. The block ends
///   there, because a column-0 list marker is where the next top-level item
///   begins. Markdown renders it outside the follow-up list too, so a reader
///   sees the same edge the walk does. **Since [#563](https://github.com/sujanto-gaws/kelir/issues/563)
///   that is the first of the column-0 lines the block ends at directly under
///   a row**: a quote, a heading, a fence or a thematic break ends it too
///   ([`starts_a_block`]), and a lazy continuation line is read, and so are
///   the rows after it.
/// - **A follow-up under another label** — `- **Issues found post-release:**`,
///   or record 02's `- **Carried into the sprint plan:**`. Rule 10 reads the
///   one label the template gives follow-ups — every line carrying it since
///   [#974](https://github.com/sujanto-gaws/kelir/issues/974), fenced or not,
///   under any list marker or quote prefix — and no other label.
/// - **A row that opens with an issue and then describes a second follow-up
///   that has none.** The row's subject is filed; what else the row says is
///   prose, and judging prose is what the pass is for.
///
/// Two more, drawn 2026-09-26 when [#486](https://github.com/sujanto-gaws/kelir/issues/486)
/// let a row start at any list marker:
///
/// - **A bare list marker ending its line**, with no space or tab after it and
///   the follow-up's text on the line below. CommonMark renders an item there;
///   the walk reads the marker as a wrapped line of the row above, and the text
///   too. A marker followed by a space or a tab and then nothing *is* a row,
///   and the line below joins it. [`after_list_marker`] says so. The cost the
///   other way is stated there as well: a wrapped line opening `2. ` is read as
///   a row, and refused, where CommonMark would keep it in the paragraph.
/// - **A fenced code block inside the follow-up block** is not recognised as
///   one: its indented lines opening `-`, `*`, `+` or `N.` are read as rows.
///   Before #486 only its `- ` lines were. Since #974 a fenced label is judged
///   as a label too. That can cost a refusal and never excuses a real label's
///   rows; a fenced `none` with no real label is accepted, as on `main`.
///
/// Two more, drawn 2026-10-29 when [#563](https://github.com/sujanto-gaws/kelir/issues/563)
/// read past a lazy line at column 0:
///
/// - **A line holding only a non-breaking space is blank here**, because
///   `trim()` strips Unicode whitespace, and CommonMark reads it as text. A
///   column-0 line after it then ends the block, where CommonMark reads it as
///   lazy and keeps the list going. **That costs a pass**: a row after the two
///   is not read. No record `main` holds carries such a line.
/// - **An HTML block is not one of the blocks [`starts_a_block`] knows**, so a
///   row after `<details>` at column 0 is read, where CommonMark renders it as
///   raw HTML. That costs a refusal, not a pass.
#[test]
fn a_final_record_names_an_issue_for_every_follow_up() {
    let mut unfiled: Vec<String> = Vec::new();
    let mut shapeless: Vec<String> = Vec::new();

    for (version, name, body) in release_records() {
        if version < FIRST_AFTERMATH_GOVERNED_RELEASE || !says_final(&body) {
            continue;
        }

        match read_aftermath(&body) {
            Aftermath::Unreadable => shapeless.push(name),
            Aftermath::Unfiled(rows) => {
                for row in rows {
                    let shown: String = row.chars().take(110).collect();
                    unfiled.push(format!("{name}\n      {shown}"));
                }
            }
        }
    }

    assert!(
        shapeless.is_empty(),
        "a `Final` release record from v{}.{}.{} on has no `{FOLLOW_UPS_LABEL}` line under \
         `{AFTERMATH_HEADING}` carrying either rows or the answer `none` (#445, #467):\n  {}\n\n\
         An Aftermath the walk cannot read is an Aftermath the walk does not govern, which is \
         door B one section down. When a run filed nothing, the answer is `none` and nothing \
         else — `none yet` or `none of it filed` is a follow-up that exists and has no issue.",
        FIRST_AFTERMATH_GOVERNED_RELEASE.0,
        FIRST_AFTERMATH_GOVERNED_RELEASE.1,
        FIRST_AFTERMATH_GOVERNED_RELEASE.2,
        shapeless.join("\n  ")
    );

    assert!(
        unfiled.is_empty(),
        "a `Final` release record carries a follow-up with no issue (#445, #467, #486, #563):\n  \
         {}\n\n\
         Every row under `{FOLLOW_UPS_LABEL}` opens with a link to {ISSUE_URL}<number> — \
         including rows after a blank line, rows after a wrapped line, rows after a wrapped \
         line back at column 0, rows nested under \
         another row, rows under any list marker (`-`, `*`, `+`, `2.`, `2)`), and rows under \
         an answer of `none`. **Opening with it, not merely \
         containing it**: record 07's own bad row cited \
         the guard that was bypassed, and the row above it cited somebody else's issue for \
         context, so a rule asking whether the row mentioned an issue anywhere would have \
         passed the very defect it was written for.\n\n\
         `not yet filed` is not a follow-up that was filed. File it, then link it.",
        unfiled.join("\n  ")
    );
}

/// Record 07's rollback row **as it stood at `00a27b4`**, verbatim: the row
/// rule 10 was written for, and the row every shape in
/// [record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md)
/// finding 4 carried.
const RECORD_07_UNFILED_ROW: &str = "  - **`deploy.sh`'s rollback command exits 1 on a healthy rollback to `0.6.0`** · **reproduced** · **not yet filed** · the guard is [#367](https://github.com/sujanto-gaws/kelir/pull/367)'s `/version.json` assertion, which reads the single-page fallback every frontend image before it serves as an empty version — see *The failure this row asks to be recorded*";

/// Record 07's first row, verbatim: a filed follow-up, for the shapes that need
/// one above the break.
const RECORD_07_FILED_ROW: &str = r"  - [`#404` — §2.9 never gained the stated-versus-run mutation rule it was ordered to](https://github.com/sujanto-gaws/kelir/issues/404) · **reproduced** · found while building [#395](https://github.com/sujanto-gaws/kelir/issues/395); the missing sentence is verifiable by `grep -nE '\bdated\b|\bSeen red\b'` over the coding standard, which returns nothing, and [#376](https://github.com/sujanto-gaws/kelir/issues/376) asserts the rule exists";

/// Where record 07 is, for the two tests that read it as it is on disk.
const RECORD_07: &str = "projects/releases/07. Release v0.7.0.md";

/// A synthetic `Final` record for `v0.8.0` whose Aftermath carries `follow_ups`
/// — the shape of finding 4's probes, as text rather than as a file planted in
/// `projects/releases/`.
///
/// **The block-quoted note and the closing sentence are kept**, because they
/// are what a real record has after its Aftermath list and what the walk must
/// stop before.
fn record_with_follow_ups(follow_ups: &str) -> String {
    format!(
        "# Release v0.8.0 — 2099-01-01\n\
         \n\
         **Status:** Final · **Last updated:** 2099-01-01\n\
         \n\
         {AFTERMATH_HEADING}\n\
         \n\
         - **Issues found post-release:** none\n\
         {follow_ups}\n\
         \n\
         > **A follow-up filed from a release run says whether its mechanism was *reproduced* \
         or *only observed*.**\n\
         \n\
         Set this document's header status to `Final` when the release is verified in \
         production.\n"
    )
}

/// Whether rule 10 lets a record through.
fn accepted(body: &str) -> bool {
    read_aftermath(body) == Aftermath::Unfiled(Vec::new())
}

/// Whether rule 10 refuses a record **by quoting record 07's unfiled row** —
/// the right row, rather than some other refusal that happens to be red.
fn refuses_the_unfiled_row(body: &str) -> bool {
    matches!(
        read_aftermath(body),
        Aftermath::Unfiled(rows) if rows.len() == 1 && rows[0].contains("**not yet filed**")
    )
}

/// **Shape A: an answer that contains `none` is not the answer `none`**
/// ([#467](https://github.com/sujanto-gaws/kelir/issues/467)).
///
/// [Record 16](../../projects/verifications/16.%20Sprint%2018%20Independent%20Pass.md)
/// finding 4 found shape A passing rule 10. **It is now shut twice** — by the
/// whole-answer match in [`says_none`], and by [`read_aftermath`] judging the
/// rows under any answer — so shape A itself reddens only with both guards
/// off. The cases that pin the match alone are A's answer with its row taken
/// away, and a `none` wrapped onto the words after it.
#[test]
fn an_answer_that_contains_none_is_not_the_answer_none() {
    let shape_a = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one, and none of it filed yet:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&shape_a),
        "shape A: an answer containing `none` settled the Aftermath and record 07's unfiled \
         row went unread"
    );

    let shape_a_answer_alone =
        record_with_follow_ups("- **Follow-ups filed:** one, and none of it filed yet:");
    assert_eq!(
        read_aftermath(&shape_a_answer_alone),
        Aftermath::Unreadable,
        "shape A's answer with no row under it promises a follow-up and names none; only the \
         whole-answer match refuses it"
    );

    let wrapped =
        record_with_follow_ups("- **Follow-ups filed:** none\n    of it filed yet, see below");
    assert_eq!(
        read_aftermath(&wrapped),
        Aftermath::Unreadable,
        "an answer of `none` wrapped onto `of it filed yet` is one answer, and it is not `none`"
    );
}

/// **Shape B: a row that contains `none` is still a follow-up**
/// ([#467](https://github.com/sujanto-gaws/kelir/issues/467)).
///
/// Rows used to be excused by the same substring match as the answer, so record
/// 07's unfiled row with `— recorded nonetheless` appended passed.
#[test]
fn a_row_that_contains_none_is_still_a_follow_up() {
    let shape_b = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW} — recorded nonetheless"
    ));
    assert!(
        refuses_the_unfiled_row(&shape_b),
        "shape B: `— recorded nonetheless` on the row passed it, because rows were also \
         excused by a substring `none`"
    );

    // Seen green 2026-09-16 and closed here: restoring the row excuse as a
    // *whole-answer* `none` left every test green, because B's row is not
    // `none` either way. `read_aftermath`'s doc says a row cannot say `none`,
    // and a sentence naming an input has a test that sends it (§2.9).
    let a_row_of_none = record_with_follow_ups("- **Follow-ups filed:** one:\n  - none");
    assert_eq!(
        read_aftermath(&a_row_of_none),
        Aftermath::Unfiled(vec!["- none".to_owned()]),
        "`none` answers the label; a row is a follow-up, and a follow-up opens with its issue"
    );
}

/// **[`says_none`] matches the whole answer**, with the two allowances its doc
/// names and nothing else.
#[test]
fn says_none_matches_the_whole_answer() {
    for answer in ["none", "None", "NONE", "`none`", "none.", "  none  "] {
        assert!(says_none(answer), "{answer:?} is the answer `none`");
    }

    for answer in [
        "one, and none of it filed yet:",
        "none yet",
        "none of them",
        "nonetheless",
        "none from this rehearsal.",
        "`none` yet",
        "none..",
    ] {
        assert!(
            !says_none(answer),
            "{answer:?} contains `none` and is not the answer `none` — the substring match \
             #467 replaced accepted it"
        );
    }
}

/// **Shape C: a blank line does not end the follow-up block**
/// ([#467](https://github.com/sujanto-gaws/kelir/issues/467)).
///
/// Markdown renders a filed row, a blank line and an unfiled row as one loose
/// list. The walk stopped at the blank line, and passed.
#[test]
fn a_blank_line_does_not_hide_the_rows_after_it() {
    let shape_c = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&shape_c),
        "shape C: the walk stopped at the blank line and record 07's unfiled row, one list \
         item further down, went unread"
    );

    let blank_lines_everywhere = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n\n{RECORD_07_FILED_ROW}\n\n\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&blank_lines_everywhere),
        "a blank line under the answer and two between the rows are still one list"
    );
}

/// **Shape D: a wrapped line does not end the follow-up block**
/// ([#467](https://github.com/sujanto-gaws/kelir/issues/467)).
///
/// Markdown renders a filed row, an indented line that is not a list item, and
/// an unfiled row as a wrapped item followed by another. The walk stopped at
/// the wrapped line, and passed.
#[test]
fn a_wrapped_line_does_not_hide_the_rows_after_it() {
    let shape_d = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n    \
         and the issue carries the reproduction in full\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&shape_d),
        "shape D: the walk stopped at the wrapped line and record 07's unfiled row, the next \
         list item, went unread"
    );

    let nested = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n  {RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&nested),
        "an unfiled row nested under a filed one is a row, and it opens with no issue"
    );
}

/// The CommonMark list markers a row can open with, each followed by the
/// space or tab that makes it one. `- ` is the control: the one marker the walk
/// read before [#486](https://github.com/sujanto-gaws/kelir/issues/486).
const LIST_MARKERS: [&str; 10] = [
    "- ", "* ", "+ ", "2. ", "2) ", "-\t", "*\t", "1. ", "10) ", "3.\t",
];

/// `row`, a record 07 row opening `  - `, written under `marker` instead.
fn under_marker(row: &str, marker: &str) -> String {
    let text = row
        .strip_prefix("  - ")
        .expect("record 07's rows open `  - `");
    format!("  {marker}{text}")
}

/// **A follow-up under any list marker is a row**
/// ([#486](https://github.com/sujanto-gaws/kelir/issues/486)).
///
/// [Record 17](../../projects/verifications/17.%20Sprint%2019%20and%20Sprint%2017%20Independent%20Pass.md)
/// finding 5: under `two:`, record 07's filed row and then its unfiled row
/// written with `* `, `+ `, `2. ` or `-` and a tab. The walk started a row only
/// at `- `, joined the unfiled row to the filed one as a wrapped line, and
/// passed all four. CommonMark renders each as a list item of its own.
#[test]
fn a_follow_up_under_any_list_marker_is_a_row() {
    for marker in LIST_MARKERS {
        let unfiled = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n{}",
            under_marker(RECORD_07_UNFILED_ROW, marker)
        ));
        assert!(
            refuses_the_unfiled_row(&unfiled),
            "record 07's unfiled row under {marker:?}, after a filed row, was joined to it and \
             went unread: {:?}",
            read_aftermath(&unfiled)
        );

        let filed = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n{}",
            under_marker(RECORD_07_FILED_ROW, marker)
        ));
        assert!(
            accepted(&filed),
            "a row under {marker:?} opening with its issue link is a filed follow-up: {:?}",
            read_aftermath(&filed)
        );
    }

    // The struck-through row still starts a row with no marker at all.
    let struck = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n  \
         ~~[#999](https://github.com/sujanto-gaws/kelir/issues/999) — a duplicate~~\n{}",
        under_marker(RECORD_07_UNFILED_ROW, "* ")
    ));
    assert!(
        refuses_the_unfiled_row(&struck),
        "a `~~` row and a `* ` row under it are two rows, and only the second is unfiled: {:?}",
        read_aftermath(&struck)
    );
}

/// **A marker with a space and nothing after it starts a row, and the line
/// below is its text** ([#486](https://github.com/sujanto-gaws/kelir/issues/486)).
///
/// [`follow_up_block`] hands [`after_list_marker`] the untrimmed line, so the
/// trailing space is still there to make `  * ` a marker. Only a bare marker
/// ending its line is rule 10's stated limit.
#[test]
fn a_marker_with_only_a_space_after_it_starts_a_row() {
    for marker in ["* ", "- ", "2. ", "+\t"] {
        let unfiled = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n  {marker}\n    {}",
            RECORD_07_UNFILED_ROW.trim_start_matches("  - ")
        ));
        assert!(
            refuses_the_unfiled_row(&unfiled),
            "{marker:?} and nothing else, with record 07's unfiled row on the line below, is \
             one unfiled row: {:?}",
            read_aftermath(&unfiled)
        );

        let filed = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n  {marker}\n    {}",
            RECORD_07_FILED_ROW.trim_start_matches("  - ")
        ));
        assert!(
            accepted(&filed),
            "{marker:?} and nothing else, with a filed row's text on the line below, is one \
             filed row: {:?}",
            read_aftermath(&filed)
        );
    }
}

/// **A wrapped line that only looks like a marker is still a wrapped line**
/// ([#486](https://github.com/sujanto-gaws/kelir/issues/486)).
///
/// The other side of [`a_follow_up_under_any_list_marker_is_a_row`]: a marker
/// is one only with a space or a tab after it, and only at the line's start.
/// Each line here is joined to the filed row above it, so the row stays filed.
#[test]
fn a_line_that_only_looks_like_a_marker_continues_the_row() {
    for wrapped in [
        "**bold**, which opens with `*` and is not a `*` marker",
        "*emphasis* opens with `*` too",
        "2026-09-17, a date",
        "2.5 hours, a number and a stop",
        "404 is an issue number, not an ordered marker",
        "1234567890. ten digits, one more than CommonMark allows",
        "-1 is the exit code",
        "--force is a flag",
        "+1 from the pass",
        "and a marker later in the line: - * + 2. 2)",
    ] {
        let body = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}\n    {wrapped}"
        ));
        // #974: the reader returns every block, and this record has one.
        let [(_, rows)] = &follow_up_block(&body)[..] else {
            panic!("the block is readable");
        };
        assert_eq!(
            rows.len(),
            1,
            "{wrapped:?} is a wrapped line of the row above, not a row: {rows:?}"
        );
        assert!(
            accepted(&body),
            "{wrapped:?} under a filed row: {:?}",
            read_aftermath(&body)
        );
    }
}

/// **An answer of `none` does not excuse the rows under it**
/// ([#467](https://github.com/sujanto-gaws/kelir/issues/467)).
///
/// Not one of finding 4's shapes: it is the door behind shape A. Before this
/// change a `none` answer skipped the rows entirely, so an exact `none` with
/// record 07's row beneath it passed as surely as `none of it filed yet` did.
#[test]
fn an_answer_of_none_does_not_excuse_the_rows_under_it() {
    let contradicted = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** none\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&contradicted),
        "the answer said `none` and a follow-up with no issue sat under it, unread"
    );
}

/// **What rule 10 accepts is still accepted**, so the shapes above are refused
/// for what they carry rather than because the rule now refuses everything.
///
/// Record 07 as it is, the answer `none` alone, a row opening with an issue
/// link, and a withdrawn struck-through one — plus C and D with the unfiled
/// row filed, which is what shows a blank line or a wrapped line is not itself
/// the thing refused.
#[test]
fn the_shapes_rule_10_accepts_are_still_accepted() {
    let record_07 =
        fs::read_to_string(repository_root().join(RECORD_07)).expect("record 07 is readable");
    assert!(
        accepted(&record_07),
        "record 07 as it is, with #440 opening the row that was unfiled, passes rule 10: {:?}",
        read_aftermath(&record_07)
    );

    for answer in ["none", "`none`", "None."] {
        let clean = record_with_follow_ups(&format!("- **Follow-ups filed:** {answer}"));
        assert!(
            accepted(&clean),
            "the answer {answer:?} alone says a clean run filed nothing: {:?}",
            read_aftermath(&clean)
        );
    }

    let filed = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}"
    ));
    assert!(
        accepted(&filed),
        "a row opening with an issue link is a filed follow-up"
    );

    let withdrawn = record_with_follow_ups(
        "- **Follow-ups filed:** one, withdrawn:\n  \
         - ~~[#999](https://github.com/sujanto-gaws/kelir/issues/999) — a duplicate~~ · \
         **only observed** · withdrawn in favour of #404",
    );
    assert!(
        accepted(&withdrawn),
        "a withdrawn follow-up opening with a struck-through issue link is still a filed one"
    );

    let c_filed = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n\n{RECORD_07_FILED_ROW}"
    ));
    assert!(
        accepted(&c_filed),
        "shape C with both rows filed: a loose list is not a defect"
    );

    let d_filed = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n    \
         and the issue carries the reproduction in full\n{RECORD_07_FILED_ROW}"
    ));
    assert!(
        accepted(&d_filed),
        "shape D with both rows filed: a wrapped row is not a defect"
    );

    // Seen green 2026-09-16 and closed here: letting the walk run past a
    // column-0 line left every test green, because no fixture put an indented
    // list under the *next* top-level item. Record 02's Aftermath has exactly
    // that shape, and its rows are not follow-ups.
    let next_item = record_with_follow_ups(
        "- **Follow-ups filed:** none\n\
         - **Carried into the sprint plan:**\n  \
         - the Sprint 5 exit debt, closed by items 1–4",
    );
    assert!(
        accepted(&next_item),
        "the block ends at the next top-level item, so rows under another label are not read \
         as follow-ups: {:?}",
        read_aftermath(&next_item)
    );
}

/// **What rule 10 refused before [#467](https://github.com/sujanto-gaws/kelir/issues/467)
/// is still refused** — record 07's own row first, then the four refusals of
/// 2026-09-14, committed here rather than run once and deleted.
#[test]
fn record_07_at_00a27b4_and_the_earlier_probes_are_still_refused() {
    let control = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&control),
        "finding 4's control: record 07's unfiled row, alone under `one:`"
    );

    // Record 07 read from disk and never written: the row is swapped in memory.
    let record_07 =
        fs::read_to_string(repository_root().join(RECORD_07)).expect("record 07 is readable");
    let filed_row = "  - [#440](https://github.com/sujanto-gaws/kelir/issues/440) — ";
    assert_eq!(
        record_07
            .lines()
            .filter(|line| line.starts_with(filed_row))
            .count(),
        1,
        "record 07 carries its #440 row exactly once — a settled record is not amended, so \
         this failing means somebody amended it"
    );
    let at_00a27b4 = record_07
        .lines()
        .map(|line| {
            if line.starts_with(filed_row) {
                RECORD_07_UNFILED_ROW
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        refuses_the_unfiled_row(&at_00a27b4),
        "record 07 with its rollback row restored to `00a27b4` is the defect rule 10 exists for"
    );

    let contains_but_does_not_open = record_with_follow_ups(
        "- **Follow-ups filed:** one:\n  \
         - the rollback exits 1 · **reproduced** · \
         see [#440](https://github.com/sujanto-gaws/kelir/issues/440)",
    );
    assert!(
        !accepted(&contains_but_does_not_open),
        "a row that contains an issue link but does not open with one"
    );

    let pull_request = record_with_follow_ups(
        "- **Follow-ups filed:** one:\n  \
         - [#367](https://github.com/sujanto-gaws/kelir/pull/367) — the guard that was bypassed",
    );
    assert!(
        !accepted(&pull_request),
        "a row opening with a pull request rather than an issue"
    );

    let no_label = record_with_follow_ups("- **Carried into the sprint plan:** the rollback fix");
    assert_eq!(
        read_aftermath(&no_label),
        Aftermath::Unreadable,
        "an Aftermath with no follow-ups label"
    );

    let promised = record_with_follow_ups("- **Follow-ups filed:** one:");
    assert_eq!(
        read_aftermath(&promised),
        Aftermath::Unreadable,
        "an answer that promises a follow-up with no row under it"
    );
}

// ---------------------------------------------------------------------------
// A lazy line at column 0 (#563)
// ---------------------------------------------------------------------------

/// A wrapped line of record 07's filed row, as #563's probes wrote it.
const WRAPPED: &str = "and the issue carries the reproduction in full";

/// Record 07's filed row, `between`, and then `row` under `marker`: the shape
/// of #563's probes.
fn row_after(between: &str, row: &str, marker: &str) -> String {
    record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n{between}\n{}",
        under_marker(row, marker)
    ))
}

/// **A lazy line at column 0 does not hide the rows after it**
/// ([#563](https://github.com/sujanto-gaws/kelir/issues/563)).
///
/// The `test-engineer` gate on [#486](https://github.com/sujanto-gaws/kelir/issues/486)
/// wrote a filed row, a wrapped line back at column 0, and record 07's unfiled
/// row under it. CommonMark reads the column-0 line as a lazy continuation of
/// the row above, and the list goes on, so a reader sees the unfiled row as
/// the next follow-up. The walk ended the block at the column-0 line, and
/// passed. A line indented only with a non-breaking space is the same line to
/// CommonMark, which indents with spaces and tabs alone.
#[test]
fn a_lazy_line_at_column_0_does_not_hide_the_rows_after_it() {
    let nbsp = format!("\u{a0}{WRAPPED}");
    let em_spaces = format!("\u{2003}\u{2003}{WRAPPED}");
    let nbsp_marker = format!("\u{a0}\u{a0}* {WRAPPED}");

    for (probe, between, marker) in [
        ("P27", WRAPPED, "* "),
        ("P28", WRAPPED, "- "),
        ("P29", nbsp.as_str(), "* "),
        ("P29 with two em spaces", em_spaces.as_str(), "* "),
        ("P29, `* ` after the space", nbsp_marker.as_str(), "* "),
        ("an issue number, not a heading", "#404 carries it", "* "),
        ("an HTML tag, a stated limit", "<details>", "* "),
        ("seven hashes, not a heading", "####### seven", "* "),
        ("two dashes, not a thematic break", "--", "* "),
        ("a backtick after three, not a fence", "```a`b", "* "),
    ] {
        let unfiled = row_after(between, RECORD_07_UNFILED_ROW, marker);
        assert!(
            refuses_the_unfiled_row(&unfiled),
            "{probe}: record 07's unfiled row under {marker:?}, after a lazy line {between:?}, \
             went unread or was not alone: {:?}",
            read_aftermath(&unfiled)
        );

        let filed = row_after(between, RECORD_07_FILED_ROW, marker);
        assert!(
            accepted(&filed),
            "{probe}'s control: the later row filed, and the lazy line joined to the row above \
             it rather than read as a row: {:?}",
            read_aftermath(&filed)
        );
    }

    let under_the_answer = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two,\nboth below:\n{RECORD_07_FILED_ROW}\n{WRAPPED}\n\
         and wrapped again\n{}",
        under_marker(RECORD_07_UNFILED_ROW, "* ")
    ));
    assert!(
        refuses_the_unfiled_row(&under_the_answer),
        "a lazy line under the answer joins the answer, and two lazy lines in a row are one \
         paragraph: {:?}",
        read_aftermath(&under_the_answer)
    );

    let after_a_loose_row = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** two:\n{RECORD_07_FILED_ROW}\n\n{RECORD_07_FILED_ROW}\n{WRAPPED}\n{}",
        under_marker(RECORD_07_UNFILED_ROW, "* ")
    ));
    assert!(
        refuses_the_unfiled_row(&after_a_loose_row),
        "a blank line earlier in the list does not end it at a later lazy line: {:?}",
        read_aftermath(&after_a_loose_row)
    );
}

/// **The block still ends where CommonMark ends the list**
/// ([#563](https://github.com/sujanto-gaws/kelir/issues/563)): at a column-0
/// line after a blank line, and at a column-0 line that starts a block of its
/// own, even directly after a row. Each is followed by record 07's unfiled
/// row, which a reader sees outside the follow-up list.
#[test]
fn a_column_0_line_that_ends_the_list_still_ends_the_block() {
    // P30: the closing paragraph of records 06 to 09 follows a blank line.
    for between in [format!("\n{WRAPPED}"), format!("\n\u{a0}{WRAPPED}")] {
        let p30 = row_after(&between, RECORD_07_UNFILED_ROW, "* ");
        assert!(
            accepted(&p30),
            "P30: a column-0 line after a blank line ends the list, and the row under it is \
             another list's: {:?}",
            read_aftermath(&p30)
        );
    }

    for opener in [
        "- another top-level item",
        "* another top-level item",
        "+ another top-level item",
        "1. an ordered list",
        "2) an ordered list",
        "-",
        "> a note",
        "# A heading",
        "###### A heading",
        "#",
        "##\tA heading after a tab",
        "```",
        "~~~",
        "---",
        "***",
        "___",
        "_ _ _",
    ] {
        let body = row_after(opener, RECORD_07_UNFILED_ROW, "* ");
        assert!(
            accepted(&body),
            "{opener:?} at column 0, directly after a row, starts a block of its own: {:?}",
            read_aftermath(&body)
        );
    }
}

// ---------------------------------------------------------------------------
// Where a citation points (#483)
// ---------------------------------------------------------------------------

/// Record 15, as record 07 cites it.
const RECORD_15_CITED: &str = "../verifications/15.%20Sprint%2016%20Independent%20Pass.md";

/// Record 15, as it is named on disk.
const RECORD_15: &str = "15. Sprint 16 Independent Pass.md";

/// Record 16, which no release before `v0.8.0` cited.
const RECORD_16_CITED: &str = "../verifications/16.%20Sprint%2018%20Independent%20Pass.md";

/// Record 19, which no release has cited.
const RECORD_19_CITED: &str = "../verifications/19.%20Sprint%2020%20Independent%20Pass.md";

/// Record 15 with a query that reads like a path to record 19. A browser opens
/// record 15.
const QUERY_OVER_15: &str = "../verifications/15.%20Sprint%2016%20Independent%20Pass.md?/../../verifications/19.%20Sprint%2020%20Independent%20Pass.md";

/// Record 17 finding 2's three shapes: record 15 spelt twice more, and a path
/// through `verifications/` to a file that is not a verification record.
const FINDING_2_SHAPES: [&str; 3] = [
    "../verifications/./15.%20Sprint%2016%20Independent%20Pass.md",
    "../verifications/%31%35.%20Sprint%2016%20Independent%20Pass.md",
    "../verifications/../releases/07.%20Release%20v0.7.0.md",
];

/// A governed release, as the rules carry it.
fn release(version: (u32, u32, u32), name: &str, cited: &[&str]) -> Release {
    (
        version,
        name.to_owned(),
        cited.iter().map(|&record| record.to_owned()).collect(),
    )
}

/// `v0.7.0` citing record 15, then `v0.8.0` citing `cited` — the history
/// record 17 finding 2 planted its probes into.
fn after_v0_7_0(cited: &[&str]) -> Vec<Release> {
    vec![
        release((0, 7, 0), "07. Release v0.7.0.md", &[RECORD_15_CITED]),
        release((0, 8, 0), "08. Release v0.8.0.md", cited),
    ]
}

/// **Every spelling of record 15 is record 15.** The accepted shapes, each
/// sent through the one function rules 2, 3, 6 and 7 read a citation by.
#[test]
fn a_citation_is_read_as_the_record_it_points_at() {
    let record_15 = Ok(RECORD_15.to_owned());

    for (cited, how) in [
        (RECORD_15_CITED, "the house spelling"),
        (FINDING_2_SHAPES[0], "finding 2: a `./` in the path"),
        (FINDING_2_SHAPES[1], "finding 2: the number percent-encoded"),
        (
            "../verifications/..%2Fverifications%2F15.%20Sprint%2016%20Independent%20Pass.md",
            "an encoded `%2F`",
        ),
        (
            "../verifications/..%2fverifications%2f15.%20Sprint%2016%20Independent%20Pass.md",
            "an encoded `%2f`, lower case",
        ),
        (
            "../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            "the long way round, through the repository root",
        ),
        (
            "..//verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            "a doubled `/`",
        ),
        (
            "../verifications/15.%20Sprint%2016%20Independent%20Pass.md#7-findings",
            "a `#fragment`",
        ),
        (
            "../verifications/15.%20Sprint%2016%20Independent%20Pass.md?plain=1",
            "a `?query`",
        ),
        (
            QUERY_OVER_15,
            "a `?query` shaped like a path to record 19, which a browser does not follow",
        ),
        (
            "../verifications/15. Sprint 16 Independent Pass.md",
            "no encoding at all",
        ),
    ] {
        assert_eq!(normalised_citation(cited), record_15, "{how}: {cited}");
    }
}

/// **A citation that points anywhere but directly into
/// `projects/verifications/` names no record**, whatever it reaches on disk.
#[test]
fn a_citation_outside_the_verifications_folder_is_refused() {
    for (cited, refusal, how) in [
        (
            FINDING_2_SHAPES[2],
            Refusal::OutsideVerifications,
            "finding 2: through `verifications/` to a release record",
        ),
        (
            "../verifications/..%2Freleases%2F07.%20Release%20v0.7.0.md",
            Refusal::OutsideVerifications,
            "the same, with the separators encoded",
        ),
        (
            "../verifications/sub/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::OutsideVerifications,
            "a subfolder",
        ),
        (
            "../verifications/../../projects/Verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::OutsideVerifications,
            "`Verifications/`, which Windows opens and Linux does not",
        ),
        (
            "../../../../verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::OutsideVerifications,
            "above the repository root",
        ),
        (
            "/projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::NotRelative,
            "an absolute path",
        ),
        (
            "%2Fprojects/verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::NotRelative,
            "an absolute path, its `/` encoded",
        ),
        (
            "https://github.com/sujanto-gaws/kelir/blob/main/projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::NotRelative,
            "a URL",
        ),
        (
            "C:/kelir/projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md",
            Refusal::NotRelative,
            "a drive",
        ),
        (
            "../verifications/..%5Creleases%5C07.%20Release%20v0.7.0.md",
            Refusal::Backslash,
            "an encoded backslash",
        ),
    ] {
        assert_eq!(normalised_citation(cited), Err(refusal), "{how}: {cited}");
    }

    assert_eq!(
        normalised_citation("../verifications/%2531%2535.%20Sprint%2016%20Independent%20Pass.md"),
        Ok("%31%35. Sprint 16 Independent Pass.md".to_owned()),
        "a double-encoded number is decoded once, as a browser does — to a name with no \
         number, which is on no disk"
    );

    let on_disk = verification_files();
    assert!(
        unresolved(
            "../verifications/%2531%2535.%20Sprint%2016%20Independent%20Pass.md",
            &on_disk
        )
        .is_some(),
        "so rule 6 refuses it"
    );
    assert!(
        unresolved(
            "../verifications/15.%20sprint%2016%20independent%20pass.md",
            &on_disk
        )
        .is_some(),
        "rule 6 matches a name against the listing byte for byte, as CI's Linux would, \
         even where this filesystem would open it"
    );
    assert!(
        unresolved(FINDING_2_SHAPES[2], &on_disk).is_some(),
        "rule 6 refuses finding 2's release record, which is on disk"
    );
    assert!(
        unresolved(RECORD_15_CITED, &on_disk).is_none()
            && unresolved(FINDING_2_SHAPES[0], &on_disk).is_none(),
        "and accepts record 15 in the house spelling and another, so the refusals above are \
         about where the citations point"
    );
}

/// **The whole path is the citation, and a `?query` or `#fragment` does not
/// stop it being one.**
#[test]
fn a_citation_is_read_whole_from_the_link() {
    let body = format!(
        "[a]({}) [b]({}#7) [c](../verifications/) `{}` [d]({}/) [e]({}?plain=1)\n\
         [r]:{}\n",
        FINDING_2_SHAPES[0],
        FINDING_2_SHAPES[2],
        RECORD_16_CITED,
        RECORD_15_CITED,
        RECORD_15_CITED,
        RECORD_19_CITED
    );

    assert_eq!(
        citations(&body),
        BTreeSet::from([
            FINDING_2_SHAPES[0].to_owned(),
            format!("{}#7", FINDING_2_SHAPES[2]),
            format!("{RECORD_15_CITED}?plain=1"),
            RECORD_19_CITED.to_owned(),
        ]),
        "the prefix is kept so the path can be resolved, a query or fragment is allowed, and a \
         reference definition with no space after its colon is read without the `[r]:`; the \
         folder link, a code span and a trailing `/` are not citations, as they were not \
         before #483"
    );
}

/// **Rules 2 and 7 refuse each of finding 2's shapes**, planted after
/// `v0.7.0` exactly as record 17 planted them, and accept the control.
#[test]
fn rules_2_and_7_refuse_a_record_already_cited_under_another_spelling() {
    for shape in FINDING_2_SHAPES {
        let releases = after_v0_7_0(&[shape]);

        assert_eq!(
            recycled(&releases).len(),
            1,
            "rule 2 counted {shape} as a record no earlier release cited"
        );
        assert_eq!(
            backward(&releases).len(),
            1,
            "rule 7 did not refuse {shape}"
        );
    }

    let control = after_v0_7_0(&[RECORD_15_CITED]);
    assert_eq!(
        recycled(&control).len(),
        1,
        "the house spelling of record 15"
    );
    assert_eq!(
        backward(&control).len(),
        1,
        "the house spelling of record 15"
    );

    // A number the path passes through and leaves: the text after the last
    // `verifications/` reads 99, and the link opens record 15. Windows opens
    // it even though no folder `99. A Pass` exists, because it resolves `..`
    // before looking.
    let passes_through_99 =
        "../verifications/99.%20A%20Pass/../15.%20Sprint%2016%20Independent%20Pass.md";
    let releases = after_v0_7_0(&[passes_through_99]);
    assert_eq!(
        recycled(&releases).len(),
        1,
        "rule 2 counted {passes_through_99} as a new record"
    );
    assert_eq!(
        backward(&releases).len(),
        1,
        "rule 7 read 99 off {passes_through_99}, which is record 15"
    );

    let releases = after_v0_7_0(&[QUERY_OVER_15]);
    assert!(
        recycled(&releases).len() == 1 && backward(&releases).len() == 1,
        "rules 2 and 7 read {QUERY_OVER_15} as record 19; a browser opens record 15"
    );

    let new = after_v0_7_0(&[RECORD_16_CITED]);
    assert!(
        recycled(&new).is_empty() && backward(&new).is_empty(),
        "record 16, which v0.7.0 did not cite, is a new reading"
    );

    let new_and_old = after_v0_7_0(&[RECORD_16_CITED, FINDING_2_SHAPES[0]]);
    assert!(
        recycled(&new_and_old).is_empty() && backward(&new_and_old).is_empty(),
        "an old record cited beside a new one takes nothing away"
    );
}

/// **A governed release that points at no numbered record is red, not
/// skipped** — the `continue` that let all three of finding 2's shapes past
/// rule 7 under the old reading.
#[test]
fn a_release_with_no_numbered_citation_is_refused() {
    for cited in [
        FINDING_2_SHAPES[2],
        "../verifications/A%20Pass%20With%20No%20Number.md",
        "../verifications/%2531%2535.%20Sprint%2016%20Independent%20Pass.md",
        "../verifications/sub/16.%20Sprint%2018%20Independent%20Pass.md",
    ] {
        let alone = vec![release((0, 8, 0), "08. Release v0.8.0.md", &[cited])];

        assert_eq!(
            backward(&alone).len(),
            1,
            "rule 7 skipped a release whose only citation is {cited}"
        );
        assert_eq!(
            recycled(&alone).len(),
            usize::from(normalised_citation(cited).is_err()),
            "rule 2 refuses {cited} exactly when it points outside the folder: a name inside              it is new to rule 2 whether or not it has a number, and rule 6 decides whether it              is there"
        );
    }

    let silent = vec![release((0, 8, 0), "08. Release v0.8.0.md", &[])];
    assert!(
        backward(&silent).is_empty() && recycled(&silent).is_empty(),
        "a release citing nothing is rule 1's alone"
    );
}

// ---------------------------------------------------------------------------
// The tag carries its record (#484)
// ---------------------------------------------------------------------------

/// Rule 11. **A release tag's commit already holds that release's record**, in
/// the house shape.
///
/// The record is never `Final` at its own tag, since its Ship and Aftermath
/// rows happen after it, so rules 1–10 can only close the record. This rule
/// and the next are what read the tag.
#[test]
fn a_release_tag_carries_its_record() {
    let refused: Vec<_> = governed_tags()
        .into_iter()
        .filter_map(|(tag, version)| {
            record_at_tag(version, &release_directory_at_tag(&tag))
                .err()
                .map(|why| format!("{tag} — {why}"))
        })
        .collect();

    assert!(
        refused.is_empty(),
        "a release tag's commit does not carry its release record (#484):\n  {}\n\n\
         The record, with its Independent pass row citing a verification record, is \
         committed before the tag (release process §4 step 5). A tag already pushed is \
         settled; this is red until the tag is moved, or the floor is argued.",
        refused.join("\n  ")
    );
}

/// Rule 12. **The record at the tag already cites its pass**: a status the
/// process defines, and a citation that resolves, is new, and is above the
/// high-water mark — read from `git show <tag>:<record>`.
///
/// **Everything is read from the tag's own tree, nothing from HEAD**: the
/// record's name, its body, the earlier release records (whatever their
/// status, as they stood at the tag) and the verification records a citation
/// may name. So the answer for a tag is the same from any checkout that has
/// fetched it.
#[test]
fn a_release_tag_s_record_already_cites_its_pass() {
    let mut missing = Vec::new();
    let mut refused = Vec::new();

    for (tag, version) in governed_tags() {
        let listing = release_directory_at_tag(&tag);
        let name = match record_at_tag(version, &listing) {
            Ok(name) => name,
            Err(why) => {
                missing.push(format!("{tag} — {why}"));
                continue;
            }
        };

        let read = |name: &str| record_body_at_tag(&tag, &format!("{RELEASES}/{name}"));
        let body = match read(&name) {
            Ok(body) => body,
            Err(why) => {
                missing.push(format!("{tag} — {why}"));
                continue;
            }
        };

        let at_tag: Vec<_> = listing
            .iter()
            .filter_map(|other| {
                let at = release_version(other)?;
                let body = read(other).expect("a record the tag's tree lists is readable");
                Some((at, other.clone(), body))
            })
            .collect();

        refused.extend(refused_at_tag(
            &format!("{name} at {tag}"),
            version,
            &body,
            &earlier_releases(&at_tag, version),
            &verification_files_at_tag(&tag),
        ));
    }

    assert!(
        missing.is_empty(),
        "the tag's tree has no record for a release tag (#484):\n  {}\n\n\
         The record is committed before the tag, so the tag can be checked against it.",
        missing.join("\n  ")
    );
    assert!(
        refused.is_empty(),
        "a release record, as it stood at its tag, does not already cite a new pass (#484):\n  \
         {}\n\n\
         The Independent pass row is a Pre-flight row: it cites the verification record \
         before the tag is created, in the commit the tag points at. `Draft` is the \
         expected status there.",
        refused.join("\n  ")
    );
}

/// **The tag names the walk reads as releases, and the ones it does not.**
#[test]
fn the_tag_parser_accepts_only_a_release_tag() {
    for (name, version) in [
        ("v0.7.0", Some((0, 7, 0))),
        ("v10.0.12", Some((10, 0, 12))),
        ("v1.2", None),
        ("1.2.3", None),
        ("v1.2.3-rc1", None),
        ("v1.2.3.4", None),
        ("v1..3", None),
        ("v+1.2.3", None),
        ("V1.2.3", None),
    ] {
        assert_eq!(tag_version(name), version, "{name}");
    }
}

/// **Rule 11 refuses a tree with no record**, `v0.6.0`'s listing verbatim,
/// and accepts `v0.7.0`'s.
#[test]
fn rule_11_judges_a_tag_s_listing() {
    let v0_6_0: Vec<String> = [
        RELEASE_TEMPLATE,
        "01. Release v0.1.0.md",
        "02. Release v0.2.0.md",
        "03. Release v0.3.0.md",
        "04. Release v0.4.0.md",
        "05. Release v0.5.0.md",
    ]
    .map(str::to_owned)
    .to_vec();
    assert!(
        record_at_tag((0, 6, 0), &v0_6_0).is_err_and(|why| why.contains("has no record")),
        "v0.6.0's tree has no record 06"
    );

    let mut v0_7_0 = v0_6_0.clone();
    v0_7_0.extend(["06. Release v0.6.0.md", "07. Release v0.7.0.md"].map(str::to_owned));
    assert_eq!(
        record_at_tag((0, 7, 0), &v0_7_0),
        Ok("07. Release v0.7.0.md".to_owned())
    );

    let mut stray = v0_7_0.clone();
    stray.push("08. Release 0.8.0.md".to_owned());
    assert!(
        record_at_tag((0, 8, 0), &stray).is_err_and(|why| why.contains("neither")),
        "rule 5's door B, at the tag"
    );
}

/// A record body as it might stand at a tag: `status`, and `cited` in its
/// Independent pass row.
fn record_at_its_tag(status: &str, cited: &[&str]) -> String {
    let links: Vec<String> = cited
        .iter()
        .map(|path| format!("[a pass]({path})"))
        .collect();
    format!(
        "# Release v0.8.0 — 2099-01-01\n\
         \n\
         **Status:** {status} · **Last updated:** 2099-01-01\n\
         \n\
         ## Pre-flight\n\
         \n\
         | **Independent pass** | … | {} |\n",
        links.join(" · ")
    )
}

/// **Rule 12 accepts a `Draft` citing a new pass, and refuses each other
/// shape** — none of which a real tag has, so they are sent as text.
#[test]
fn rule_12_judges_a_record_at_its_tag() {
    let earlier = vec![release(
        (0, 7, 0),
        "07. Release v0.7.0.md",
        &[RECORD_15_CITED],
    )];
    let on_disk = verification_files();
    let judge = |body: &str| refused_at_tag("08 at v0.8.0", (0, 8, 0), body, &earlier, &on_disk);

    assert_eq!(
        judge(&record_at_its_tag("Draft", &[RECORD_16_CITED])),
        Vec::<String>::new(),
        "the control: a Draft citing record 16, which v0.7.0 did not"
    );

    for (body, how) in [
        (record_at_its_tag("Draft", &[]), "citing nothing"),
        (
            record_at_its_tag("Draft", &[RECORD_15_CITED]),
            "citing only what v0.7.0 cited",
        ),
        (
            record_at_its_tag("Draft", &[FINDING_2_SHAPES[0]]),
            "citing record 15 under another spelling",
        ),
        (
            record_at_its_tag(
                "Draft",
                &["../verifications/99.%20A%20Pass%20That%20Was%20Never%20Written.md"],
            ),
            "citing a record that is not on disk",
        ),
        (
            record_at_its_tag("In progress", &[RECORD_16_CITED]),
            "a status the process does not define",
        ),
        (
            format!(
                "**Status:** Template\n{}",
                record_at_its_tag("Draft", &[RECORD_16_CITED])
            ),
            "two header status lines",
        ),
    ] {
        assert!(!judge(&body).is_empty(), "{how}");
    }
}

/// A verification folder, as a tag's tree might list it.
fn listed(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|&name| name.to_owned()).collect()
}

/// **An earlier release still in `Draft` counts**: its citations are spent
/// for the next tag, whether or not its record has gone `Final`.
#[test]
fn rule_12_counts_an_earlier_release_whatever_its_status() {
    let on_disk = listed(&[RECORD_15, "17. Pass.md", "18. Pass.md"]);
    let records = vec![
        (
            (0, 7, 0),
            "07. Release v0.7.0.md".to_owned(),
            record_at_its_tag("Final", &[RECORD_15_CITED]),
        ),
        (
            (0, 8, 0),
            "08. Release v0.8.0.md".to_owned(),
            record_at_its_tag("Draft", &["../verifications/17.%20Pass.md"]),
        ),
    ];
    let earlier = earlier_releases(&records, (0, 9, 0));
    let judge = |cited: &str| {
        refused_at_tag(
            "09 at v0.9.0",
            (0, 9, 0),
            &record_at_its_tag("Draft", &[cited]),
            &earlier,
            &on_disk,
        )
    };

    assert!(
        !judge("../verifications/17.%20Pass.md").is_empty(),
        "v0.8.0's record is Draft and cites 17, so v0.9.0 citing only 17 cites nothing new"
    );
    assert_eq!(
        judge("../verifications/18.%20Pass.md"),
        Vec::<String>::new(),
        "the control: 18, above what the Draft cites"
    );
}

/// **A citation resolves against the folder the tag's tree lists**, not
/// whatever the checkout holds: a record the tag carries is found, and one
/// only a later HEAD carries is not.
#[test]
fn rule_12_resolves_against_the_tag_s_own_listing() {
    let earlier = vec![release(
        (0, 7, 0),
        "07. Release v0.7.0.md",
        &[RECORD_15_CITED],
    )];
    let at_tag = listed(&[RECORD_15, "20. A Pass Only The Tag Holds.md"]);
    let judge = |cited: &str| {
        refused_at_tag(
            "08 at v0.8.0",
            (0, 8, 0),
            &record_at_its_tag("Draft", &[cited]),
            &earlier,
            &at_tag,
        )
    };

    assert_eq!(
        judge("../verifications/20.%20A%20Pass%20Only%20The%20Tag%20Holds.md"),
        Vec::<String>::new(),
        "a record in the tag's tree resolves"
    );
    assert!(
        !judge(RECORD_16_CITED).is_empty(),
        "record 16 is on this checkout's disk and not in the tag's listing"
    );
}

// ---------------------------------------------------------------------------
// The reader against the trailers (#549)
// ---------------------------------------------------------------------------

/// The first verification record that must name its reader, by number.
///
/// **Record 19 is the first record with a field to name one.** Construction
/// plan 17 §7 step 3 asked its brief for a `**Reader session:**` header line
/// *so that row 19 has a field to parse*, and [sprint plan](../../projects/planning/01.%20Sprint%20Plan.md)
/// §2 said until then that *record 15 names its session in prose, and no
/// record has a field for it*. Records 01–18 were written before the field
/// existed, and each is `Final`.
///
/// **The exemption is by number, and it is named**: rule 13 requires the line
/// of every record from this one on, and
/// `the_records_before_the_reader_field_are_named_rather_than_silently_skipped`
/// counts the eighteen that lack it. **Lowering this is a claim that a settled
/// record should be amended to carry a session its reader may no longer have.
/// Raising it excuses record 19, which carries the line.**
const FIRST_READER_SESSION_RECORD: u32 = 19;

/// How many numbered records sit below [`FIRST_READER_SESSION_RECORD`] with no
/// reader line: records 01–18, every one.
const RECORDS_BEFORE_THE_READER_FIELD: usize = 18;

/// Whether `byte` can continue a session ID, so that a match inside a longer
/// token is not read as one.
fn continues_an_id(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_'
}

/// The end of a UUID `8-4-4-4-12` starting at `start`, if one does.
fn uuid_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut at = start;

    for (group, length) in [8, 4, 4, 4, 12].into_iter().enumerate() {
        if group > 0 {
            if bytes.get(at) != Some(&b'-') {
                return None;
            }
            at += 1;
        }
        for _ in 0..length {
            if !bytes.get(at).is_some_and(u8::is_ascii_hexdigit) {
                return None;
            }
            at += 1;
        }
    }

    Some(at)
}

/// Every session ID `text` carries, **in the one form both sides are compared
/// in** ([#549](https://github.com/sujanto-gaws/kelir/issues/549)).
///
/// `check-commit-messages.sh` accepts two kinds of session, and so does this:
///
/// - **A local session's UUID**, `CLAUDE_CODE_SESSION_ID`, lower-cased, since
///   a UUID's hex digits are the same number in either case.
/// - **A claude.ai session**, `https://claude.ai/code/session_…`, read as its
///   `session_…` token, so a record naming the URL, the bare token or the
///   token in a link is the same reader. Its base-62 characters are compared
///   as written, because they are case-sensitive.
///
/// A match must stand alone: a UUID inside a longer hex run, or a `session_`
/// inside `CLAUDE_CODE_session_…`, is not one. **The nil UUID is not a
/// session**: `check-commit-messages.sh` refuses it as a placeholder, and it
/// cannot name a reader. Nor is a `session_` token shorter than sixteen
/// characters, which claude.ai's are not.
fn session_ids(text: &str) -> BTreeSet<String> {
    let bytes = text.as_bytes();
    let mut found = BTreeSet::new();

    for start in 0..bytes.len() {
        if start > 0 && continues_an_id(bytes[start - 1]) {
            continue;
        }
        let Some(end) = uuid_end(bytes, start) else {
            continue;
        };
        if bytes.get(end).is_some_and(|&byte| continues_an_id(byte)) {
            continue;
        }
        let uuid = text[start..end].to_ascii_lowercase();
        if uuid.bytes().any(|byte| byte != b'0' && byte != b'-') {
            found.insert(uuid);
        }
    }

    for (at, prefix) in text.match_indices("session_") {
        if at > 0 && continues_an_id(bytes[at - 1]) {
            continue;
        }
        let tail = &text[at + prefix.len()..];
        let length = tail.bytes().take_while(u8::is_ascii_alphanumeric).count();
        if length >= 16 && tail.as_bytes().get(length) != Some(&b'_') {
            found.insert(text[at..at + prefix.len() + length].to_owned());
        }
    }

    found
}

/// The text after a reader label, if `line` opens with one.
///
/// **Tolerant, in the directions rules 2 and 10 were taught to be.** The
/// label is `Reader session`, in any case, with the colon inside or outside
/// the bold (`**Reader session:**`, `**Reader Session**:`), under any bold or
/// emphasis marker or none, joined by a space or a hyphen, and `Reader
/// sessions` too. It may open the line after indentation, a blockquote's `>`,
/// a table's `|` and any CommonMark list marker ([`after_list_marker`]),
/// repeated. **A line this does not read can only cost a record**: from
/// record 19 on, a record whose every reader line is unread names no reader,
/// and rule 13 refuses it.
///
/// A label mentioned inside a sentence is not one — record 19's own §1 says
/// *the `**Reader session:**` header line above* mid-line, and that line is
/// not a reader line.
fn after_reader_label(line: &str) -> Option<&str> {
    let mut rest = line.trim_start();
    loop {
        let before = rest.len();
        rest = rest.trim_start_matches(['>', '|']).trim_start();
        if let Some(after) = after_list_marker(rest) {
            rest = after.trim_start();
        }
        if rest.len() == before {
            break;
        }
    }

    let rest = rest.trim_start_matches(['*', '_']);
    if !rest.get(..6)?.eq_ignore_ascii_case("reader") {
        return None;
    }
    let rest = rest[6..].strip_prefix([' ', '-'])?;
    if !rest.get(..7)?.eq_ignore_ascii_case("session") {
        return None;
    }
    let rest = &rest[7..];
    let rest = rest.strip_prefix(['s', 'S']).unwrap_or(rest);
    let rest = rest.trim_start_matches(['*', '_']).trim_start();

    Some(rest.strip_prefix(':')?.trim_start_matches(['*', '_']))
}

/// Every reader a verification record names, or why it names none.
///
/// **Every reader line counts, not the first**: a record read twice — record
/// 15's §7 re-read came from a second session — names two readers, and a
/// release citing it is independent of neither's work only if neither wrote
/// any of it. So a second line cannot hide behind a first. A line naming no
/// session is refused rather than skipped, since `<your id>` or a truncated
/// `8b90e70f-…` would otherwise read as a reader nobody can match.
fn record_readers(body: &str) -> Result<BTreeSet<String>, String> {
    let mut readers = BTreeSet::new();
    let mut lines = 0;

    for line in body.lines() {
        let Some(value) = after_reader_label(line) else {
            continue;
        };
        lines += 1;

        let named = session_ids(value);
        if named.is_empty() {
            return Err(format!(
                "its reader line names no session ID: {:?}",
                line.trim()
            ));
        }
        readers.extend(named);
    }

    if lines == 0 {
        return Err("it has no `**Reader session:**` line".to_owned());
    }

    Ok(readers)
}

/// Rule 13's judgement of one verification record: `None` when it names its
/// reader or is exempt, and otherwise why not.
///
/// A record numbered below [`FIRST_READER_SESSION_RECORD`] is exempt, and so
/// is a file with no number, which rule 7 could not cite as a numbered record.
fn unnamed_reader(record: &str, body: &str) -> Option<String> {
    let number = record_number(record)?;
    if number < FIRST_READER_SESSION_RECORD {
        return None;
    }

    record_readers(body).err()
}

/// Every session a commit message's `Claude-Session:` lines name.
///
/// **Message bodies, not git's trailer block**: a squash merge puts each
/// commit's `Claude-Session:` line in a paragraph above the closing
/// `Co-authored-by`, where `git interpret-trailers` finds none of them (record
/// 16 §7). The key is read in any case and after any indentation, and the
/// value by [`session_ids`], so a URL and its `session_…` token are one
/// session.
fn trailer_sessions(message: &str) -> BTreeSet<String> {
    const KEY: &str = "claude-session";

    message
        .lines()
        .filter_map(|line| {
            let line = line.trim_start();
            if !line.get(..KEY.len())?.eq_ignore_ascii_case(KEY) {
                return None;
            }
            let value = line[KEY.len()..].trim_start().strip_prefix(':')?;
            Some(session_ids(value))
        })
        .flatten()
        .collect()
}

/// One commit in a release's range, as rule 14 reads it.
struct RangeCommit {
    /// The short hash and subject, which a refusal names.
    commit: String,
    /// The sessions its `Claude-Session:` lines name.
    sessions: BTreeSet<String>,
    /// Every path it changes, a rename's two paths included.
    paths: Vec<String>,
}

/// Whether a commit is construction: **anything but the record of a reading.**
///
/// [Sprint plan](../../projects/planning/01.%20Sprint%20Plan.md) §2's
/// criterion is *a session appearing in no **construction** commit trailer*.
/// A reader started as a top-level session commits its own record, with its
/// own `Claude-Session:` line — record 19's reader is in `13e1e76`, the commit
/// that adds record 19 and nothing else. **A commit whose every path is inside
/// `projects/verifications/` is that act, and is not construction**; one that
/// also touches any other path is. A commit changing no path, such as a
/// merge, is construction, so the exemption cannot be reached by changing
/// nothing.
fn is_construction(paths: &[String]) -> bool {
    let folder = format!("{VERIFICATIONS}/");

    paths.is_empty() || paths.iter().any(|path| !path.starts_with(&folder))
}

/// Every commit in `from..to` — or all of `to`'s history when `from` is
/// `None` — with its sessions and paths, from two NUL-separated `git log`s:
/// one for the messages and one for the paths.
///
/// **NUL, because nothing else is safe to split a message on.** This split on
/// `\x1e` and `\x1d` until the row's gate put a `\x1d` above a commit's
/// `Claude-Session:` line: everything after it was read as paths, and the
/// reader's session was never seen. Git refuses a NUL in a commit message, so
/// with `-z` a NUL can only be a separator.
fn range_commits(from: Option<&str>, to: &str) -> Vec<RangeCommit> {
    let range = from.map_or_else(|| to.to_owned(), |from| format!("{from}..{to}"));
    let messages = git(&["log", "-z", "--format=%H%x00%h %s%n%B", &range]);
    let paths = git(&[
        "-c",
        "core.quotepath=off",
        "log",
        "-z",
        "--no-renames",
        "--name-only",
        "--format=%H",
        &range,
    ]);

    parsed_range_log(&messages, &paths)
}

/// [`range_commits`]' reading of its two logs, apart from git.
///
/// `messages` is `git log -z --format=%H%x00%h %s%n%B`: full hash, NUL,
/// message, NUL, and so on. `paths` is `git log -z --name-only --format=%H`
/// over the same range, in the same order: each full hash, then that commit's
/// paths, every one NUL-terminated. **A token is a commit's header only when
/// it is the next hash the message log listed**, so a path is never read as a
/// header, and a commit that changes nothing — a merge — keeps no paths.
fn parsed_range_log(messages: &str, paths: &str) -> Vec<RangeCommit> {
    let mut hashes = Vec::new();
    let mut commits = Vec::new();
    let mut fields = messages.split('\0');

    while let (Some(hash), Some(body)) = (fields.next(), fields.next()) {
        let hash = hash.trim();
        if hash.is_empty() {
            break;
        }
        let (commit, message) = body.split_once('\n').unwrap_or((body, ""));

        hashes.push(hash.to_owned());
        commits.push(RangeCommit {
            commit: commit.trim().to_owned(),
            sessions: trailer_sessions(message),
            paths: Vec::new(),
        });
    }

    let mut current: Option<usize> = None;
    for token in paths.split('\0') {
        let token = token.trim_start_matches('\n');
        if token.is_empty() {
            continue;
        }

        let next = current.map_or(0, |at| at + 1);
        if hashes.get(next).is_some_and(|hash| hash == token) {
            current = Some(next);
        } else if let Some(at) = current {
            commits[at].paths.push(token.to_owned());
        }
    }

    commits
}

/// Rule 14's judgement of one cited record's readers against a range: every
/// construction commit whose `Claude-Session:` lines name one of them.
fn written_by_a_reader(readers: &BTreeSet<String>, commits: &[RangeCommit]) -> Vec<String> {
    commits
        .iter()
        .filter(|commit| is_construction(&commit.paths))
        .filter_map(|commit| {
            let shared: Vec<_> = commit.sessions.intersection(readers).cloned().collect();

            (!shared.is_empty()).then(|| format!("{} ({})", commit.commit, shared.join(", ")))
        })
        .collect()
}

/// Every release tag `vX.Y.Z`, whatever its version: the ranges start at tags
/// below [`FIRST_TAG_GOVERNED_RELEASE`] too.
fn release_tags() -> Vec<(String, (u32, u32, u32))> {
    tags()
        .into_iter()
        .filter_map(|name| Some((tag_version(&name)?, name)))
        .map(|(version, name)| (name, version))
        .collect()
}

/// A release's range, as `(from, to)`: **from the highest release tag below
/// its version, to its own tag** — or to `HEAD` while it has none.
///
/// The tagged half is `previous tag..tag`. **The untagged half is what makes
/// this redden before the tag**, as [#484](https://github.com/sujanto-gaws/kelir/issues/484)
/// made rules 11 and 12 do: a `Draft` record for the next release citing a
/// record whose reader wrote something since the last tag is red on the pull
/// request that cites it, not on the tag push. `from` is `None` below the
/// first tag, and then the range is all of `to`'s history.
fn release_range(
    version: (u32, u32, u32),
    tags: &[(String, (u32, u32, u32))],
) -> (Option<String>, String) {
    let from = tags
        .iter()
        .filter(|(_, at)| *at < version)
        .max_by_key(|(_, at)| *at)
        .map(|(name, _)| name.clone());
    let to = tags
        .iter()
        .find(|(_, at)| *at == version)
        .map_or_else(|| "HEAD".to_owned(), |(name, _)| name.clone());

    (from, to)
}

/// Rule 14's judgement over release records, apart from the disk — so a
/// synthetic record naming a range author is sent to it as text, against the
/// real trailers.
///
/// `records` are the release records, `tags` the release tags, `at_tag` a
/// release record's body at a tag, `verification` a cited record's body — at
/// a tag, or on disk at `HEAD` for `None` — and `commits_in` a range's
/// commits. Every release from [`FIRST_GOVERNED_RELEASE`] on is read, whatever
/// its status.
///
/// # A tagged release is read as it stood at its tag
///
/// **As rules 11 and 12 are, since the row's gate.** Its citations are read
/// at `HEAD` and at the tag, and each cited record's readers are read from
/// the tag's tree **and** from `HEAD`, the union of the two: reading `HEAD`
/// alone let a reader line edited after the tag, or a record deleted after
/// it, turn a release that was red at its tag green. **A record the release
/// cited at its tag and the tag's tree does not hold is refused**, not
/// skipped. One cited only at `HEAD`, a reading added after the tag, is read
/// from `HEAD`. A record on no tree is rule 6's, and one naming no reader is
/// rule 13's or exempt.
fn readers_who_built(
    records: &[((u32, u32, u32), String, String)],
    tags: &[(String, (u32, u32, u32))],
    at_tag: impl Fn(&str, &str) -> Option<String>,
    verification: impl Fn(Option<&str>, &str) -> Option<String>,
    commits_in: impl Fn(Option<&str>, &str) -> Vec<RangeCommit>,
) -> Vec<String> {
    let mut refused = Vec::new();

    for (version, name, body) in records {
        if *version < FIRST_GOVERNED_RELEASE {
            continue;
        }

        let (from, to) = release_range(*version, tags);
        let tag = (to != "HEAD").then_some(to.as_str());
        let mut cited = citations(body);
        let mut cited_at_tag = BTreeSet::new();
        if let Some(body) = tag.and_then(|tag| at_tag(tag, name)) {
            let there = citations(&body);
            cited_at_tag = cited_records(&there);
            cited.extend(there);
        }

        let range = from
            .as_ref()
            .map_or_else(|| to.clone(), |from| format!("{from}..{to}"));
        let mut commits = None;
        for record in cited_records(&cited) {
            let as_tagged = tag.and_then(|tag| verification(Some(tag), &record));
            if as_tagged.is_none() && cited_at_tag.contains(&record) {
                refused.push(format!(
                    "{name} cites {record} at {to}, and {to}'s tree does not hold it, so its \
                     reader cannot be read as it stood at the tag"
                ));
                continue;
            }

            let readers: BTreeSet<String> = [as_tagged, verification(None, &record)]
                .into_iter()
                .flatten()
                .filter_map(|text| record_readers(&text).ok())
                .flatten()
                .collect();
            if readers.is_empty() {
                continue;
            }

            let commits = commits.get_or_insert_with(|| commits_in(from.as_deref(), &to));
            for commit in written_by_a_reader(&readers, commits) {
                refused.push(format!(
                    "{name} cites {record}, whose reader wrote {commit} in {range}"
                ));
            }
        }
    }

    refused
}

/// Rule 13. **A verification record from record 19 on names its reader** in a
/// `**Reader session:**` line carrying a session ID.
///
/// Rule 14 can only check a reader the record names. Without this, a record
/// that left the line out — or wrote `<your id>` in it — would be exempt from
/// rule 14 by saying nothing, which is door B's shape: **a record the walk
/// cannot read must not be a record the walk ignores.** Every record on disk
/// is read, cited or not, so the line is missing on the pull request that adds
/// the record, while its reader still has the session to print.
#[test]
fn a_verification_record_from_record_19_on_names_its_reader() {
    let directory = repository_root().join(VERIFICATIONS);
    let unnamed: Vec<_> = verification_files()
        .into_iter()
        .filter_map(|record| {
            let body = fs::read_to_string(directory.join(&record))
                .expect("a verification record is readable");
            unnamed_reader(&record, &body).map(|why| format!("{record} — {why}"))
        })
        .collect();

    assert!(
        unnamed.is_empty(),
        "a verification record from record {FIRST_READER_SESSION_RECORD:02} on names no reader \
         (#549):\n  {}\n\n\
         Its header carries `**Reader session:** <id>` under the status line, where <id> is \
         the reader's $CLAUDE_CODE_SESSION_ID or https://claude.ai/code/session_… — the value \
         the reader's own §1 prints before it reads anything (sprint plan §2 (b)). Rule 14 \
         checks that session against the Claude-Session lines of the release's range, and \
         cannot check a reader the record does not name.",
        unnamed.join("\n  ")
    );
}

/// The records before the field are named rather than silently skipped.
///
/// **Eighteen, and the count is exact**, as
/// `the_pre_rule_releases_are_named_rather_than_silently_skipped` is for
/// releases: every record from [`FIRST_READER_SESSION_RECORD`] on is held by
/// rule 13, so the exempt set cannot grow, and if it *shrinks* somebody has
/// added a reader line to a settled record — which rule 14 would then read,
/// and which should be argued here rather than done in passing.
#[test]
fn the_records_before_the_reader_field_are_named_rather_than_silently_skipped() {
    let directory = repository_root().join(VERIFICATIONS);
    let exempt: Vec<_> = verification_files()
        .into_iter()
        .filter(|record| record_number(record).is_some_and(|n| n < FIRST_READER_SESSION_RECORD))
        .filter(|record| {
            let body = fs::read_to_string(directory.join(record))
                .expect("a verification record is readable");
            record_readers(&body).is_err()
        })
        .collect();

    assert_eq!(
        exempt.len(),
        RECORDS_BEFORE_THE_READER_FIELD,
        "the records below record {FIRST_READER_SESSION_RECORD:02} with no reader line are \
         expected to be records 01–18, and the walk found:\n  {}",
        exempt.join("\n  ")
    );
}

/// Rule 14. **No reader of a record a release cites wrote any of the release's
/// construction** — no session a cited record names appears in a
/// `Claude-Session:` line of a construction commit in the release's range.
///
/// This is [sprint plan](../../projects/planning/01.%20Sprint%20Plan.md) §2's
/// criterion, *the reader is any session appearing in no construction commit
/// trailer*, which [#448](https://github.com/sujanto-gaws/kelir/issues/448)
/// found asserted by each record's §1 and verified by nobody. [Record 15](../../projects/verifications/15.%20Sprint%2016%20Independent%20Pass.md)
/// is the case: its reader was in the trailers of `aa3af07`, `64c2e89`,
/// `1cd3f99` and `191662e`, the release run it read, and every rule here was
/// green on it.
///
/// **Every release record from [`FIRST_GOVERNED_RELEASE`] on, whatever its
/// status**, so a `Draft` citing the wrong reader is red before its tag. A
/// tagged release's citations are read at `HEAD` and at its tag, so a citation
/// dropped after the tag is still read. **A record without a reader line is
/// skipped here**: below record 19 it is exempt, and from record 19 on rule 13
/// refuses it. A citation that does not resolve is rule 6's.
#[test]
fn no_reader_of_a_cited_record_wrote_the_release_s_construction() {
    let on_disk = verification_files();
    let directory = repository_root().join(VERIFICATIONS);

    let refused = readers_who_built(
        &release_records(),
        &release_tags(),
        |tag, name| record_body_at_tag(tag, &format!("{RELEASES}/{name}")).ok(),
        |tag, record| match tag {
            Some(tag) => record_body_at_tag(tag, &format!("{VERIFICATIONS}/{record}")).ok(),
            None => on_disk.contains(record).then(|| {
                fs::read_to_string(directory.join(record))
                    .expect("a verification record is readable")
            }),
        },
        range_commits,
    );

    assert!(
        refused.is_empty(),
        "a release cites a verification record whose reader wrote construction in the \
         release's range (sprint plan §2, #448, #549):\n  {}\n\n\
         §2 counts a reader as independent when their session appears in no construction \
         commit's Claude-Session line in the range. This one does, so the reading is not \
         independent of that commit. Have a session that wrote none of the range read it — \
         started by the product owner as a top-level session, never dispatched — and cite \
         that record. A commit that changes only projects/verifications/ is the reading's \
         own record, and does not count.",
        refused.join("\n  ")
    );
}

/// Record 19's reader line, verbatim.
const RECORD_19_READER: &str = "**Reader session:** bde5e89b-0b43-4bf5-b13e-2f29c17bff12";

/// Record 19's reader.
const RECORD_19_SESSION: &str = "bde5e89b-0b43-4bf5-b13e-2f29c17bff12";

/// The session in the `Claude-Session:` lines of `aa3af07`, `64c2e89`,
/// `1cd3f99` and `191662e`: Sprint 16's item 6 and the `v0.7.0` release run,
/// and record 15's reader (record 15 finding 4).
const RECORD_15_SESSION: &str = "https://claude.ai/code/session_013um2b1gm62DsTSh4zmv3F9";

/// [`RECORD_15_SESSION`] as [`session_ids`] reads it.
const RECORD_15_TOKEN: &str = "session_013um2b1gm62DsTSh4zmv3F9";

/// A session in no commit on any branch: a fresh UUID, for the controls.
const NOBODY_S_SESSION: &str = "5d0c4b43-7a1e-4f0b-9c55-3f2d6a8e1b90";

/// A verification record's header, naming `reader_line` under its status.
fn verification_record(reader_line: &str) -> String {
    format!(
        "# Sprint 99 Independent Pass — 2099-01-01\n\
         \n\
         **Status:** Final · **Last updated:** 2099-01-01\n\
         \n\
         {reader_line}\n\
         \n\
         **Subject:** a range.\n"
    )
}

/// **The reader line is read under every spelling and list marker the earlier
/// rules were taught**, and a mention in a sentence is not one.
#[test]
fn a_reader_line_is_read_under_any_spelling_or_marker() {
    let record_19 = Ok(BTreeSet::from([RECORD_19_SESSION.to_owned()]));

    for line in [
        RECORD_19_READER.to_owned(),
        format!("**Reader Session:** {RECORD_19_SESSION}"),
        format!("**READER SESSION:** {RECORD_19_SESSION}"),
        format!("**Reader session**: {RECORD_19_SESSION}"),
        format!("**Reader sessions:** {RECORD_19_SESSION}"),
        format!("**Reader-session:** {RECORD_19_SESSION}"),
        format!("__Reader session:__ {RECORD_19_SESSION}"),
        format!("*Reader session:* {RECORD_19_SESSION}"),
        format!("Reader session: {RECORD_19_SESSION}"),
        format!("**Reader session:** `{RECORD_19_SESSION}`"),
        format!(
            "**Reader session:** {}",
            RECORD_19_SESSION.to_ascii_uppercase()
        ),
        format!("- **Reader session:** {RECORD_19_SESSION}"),
        format!("* **Reader session:** {RECORD_19_SESSION}"),
        format!("+ **Reader session:** {RECORD_19_SESSION}"),
        format!("1. **Reader session:** {RECORD_19_SESSION}"),
        format!("2) **Reader session:** {RECORD_19_SESSION}"),
        format!("-\t**Reader session:** {RECORD_19_SESSION}"),
        format!("  - **Reader session:** {RECORD_19_SESSION}"),
        format!("> **Reader session:** {RECORD_19_SESSION}"),
        format!("> - **Reader session:** {RECORD_19_SESSION}"),
        format!("| **Reader session:** | {RECORD_19_SESSION} |"),
        format!("{RECORD_19_READER}\r"),
    ] {
        assert_eq!(
            record_readers(&verification_record(&line)),
            record_19,
            "{line:?}"
        );
    }

    for line in [
        format!("**Reader session:** {RECORD_15_SESSION}"),
        format!("**Reader session:** [the session]({RECORD_15_SESSION})"),
        format!("**Reader session:** {RECORD_15_TOKEN}"),
    ] {
        assert_eq!(
            record_readers(&verification_record(&line)),
            Ok(BTreeSet::from([RECORD_15_TOKEN.to_owned()])),
            "a claude.ai session is its `session_…` token, however it is written: {line:?}"
        );
    }

    for mention in [
        "3. Plan 17 asks for the **`**Reader session:**` header line** above.",
        "The **Reader session:** line is in the header.",
        "**Readers session:** is not the label",
        "**Reader:** bde5e89b-0b43-4bf5-b13e-2f29c17bff12",
        "**Session:** bde5e89b-0b43-4bf5-b13e-2f29c17bff12",
    ] {
        assert_eq!(after_reader_label(mention), None, "{mention:?}");
    }
}

/// **Every reader line is read**, so a second reader cannot hide behind a
/// first, and a line naming no session is refused.
#[test]
fn every_reader_line_is_read_and_each_names_a_session() {
    let two = format!(
        "{}\n- **Reader Session**: {RECORD_15_SESSION}\n",
        verification_record(&format!("**Reader session:** {NOBODY_S_SESSION}"))
    );
    assert_eq!(
        record_readers(&two),
        Ok(BTreeSet::from([
            NOBODY_S_SESSION.to_owned(),
            RECORD_15_TOKEN.to_owned(),
        ])),
        "both readers, the second under another marker and spelling"
    );

    for line in [
        "**Reader session:** <your id>",
        "**Reader session:**",
        "**Reader session:** 8b90e70f-…",
        "**Reader session:** 8b90e70f-f340-42e3-9945-b04e6f3336c",
        "**Reader session:** 00000000-0000-0000-0000-000000000000",
        "**Reader session:** 8b90e70f-f340-42e3-9945-b04e6f3336c4a",
        "**Reader session:** session_0123",
        "**Reader session:** CLAUDE_CODE_session_013um2b1gm62DsTSh4zmv3F9",
    ] {
        assert!(
            record_readers(&verification_record(line)).is_err(),
            "{line:?} names no session"
        );
    }

    let good_then_empty = format!(
        "{}\n**Reader session:** <your id>\n",
        verification_record(RECORD_19_READER)
    );
    assert!(
        record_readers(&good_then_empty).is_err(),
        "an empty second line is refused, though the first names a session"
    );
}

/// **Rule 13 holds record 19 on, and exempts what came before**, by number.
#[test]
fn rule_13_judges_a_record_by_its_number() {
    let silent = verification_record("**Subject:** no reader line at all.");

    for record in [
        "19. Sprint 20 Independent Pass.md",
        "20. A Probe Pass.md",
        "99. Sprint 99 Independent Pass.md",
    ] {
        assert!(
            unnamed_reader(record, &silent).is_some(),
            "{record} names no reader"
        );
        assert!(
            unnamed_reader(
                record,
                &verification_record("**Reader session:** <your id>")
            )
            .is_some(),
            "{record} names a placeholder"
        );
        assert_eq!(
            unnamed_reader(record, &verification_record(RECORD_19_READER)),
            None,
            "{record}, the control: a reader named"
        );
    }

    for record in [
        "18. Sprint 19 Post-Tag Reading.md",
        "15. Sprint 16 Independent Pass.md",
    ] {
        assert_eq!(
            unnamed_reader(record, &silent),
            None,
            "{record} predates the field"
        );
    }

    let on_disk = fs::read_to_string(
        repository_root()
            .join(VERIFICATIONS)
            .join("19. Sprint 20 Independent Pass.md"),
    )
    .expect("record 19 is on disk");
    assert_eq!(
        record_readers(&on_disk),
        Ok(BTreeSet::from([RECORD_19_SESSION.to_owned()])),
        "record 19's own header names exactly its reader, and its §1's mid-sentence mention \
         of the label is not read as a second line"
    );
}

/// **A `Claude-Session:` line is read as the session it names**, in either
/// form, and nothing else in a message is.
#[test]
fn a_session_line_is_read_as_its_session() {
    let message = format!(
        "feat(x): a change\n\
         \n\
         * feat(x): the first commit\n\
         \n\
         Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>\n\
         Claude-Session: {RECORD_19_SESSION}\n\
         \n\
         claude-session: {RECORD_15_SESSION}\n  \
         Claude-Session:   8B90E70F-F340-42E3-9945-B04E6F3336C4\r\n\
         The Claude-Session: {NOBODY_S_SESSION} of another commit, quoted mid-line.\n\
         Co-authored-by: Claude Opus 5.5 <noreply@anthropic.com>\n"
    );

    assert_eq!(
        trailer_sessions(&message),
        BTreeSet::from([
            RECORD_19_SESSION.to_owned(),
            "8b90e70f-f340-42e3-9945-b04e6f3336c4".to_owned(),
            RECORD_15_TOKEN.to_owned(),
        ]),
        "the three session lines, in any case, indented or not; the quoted one is prose"
    );
}

/// **A commit that changes only verification records is the reading's own
/// record**, and every other commit is construction.
#[test]
fn only_a_commit_confined_to_verification_records_is_not_construction() {
    let paths = |names: &[&str]| {
        names
            .iter()
            .map(|&name| name.to_owned())
            .collect::<Vec<_>>()
    };

    assert!(!is_construction(&paths(&[
        "projects/verifications/19. Sprint 20 Independent Pass.md"
    ])));
    assert!(!is_construction(&paths(&[
        "projects/verifications/19. Sprint 20 Independent Pass.md",
        "projects/verifications/20. A Second Reading.md",
    ])));

    for (names, how) in [
        (
            &[
                "projects/verifications/19. Sprint 20 Independent Pass.md",
                "kelir-backend/src/main.rs",
            ][..],
            "a record and a line of code",
        ),
        (
            &["projects/releases/09. Release v0.9.0.md"][..],
            "a release record",
        ),
        (
            &["projects/verificationsX/19.md"][..],
            "a folder that only starts with the name",
        ),
        (
            &["docs/projects/verifications/19.md"][..],
            "the name further down a path",
        ),
        (&[][..], "a commit changing no path, such as a merge"),
    ] {
        assert!(is_construction(&paths(names)), "{how}");
    }
}

/// **A release's range runs from the highest tag below it to its own tag**,
/// or to `HEAD` while it has none.
#[test]
fn a_release_range_runs_from_the_previous_tag_to_its_own() {
    let tags: Vec<_> = [
        ("v0.8.0", (0, 8, 0)),
        ("v0.1.0", (0, 1, 0)),
        ("v0.7.0", (0, 7, 0)),
        ("v0.6.0", (0, 6, 0)),
        ("v0.2.0", (0, 2, 0)),
    ]
    .into_iter()
    .map(|(name, version)| (name.to_owned(), version))
    .collect();
    let range = |version| release_range(version, &tags);

    assert_eq!(
        range((0, 7, 0)),
        (Some("v0.6.0".to_owned()), "v0.7.0".to_owned())
    );
    assert_eq!(
        range((0, 8, 0)),
        (Some("v0.7.0".to_owned()), "v0.8.0".to_owned())
    );
    assert_eq!(
        range((0, 9, 0)),
        (Some("v0.8.0".to_owned()), "HEAD".to_owned()),
        "the next release, before its tag"
    );
    assert_eq!(
        range((0, 7, 1)),
        (Some("v0.7.0".to_owned()), "HEAD".to_owned()),
        "a patch release never tagged runs to HEAD, which reaches past a later tag"
    );
    assert_eq!(
        range((0, 6, 0)),
        (Some("v0.2.0".to_owned()), "v0.6.0".to_owned()),
        "from the highest tag below, whatever tags are missing between"
    );
    assert_eq!(
        range((0, 1, 0)),
        (None, "v0.1.0".to_owned()),
        "the first tag"
    );
}

/// **Seen red against a synthetic record naming a range author**: record 15's
/// case, from the real trailers of `v0.6.0..v0.7.0`, with a record naming its
/// reader as record 19's field would.
#[test]
fn record_15_s_reader_is_found_in_the_trailers_of_v0_7_0_s_range() {
    let commits = range_commits(Some("v0.6.0"), "v0.7.0");

    for line in [
        format!("**Reader session:** {RECORD_15_SESSION}"),
        format!("- **Reader Session**: `{RECORD_15_TOKEN}`"),
    ] {
        let readers = record_readers(&verification_record(&line)).expect("a reader is named");
        let written = written_by_a_reader(&readers, &commits);

        for commit in ["aa3af07", "64c2e89", "1cd3f99", "191662e"] {
            assert!(
                written.iter().any(|found| found.starts_with(commit)),
                "{line:?}: record 15 finding 4 names {commit}, and the walk found only:\n  {}",
                written.join("\n  ")
            );
        }
    }

    let control = record_readers(&verification_record(&format!(
        "**Reader session:** {NOBODY_S_SESSION}"
    )))
    .expect("a reader is named");
    assert_eq!(
        written_by_a_reader(&control, &commits),
        Vec::<String>::new(),
        "the control: a session in no commit wrote none of the range"
    );
}

/// **Record 19's reader committed its record and nothing else**: it is in
/// `13e1e76`'s `Claude-Session:` line, which changes only record 19, so rule
/// 14 counts it in no construction. Bounded at `13e1e76` so a later commit
/// cannot change the answer.
#[test]
fn record_19_s_reader_recorded_its_reading_and_built_nothing() {
    let readers = BTreeSet::from([RECORD_19_SESSION.to_owned()]);
    let commits = range_commits(Some("v0.8.0"), "13e1e76");

    let own = commits
        .iter()
        .find(|commit| commit.commit.starts_with("13e1e76"))
        .expect("13e1e76 is in v0.8.0..13e1e76");
    assert!(
        own.sessions.contains(RECORD_19_SESSION),
        "13e1e76 carries record 19's reader, so the walk reads the line"
    );
    assert!(
        !is_construction(&own.paths),
        "13e1e76 changes only record 19: {:?}",
        own.paths
    );

    assert_eq!(
        written_by_a_reader(&readers, &commits),
        Vec::<String>::new(),
        "record 19's reader wrote no construction up to its record"
    );
    assert_eq!(
        written_by_a_reader(&readers, &range_commits(Some("5cce1a9"), "5791681")),
        Vec::<String>::new(),
        "nor in the range it read"
    );
}

/// A synthetic record 20, as a release cites it.
const PROBE_20_CITED: &str = "../verifications/20.%20A%20Probe%20Pass.md";

/// A synthetic record 20, as it would be named on disk.
const PROBE_20: &str = "20. A Probe Pass.md";

/// Construction plan 17's author: in the `Claude-Session:` lines of `ab51a03`,
/// `2748312` and `970ee0c` (#560–#562), among others after `v0.8.0`.
const RANGE_AUTHOR: &str = "8b90e70f-f340-42e3-9945-b04e6f3336c4";

/// Rule 14 over `records`, against the real trailers and the real tags below
/// `below`, with record 20 naming `reader_line` and record 19 read from disk.
///
/// **Only the tags below `below`**, so that a tag pushed after this was
/// written cannot change the answer: the row's gate found that a `v0.9.0` tag
/// turned a synthetic `Draft` `v0.9.0`'s range from `v0.8.0..HEAD` into
/// `v0.8.0..v0.9.0`, and the test red on the tag push itself.
fn judge_readers(
    records: &[((u32, u32, u32), String, String)],
    below: (u32, u32, u32),
    at_tag: impl Fn(&str, &str) -> Option<String>,
    reader_line: &str,
) -> Vec<String> {
    let record_19 = repository_root()
        .join(VERIFICATIONS)
        .join("19. Sprint 20 Independent Pass.md");
    let tags: Vec<_> = release_tags()
        .into_iter()
        .filter(|(_, version)| *version < below)
        .collect();

    readers_who_built(
        records,
        &tags,
        at_tag,
        |_, record| match record {
            PROBE_20 => Some(verification_record(reader_line)),
            "19. Sprint 20 Independent Pass.md" => fs::read_to_string(&record_19).ok(),
            _ => None,
        },
        range_commits,
    )
}

/// **Seen red against a synthetic record naming a range author, before the
/// tag**: a `Draft` `v0.9.0` citing a record whose reader wrote #560–#562 is
/// refused over `v0.8.0..HEAD`, under any spelling of the citation.
#[test]
fn rule_14_refuses_a_draft_citing_a_range_author_before_its_tag() {
    let draft = |cited: &str| {
        vec![(
            (0, 9, 0),
            "09. Release v0.9.0.md".to_owned(),
            record_at_its_tag("Draft", &[cited]),
        )]
    };
    let no_tag = |_: &str, _: &str| None;
    let author = format!("**Reader session:** {RANGE_AUTHOR}");

    for cited in [
        PROBE_20_CITED,
        "../verifications/./20.%20A%20Probe%20Pass.md",
        "../verifications/%32%30.%20A%20Probe%20Pass.md",
    ] {
        let refused = judge_readers(&draft(cited), (0, 9, 0), no_tag, &author);
        assert!(
            refused
                .iter()
                .any(|why| why.contains("wrote 970ee0c") && why.ends_with("in v0.8.0..HEAD")),
            "{cited}: the walk found only:\n  {}",
            refused.join("\n  ")
        );
    }

    assert_eq!(
        judge_readers(
            &draft(PROBE_20_CITED),
            (0, 9, 0),
            no_tag,
            &format!("**Reader session:** {NOBODY_S_SESSION}")
        ),
        Vec::<String>::new(),
        "the control: a reader who wrote nothing"
    );
    assert_eq!(
        judge_readers(
            &draft("../verifications/19.%20Sprint%2020%20Independent%20Pass.md"),
            (0, 9, 0),
            no_tag,
            &author
        ),
        Vec::<String>::new(),
        "record 19, whose reader's one commit is its own record"
    );
    assert_eq!(
        judge_readers(
            &[(
                (0, 2, 0),
                "02. Release v0.2.0.md".to_owned(),
                record_at_its_tag("Final", &[PROBE_20_CITED]),
            )],
            (0, 9, 0),
            no_tag,
            &author
        ),
        Vec::<String>::new(),
        "a release below the floor is not read"
    );
}

/// **A tagged release is read over `previous tag..tag`, and its citations at
/// the tag count** — record 15's case at `v0.7.0`, with the citation only in
/// the record as it stood at the tag.
#[test]
fn rule_14_reads_a_tagged_release_over_its_range_and_at_its_tag() {
    let records = vec![(
        (0, 7, 0),
        "07. Release v0.7.0.md".to_owned(),
        record_at_its_tag("Final", &[]),
    )];
    let at_tag = |tag: &str, name: &str| {
        (tag == "v0.7.0" && name == "07. Release v0.7.0.md")
            .then(|| record_at_its_tag("Draft", &[PROBE_20_CITED]))
    };

    let refused = judge_readers(
        &records,
        (0, 7, 1),
        at_tag,
        &format!("**Reader session:** {RECORD_15_SESSION}"),
    );
    for commit in ["aa3af07", "64c2e89", "1cd3f99", "191662e"] {
        assert!(
            refused
                .iter()
                .any(|why| why.contains(&format!("wrote {commit}"))
                    && why.ends_with("in v0.6.0..v0.7.0")),
            "{commit}: the walk found only:\n  {}",
            refused.join("\n  ")
        );
    }

    assert_eq!(
        judge_readers(
            &records,
            (0, 7, 1),
            |_: &str, _: &str| None,
            &format!("**Reader session:** {RECORD_15_SESSION}")
        ),
        Vec::<String>::new(),
        "the control: the same record at HEAD, citing nothing"
    );
}

/// A claude.ai session in no commit, for the cross-form probes.
const PROBE_TOKEN: &str = "session_01ProbeTokenAbCdEf99";

/// **A trailer and a reader line name the same session whichever form each
/// writes** — added at the row's gate. The parser tests above read each side
/// alone; this is the seam, the intersection rule 14 takes.
#[test]
fn a_session_line_matches_the_reader_whichever_form_each_side_writes() {
    let upper = NOBODY_S_SESSION.to_ascii_uppercase();
    let url = format!("https://claude.ai/code/{PROBE_TOKEN}");

    for (trailer, reader) in [
        (format!("Claude-Session: {url}"), PROBE_TOKEN.to_owned()),
        (format!("Claude-Session: {PROBE_TOKEN}"), url.clone()),
        (
            format!("Claude-Session: {url}"),
            format!("[the session]({url})"),
        ),
        (
            format!("Claude-Session: {upper}"),
            format!("{{{NOBODY_S_SESSION}}}"),
        ),
        (
            format!("Claude-Session: {{{NOBODY_S_SESSION}}}"),
            upper.clone(),
        ),
        (
            format!("Claude-session: {NOBODY_S_SESSION}"),
            NOBODY_S_SESSION.to_owned(),
        ),
        (
            format!("Claude-Session: {NOBODY_S_SESSION} \t "),
            NOBODY_S_SESSION.to_owned(),
        ),
        (
            format!("Claude-Session : {NOBODY_S_SESSION}"),
            NOBODY_S_SESSION.to_owned(),
        ),
    ] {
        let sessions = trailer_sessions(&format!("feat(x): a change\n\n{trailer}\n"));
        let readers = record_readers(&verification_record(&format!(
            "**Reader session:** {reader}"
        )))
        .expect("a reader is named");

        assert!(
            sessions.intersection(&readers).next().is_some(),
            "{trailer:?} and a reader line naming {reader:?} are one session: \
             {sessions:?} against {readers:?}"
        );
    }

    for (trailer, reader, why) in [
        (
            format!("Claude-Session: {}", PROBE_TOKEN.to_ascii_lowercase()),
            PROBE_TOKEN,
            "a claude.ai token is case-sensitive",
        ),
        (
            format!("Claude-Session: {}", NOBODY_S_SESSION.replace('-', "")),
            NOBODY_S_SESSION,
            "a UUID without its hyphens is not read, and check-commit-messages.sh refuses it",
        ),
        (
            format!("Claude-Session-Id: {NOBODY_S_SESSION}"),
            NOBODY_S_SESSION,
            "another key is not the session line",
        ),
        (
            format!("- Claude-Session: {NOBODY_S_SESSION}"),
            NOBODY_S_SESSION,
            "a bulleted line is prose; GitHub's squash writes the key at column 0",
        ),
    ] {
        let sessions = trailer_sessions(&format!("feat(x): a change\n\n{trailer}\n"));
        let readers = record_readers(&verification_record(&format!(
            "**Reader session:** {reader}"
        )))
        .expect("a reader is named");

        assert!(
            sessions.intersection(&readers).next().is_none(),
            "{why}: {trailer:?} against {readers:?}"
        );
    }
}

/// **A real squash with two sessions carries both to rule 14**, and a reader
/// named by the second is found — added at the row's gate. `886ab70` (#582)
/// squashes nine commits: the first signed `04a94975-…`, the other eight
/// `b26c0822-…`, each in its own paragraph at column 0.
#[test]
fn a_squash_s_every_session_line_is_read_from_the_log() {
    const FIRST: &str = "04a94975-60a6-4fff-9edd-984b449047a2";
    const REST: &str = "b26c0822-59df-469e-a413-ddb461af0127";

    let commits = range_commits(Some("886ab70~1"), "886ab70");
    let [squash] = commits.as_slice() else {
        panic!(
            "886ab70~1..886ab70 is one commit, and the walk read {}",
            commits.len()
        );
    };

    assert!(squash.commit.starts_with("886ab70"), "{}", squash.commit);
    assert_eq!(
        squash.sessions,
        BTreeSet::from([FIRST.to_owned(), REST.to_owned()]),
        "both sessions of the squash, the second one's eight lines read as one"
    );
    assert!(
        is_construction(&squash.paths),
        "886ab70 changes a test file: {:?}",
        squash.paths
    );

    for reader in [FIRST, REST] {
        let readers = BTreeSet::from([reader.to_owned()]);
        assert_eq!(
            written_by_a_reader(&readers, &commits).len(),
            1,
            "{reader} signed a paragraph of 886ab70"
        );
    }
}

/// **One record cited by two releases is read against each one's range** —
/// added at the row's gate. Its reader, clean when the first release was
/// tagged, built something after it: the first release stays green, and the
/// second, citing the same record beside its own, is refused on it alone.
#[test]
fn a_record_cited_by_two_releases_is_read_against_each_range() {
    const PROBE_21_CITED: &str = "../verifications/21.%20A%20Second%20Probe.md";
    const PROBE_21: &str = "21. A Second Probe.md";

    let tags = vec![
        ("v0.8.0".to_owned(), (0, 8, 0)),
        ("v0.9.0".to_owned(), (0, 9, 0)),
    ];
    let records = vec![
        (
            (0, 9, 0),
            "09. Release v0.9.0.md".to_owned(),
            record_at_its_tag("Final", &[PROBE_20_CITED]),
        ),
        (
            (0, 10, 0),
            "10. Release v0.10.0.md".to_owned(),
            record_at_its_tag("Draft", &[PROBE_20_CITED, PROBE_21_CITED]),
        ),
    ];
    let commits_in = |from: Option<&str>, to: &str| match (from, to) {
        (Some("v0.9.0"), "HEAD") => vec![RangeCommit {
            commit: "c0ffee0 feat(x): after the tag".to_owned(),
            sessions: BTreeSet::from([RECORD_19_SESSION.to_owned()]),
            paths: vec!["kelir-backend/src/main.rs".to_owned()],
        }],
        _ => Vec::new(),
    };
    let verification = |_: Option<&str>, record: &str| match record {
        PROBE_20 => Some(verification_record(RECORD_19_READER)),
        PROBE_21 => Some(verification_record(&format!(
            "**Reader session:** {NOBODY_S_SESSION}"
        ))),
        _ => None,
    };

    assert_eq!(
        readers_who_built(
            &records,
            &tags,
            |_: &str, _: &str| None,
            verification,
            commits_in
        ),
        vec![format!(
            "10. Release v0.10.0.md cites {PROBE_20}, whose reader wrote c0ffee0 feat(x): after \
             the tag ({RECORD_19_SESSION}) in v0.9.0..HEAD"
        )],
        "v0.9.0 is read over v0.8.0..v0.9.0 and stays green; v0.10.0 is refused on record 20, \
         not on record 21"
    );
}

/// A tagged `v0.9.0` whose record cites record 20 at its tag and at `HEAD`,
/// judged with record 20 as `at_the_tag` and `at_head` hold it, and one
/// construction commit by [`RANGE_AUTHOR`] in `v0.8.0..v0.9.0`.
fn judge_a_tagged_release(
    cited_at_the_tag: &[&str],
    at_the_tag: Option<String>,
    at_head: Option<String>,
) -> Vec<String> {
    let tags = vec![
        ("v0.8.0".to_owned(), (0, 8, 0)),
        ("v0.9.0".to_owned(), (0, 9, 0)),
    ];
    let records = vec![(
        (0, 9, 0),
        "09. Release v0.9.0.md".to_owned(),
        record_at_its_tag("Final", &[PROBE_20_CITED]),
    )];
    let at_tag = |tag: &str, _: &str| {
        (tag == "v0.9.0").then(|| record_at_its_tag("Draft", cited_at_the_tag))
    };
    let verification = |tag: Option<&str>, record: &str| {
        if record != PROBE_20 {
            return None;
        }
        match tag {
            Some("v0.9.0") => at_the_tag.clone(),
            Some(_) => None,
            None => at_head.clone(),
        }
    };
    let commits_in = |from: Option<&str>, to: &str| match (from, to) {
        (Some("v0.8.0"), "v0.9.0") => vec![RangeCommit {
            commit: "c0ffee1 feat(x): before the tag".to_owned(),
            sessions: BTreeSet::from([RANGE_AUTHOR.to_owned()]),
            paths: vec!["kelir-backend/src/main.rs".to_owned()],
        }],
        _ => Vec::new(),
    };

    readers_who_built(&records, &tags, at_tag, verification, commits_in)
}

/// **A tagged release is judged by its cited record as it stood at the tag**
/// — the row's gate's T-a and T-b. Editing the reader line after the tag, or
/// deleting the record, does not turn a release that was red at its tag green.
#[test]
fn rule_14_reads_a_tagged_release_s_record_as_it_stood_at_the_tag() {
    let author = || {
        Some(verification_record(&format!(
            "**Reader session:** {RANGE_AUTHOR}"
        )))
    };
    let nobody = || {
        Some(verification_record(&format!(
            "**Reader session:** {NOBODY_S_SESSION}"
        )))
    };

    let control = judge_a_tagged_release(&[PROBE_20_CITED], author(), author());
    assert!(
        control
            .iter()
            .any(|why| why.contains("wrote c0ffee1") && why.ends_with("in v0.8.0..v0.9.0")),
        "the control: the range author at the tag and at HEAD: {control:?}"
    );

    let edited = judge_a_tagged_release(&[PROBE_20_CITED], author(), nobody());
    assert!(
        edited.iter().any(|why| why.contains("wrote c0ffee1")),
        "T-a: the reader line edited to a clean session after the tag: {edited:?}"
    );

    let deleted = judge_a_tagged_release(&[PROBE_20_CITED], author(), None);
    assert!(
        deleted.iter().any(|why| why.contains("wrote c0ffee1")),
        "T-b: the record deleted after the tag: {deleted:?}"
    );

    let added_later = judge_a_tagged_release(&[PROBE_20_CITED], nobody(), author());
    assert!(
        added_later.iter().any(|why| why.contains("wrote c0ffee1")),
        "a reader line added after the tag is read too — the union of both trees"
    );

    let missing = judge_a_tagged_release(&[PROBE_20_CITED], None, author());
    assert!(
        missing
            .iter()
            .any(|why| why.contains("v0.9.0's tree does not hold it")),
        "a record cited at the tag that the tag's tree does not hold is refused, not \
         skipped: {missing:?}"
    );

    assert_eq!(
        judge_a_tagged_release(&[], None, nobody()),
        Vec::<String>::new(),
        "the control: a reading cited only after the tag, missing from the tag's tree, is \
         read from HEAD, and its reader wrote nothing"
    );
    assert!(
        !judge_a_tagged_release(&[], None, author()).is_empty(),
        "and a reading cited only after the tag whose reader built the range is refused"
    );
}

/// **The range log is split only on NUL** — the row's gate put a `\x1d` and a
/// `\x1e` above a commit's `Claude-Session:` line, and the old split read
/// everything after them as paths, losing the reader's session.
#[test]
fn a_separator_byte_in_a_message_does_not_hide_its_session() {
    let first = "1111111111111111111111111111111111111111";
    let second = "2222222222222222222222222222222222222222";
    let messages = format!(
        "{first}\u{0}1111111 feat(x): a message with separators\n\
         feat(x): a message with separators\n\
         \n\
         \u{1d} and \u{1e} and a line of its own:\n\
         \u{1d}\n\
         \n\
         Claude-Session: {RANGE_AUTHOR}\n\
         \u{0}{second}\u{0}2222222 docs(verification): a record\n\
         docs(verification): a record\n\
         \n\
         Claude-Session: {NOBODY_S_SESSION}\n"
    );
    let paths = format!(
        "{first}\u{0}\nkelir-backend/src/main.rs\u{0}projects/verifications/20. A Probe Pass.md\u{0}\
         {second}\u{0}\nprojects/verifications/20. A Probe Pass.md\u{0}"
    );

    let commits = parsed_range_log(&messages, &paths);
    let [one, two] = commits.as_slice() else {
        panic!("two commits, and the parser read {}", commits.len());
    };

    assert_eq!(one.commit, "1111111 feat(x): a message with separators");
    assert_eq!(
        one.sessions,
        BTreeSet::from([RANGE_AUTHOR.to_owned()]),
        "the session below the separators is read"
    );
    assert_eq!(
        one.paths,
        vec![
            "kelir-backend/src/main.rs".to_owned(),
            "projects/verifications/20. A Probe Pass.md".to_owned(),
        ]
    );
    assert!(is_construction(&one.paths));
    assert_eq!(two.sessions, BTreeSet::from([NOBODY_S_SESSION.to_owned()]));
    assert!(!is_construction(&two.paths), "{:?}", two.paths);

    let merge = parsed_range_log(
        &format!("{first}\u{0}1111111 merge\nmerge\n\u{0}{second}\u{0}2222222 x\nx\n"),
        &format!("{first}\u{0}{second}\u{0}\nsrc/x.rs\u{0}"),
    );
    assert!(
        merge[0].paths.is_empty() && merge[1].paths == ["src/x.rs"],
        "a commit changing no path keeps none, and the next hash starts the next commit: \
         {:?} {:?}",
        merge[0].paths,
        merge[1].paths
    );
}

// ---------------------------------------------------------------------------
// The Independent pass row (#568)
// ---------------------------------------------------------------------------

/// A `Final` `v0.8.0` whose *Independent pass* row carries `row` as its
/// evidence, with `after` under the Pre-flight table and a Ship section below.
/// The row's *Check* cell links the folder, as records 07 to 09 do.
fn record_with_pass_row(row: &str, after: &str) -> String {
    format!(
        "# Release v0.8.0 — 2099-01-01\n\
         \n\
         **Status:** Final · **Last updated:** 2099-01-01\n\
         \n\
         ## Pre-flight\n\
         \n\
         | Step | Check | Evidence |\n\
         |---|---|---|\n\
         | **Independent pass** | A record in [`projects/verifications/`](../verifications/) | {row} |\n\
         | Scope verified | Every committed FR ID traced | a report |\n\
         \n\
         {after}\n\
         \n\
         ## Ship\n\
         \n\
         | Step | Evidence |\n\
         |---|---|\n\
         | Tag pushed | `v0.8.0` |\n"
    )
}

/// The numbers of the records a body's *Independent pass* row points at, or
/// `None` when it has no row.
fn pass_row_numbers(body: &str) -> Option<Vec<u32>> {
    pass_row_citations(body).map(|cited| {
        cited_records(&cited)
            .iter()
            .filter_map(|record| record_number(record))
            .collect()
    })
}

/// **The row is the Pre-flight table's *Independent pass* row, and what it
/// cites is what it links to** ([#568](https://github.com/sujanto-gaws/kelir/issues/568)).
#[test]
fn the_independent_pass_row_is_read_from_the_pre_flight_section() {
    let r16 = RECORD_16_CITED;
    let r19 = RECORD_19_CITED;

    for (row, after, numbers, how) in [
        (
            format!("[Record 16]({r16}) · [Record 19]({r19})"),
            String::new(),
            vec![16, 19],
            "two links; the folder link in the Check cell is not a citation",
        ),
        (
            "[Record 16][r16]".to_owned(),
            format!("[r16]: {r16}"),
            vec![16],
            "a full reference",
        ),
        (
            "[r16][]".to_owned(),
            format!("[R16]:  {r16}"),
            vec![16],
            "a collapsed reference, its label in another case",
        ),
        (
            "[r16]".to_owned(),
            format!("[r16]:{r16}"),
            vec![16],
            "a shortcut reference, no space after the colon",
        ),
        (
            format!("[`#404` — a code span in the link text]({r16}#7-findings)"),
            String::new(),
            vec![16],
            "a code span in the text, and a fragment",
        ),
        (
            format!("![record 16]({r16})"),
            String::new(),
            vec![],
            "an image is not a link",
        ),
        (
            format!("[record 16](<{r16}>)"),
            String::new(),
            vec![],
            "an angle-bracket destination is not read by the row reader",
        ),
        (
            "[r16][]".to_owned(),
            format!("```\n[r16]: {r16}\n```"),
            vec![],
            "a definition in a fence defines nothing",
        ),
        (
            "[r16][]".to_owned(),
            format!("A paragraph's first line\n[r16]: {r16}"),
            vec![16],
            "a stated limit: a definition inside a paragraph is read",
        ),
        (
            "[Record 16] with no definition".to_owned(),
            String::new(),
            vec![],
            "brackets with no definition are text",
        ),
        (
            format!("[a]({r16} 'single') · [b]({r19} (parenthesised))"),
            String::new(),
            vec![16, 19],
            "a title in single quotes and in parentheses",
        ),
        (
            format!("[record 19]({r19} trailing)"),
            String::new(),
            vec![],
            "text after a destination that is no title: not a link",
        ),
        (
            "[r16][]".to_owned(),
            format!("[r16]: {r16}\n\n[r16]: {r19}"),
            vec![16],
            "the first definition of a label is the one used",
        ),
        (
            "[Record   16][]".to_owned(),
            format!("[record 16]: {r16}"),
            vec![16],
            "a label's whitespace runs are one space",
        ),
        (
            format!("[see [the note](https://example.com) here]({r19})"),
            String::new(),
            vec![],
            "a link inside link text: the outer brackets are text",
        ),
        (
            format!("\\` [record 16]({r16}) `"),
            String::new(),
            vec![16],
            "an escaped backtick opens no code span",
        ),
        (
            format!("[record 16]({r16}) <b>bold</b> and 1 < 2"),
            String::new(),
            vec![16],
            "a tag beside the link, and a `<` that opens none",
        ),
        (
            "[r16][]".to_owned(),
            format!("```\n[r16]: {r19}\n````\n\n[r16]: {r16}"),
            vec![16],
            "a longer fence closes the block",
        ),
        (
            "[r16][]".to_owned(),
            format!("```\n~~~\n[r16]: {r19}\n```\n\n[r16]: {r16}"),
            vec![16],
            "a fence of the other character does not",
        ),
        (
            "[r16][]".to_owned(),
            format!("~~struck~~ opens a line\n\n[r16]: {r16}"),
            vec![16],
            "two tildes are a strikethrough, not a fence",
        ),
        (
            "[r16][]".to_owned(),
            format!("<!--\n[r16]: {r19}\n-->\n\n[r16]: {r16}"),
            vec![16],
            "a definition in an HTML comment defines nothing",
        ),
        (
            format!("` a `` b ` [Record 16]({r16}) `"),
            String::new(),
            vec![16],
            "a code span is closed by a run of its own length, not by part of a longer one",
        ),
        (
            "[Record 19][r[19]".to_owned(),
            format!("[r[19]: {r19}"),
            vec![],
            "a label holding `[` is no label",
        ),
        (
            "[r16][ ]".to_owned(),
            format!("[r16]: {r16}"),
            vec![16],
            "brackets holding only a space are no label, so the text is a shortcut",
        ),
    ] {
        assert_eq!(
            pass_row_numbers(&record_with_pass_row(&row, &after)),
            Some(numbers),
            "{how}: {row}"
        );
    }

    let house = record_with_pass_row(&format!("[Record 16]({r16})"), "");
    for (from, to, numbers, how) in [
        (
            "| **Independent pass** |",
            "| independent PASS |",
            Some(vec![16]),
            "any case, no bold",
        ),
        (
            "| **Independent pass** |",
            "| Independent pass |",
            Some(vec![16]),
            "records 05 and 06",
        ),
        (
            "| **Independent pass** |",
            "| Independent passes |",
            None,
            "another label",
        ),
        (
            "## Pre-flight",
            "## Preflight",
            None,
            "no Pre-flight section",
        ),
        (
            "## Pre-flight",
            "## Ship",
            None,
            "the row under another section",
        ),
        (
            "| **Independent pass** |",
            "```\n| **Independent pass** |",
            None,
            "the row inside a fence",
        ),
        (
            "| **Independent pass** |",
            "**Independent pass** |",
            None,
            "a stated limit: a row with no opening `|` is not found",
        ),
        (
            "| **Independent pass** |",
            "| _Independent pass_ |",
            None,
            "a stated limit: a first cell in `_` is not found",
        ),
        (
            "| **Independent pass** |",
            "    | **Independent pass** |",
            Some(vec![16]),
            "a stated limit: a row indented four spaces, a code block, is read",
        ),
        (
            "| **Independent pass** |",
            "   | **Independent pass** |",
            Some(vec![16]),
            "a row indented three spaces",
        ),
        (
            "## Pre-flight",
            "## Pre-flight\n\n### Before the tag",
            Some(vec![16]),
            "a level-3 heading inside Pre-flight does not leave it",
        ),
    ] {
        assert_eq!(
            pass_row_numbers(&house.replacen(from, to, 1)),
            numbers,
            "{how}"
        );
    }
}

/// **Records 05 to 09 are read as their rows cite**, and records 03 and 04,
/// below [`FIRST_PASS_ROW_RELEASE`], have no row to read.
#[test]
fn the_records_from_v0_5_0_on_cite_their_pass_in_the_row() {
    let directory = repository_root().join(RELEASES);
    let read =
        |name: &str| fs::read_to_string(directory.join(name)).expect("the record is readable");

    for (name, numbers) in [
        ("05. Release v0.5.0.md", vec![9]),
        ("06. Release v0.6.0.md", vec![13]),
        ("07. Release v0.7.0.md", vec![15]),
        ("08. Release v0.8.0.md", vec![16, 17]),
        ("09. Release v0.9.0.md", vec![19, 20, 21]),
    ] {
        assert_eq!(pass_row_numbers(&read(name)), Some(numbers), "{name}");
    }

    for name in ["03. Release v0.3.0.md", "04. Release v0.4.0.md"] {
        let body = read(name);
        assert!(
            pass_row_citations(&body).is_none() && !citations(&body).is_empty(),
            "{name} cites its pass outside any Independent pass row, which is why the floor is \
             above it"
        );
    }
}

/// **Rules 2, 7 and 12 read the row, and nothing else in the record**
/// ([#568](https://github.com/sujanto-gaws/kelir/issues/568)).
///
/// The gate on [#483](https://github.com/sujanto-gaws/kelir/issues/483)
/// planted P3: a row copying record 15, which `v0.7.0` cited, and record 19 in
/// a code span in prose. All 29 tests were green. Each probe here is that
/// shape with record 19 somewhere else a reader does not follow as the row's
/// link, refused by rule 2, rule 7 and rule 12; the controls are accepted.
#[test]
fn rules_2_7_and_12_read_only_the_independent_pass_row() {
    let r15 = RECORD_15_CITED;
    let r16 = RECORD_16_CITED;
    let r19 = RECORD_19_CITED;
    let copied = format!("[Record 15]({r15})");
    let on_disk = verification_files();

    // Rules 2 and 7 judge both as `HEAD` holds them; rule 12 judges v0.8.0 at
    // its tag, against the release before it.
    let judge = |v0_7_0: &str, body: &str| {
        let records = vec![
            (
                (0, 7, 0),
                "07. Release v0.7.0.md".to_owned(),
                v0_7_0.to_owned(),
            ),
            (
                (0, 8, 0),
                "08. Release v0.8.0.md".to_owned(),
                body.to_owned(),
            ),
        ];
        let releases = governed_from(records.clone());
        let earlier = earlier_releases(&records, (0, 8, 0));
        (
            recycled(&releases).len(),
            backward(&releases).len(),
            refused_at_tag("08 at v0.8.0", (0, 8, 0), body, &earlier, &on_disk),
        )
    };
    let v0_7_0 = record_with_pass_row(&copied, "");

    for (probe, row, after) in [
        (
            "P3: a padded code span in prose",
            copied.clone(),
            format!("The rest was read in ` {r19} `."),
        ),
        (
            "a title",
            format!("[Record 15]({r15} \"see {r19} now\")"),
            String::new(),
        ),
        (
            "a second target",
            format!("[Record 15]({r15})({r19})"),
            String::new(),
        ),
        (
            "a fenced line",
            copied.clone(),
            format!("```text\n| **Independent pass** | … | [Record 19]({r19}) |\n```"),
        ),
        (
            "a padded code span in the row",
            format!("{copied} and ` {r19} `"),
            String::new(),
        ),
        (
            "a link in a code span in the row",
            format!("{copied} and `[Record 19]({r19})`"),
            String::new(),
        ),
        (
            "a prose link",
            copied.clone(),
            format!("Record 19 read the rest: [record 19]({r19})."),
        ),
        (
            "a definition the row does not use",
            copied.clone(),
            format!("[r19]: {r19}"),
        ),
        (
            "a row naming the pass row, as record 09's Tag pushed row does",
            copied.clone(),
            format!("| Tag pushed | the *Independent pass* row's [record 19]({r19}) |"),
        ),
        (
            "an Independent pass row in another section",
            copied.clone(),
            format!("## Notes\n\n| **Independent pass** | [record 19]({r19}) |"),
        ),
        (
            "an Independent pass row under a heading indented two spaces",
            copied.clone(),
            format!("  ## Notes\n\n| Step | Evidence |\n|---|---|\n| **Independent pass** | [record 19]({r19}) |"),
        ),
        (
            "a `|` in the link text, which splits the cell",
            format!("{copied} · [Record 19 | the pass]({r19})"),
            String::new(),
        ),
        (
            "a `|` in the title, which splits the cell",
            format!("{copied} · [Record 19]({r19} \"a|b\")"),
            String::new(),
        ),
        (
            "an HTML comment in the row",
            format!("{copied} <!-- [Record 19]({r19}) -->"),
            String::new(),
        ),
        (
            "an HTML attribute in the row",
            format!("{copied} <span title=\"[Record 19]({r19})\">read</span>"),
            String::new(),
        ),
        (
            "a fake row in an HTML comment block",
            copied.clone(),
            format!("<!--\n| **Independent pass** | … | [Record 19]({r19}) |\n-->"),
        ),
        (
            "a fake row after a fence line with text after it, which closes nothing",
            copied.clone(),
            format!("```text\n``` not a close\n| **Independent pass** | … | [Record 19]({r19}) |\n```"),
        ),
        (
            "a fake row after a fence indented four spaces, which closes nothing",
            copied.clone(),
            format!("```\n    ```\n| **Independent pass** | … | [Record 19]({r19}) |\n```"),
        ),
    ] {
        let (rule_2, rule_7, rule_12) = judge(&v0_7_0, &record_with_pass_row(&row, &after));
        assert!(
            rule_2 == 1 && rule_7 == 1 && !rule_12.is_empty(),
            "{probe}: the row copies record 15, and rule 2 refused {rule_2}, rule 7 {rule_7}, \
             rule 12 {rule_12:?}"
        );
    }

    for (how, row, after) in [
        ("a new link", format!("[Record 19]({r19})"), String::new()),
        (
            "the copied link beside a new one",
            format!("{copied} · [Record 19]({r19})"),
            String::new(),
        ),
        (
            "a new link by reference",
            "[Record 19][r19]".to_owned(),
            format!("[r19]: {r19}"),
        ),
    ] {
        assert_eq!(
            judge(&v0_7_0, &record_with_pass_row(&row, &after)),
            (0, 0, Vec::new()),
            "the control: {how}"
        );
    }

    // An earlier release cited its row too: v0.7.0's prose link to record 16
    // was not its citation, so v0.8.0's row citing 16 is new to rules 2, 7
    // and 12.
    let prose_16 = record_with_pass_row(&copied, &format!("Record 16 is [here]({r16})."));
    assert_eq!(
        judge(
            &prose_16,
            &record_with_pass_row(&format!("[Record 16]({r16})"), "")
        ),
        (0, 0, Vec::new()),
        "an earlier release's prose link counted as its citation"
    );
}

/// **Below `v0.5.0` a record is read whole; from it on, by its row**
/// ([#568](https://github.com/sujanto-gaws/kelir/issues/568)) — and a record
/// with no row is told so.
#[test]
fn a_record_is_read_by_its_row_from_v0_5_0_on() {
    let r15 = RECORD_15_CITED;
    let pre_flight = "# Release v0.4.0 — 2099-01-01\n\n\
                      **Status:** Final · **Last updated:** 2099-01-01\n\n\
                      ## Pre-flight\n\n\
                      | Step | Check | Evidence |\n|---|---|---|\n";
    // Record 03's shape: no row, and the pass in a prose link under Ship.
    let prose_only = format!(
        "{pre_flight}| Tests green | CI | a run |\n\n## Ship\n\n\
         The question it answers: the closing pass ([record 15]({r15})) found nothing open.\n"
    );
    // Record 04's: the pass in its Docs current row.
    let docs_current =
        format!("{pre_flight}| Docs current | the report, [record 15]({r15}) | `abc1234` |\n");

    for body in [&prose_only, &docs_current] {
        for version in [(0, 3, 0), (0, 4, 0)] {
            assert_eq!(uncited(version, body), None, "{version:?}: {body}");
            assert_eq!(
                cited_records(&pass_citations(version, body)),
                BTreeSet::from([RECORD_15.to_owned()]),
                "{version:?} is read whole"
            );
        }
        assert_eq!(
            uncited((0, 5, 0), body),
            Some("has no `Independent pass` row in its `## Pre-flight` table".to_owned()),
            "from v0.5.0 on, a record with no row is refused naming the row"
        );
        assert!(pass_citations((0, 5, 0), body).is_empty());
        assert!(
            refused_at_tag("05 at v0.5.0", (0, 5, 0), body, &[], &verification_files())
                .iter()
                .any(|why| why
                    .ends_with("has no `Independent pass` row in its `## Pre-flight` table")),
            "rule 12 reads the row as rule 1 does"
        );
    }

    assert!(
        refused_at_tag(
            "05 at v0.5.0",
            (0, 5, 0),
            &record_with_pass_row(
                &format!("[Record 15]({r15})"),
                &format!("A [typo]({r15}x.md).")
            ),
            &[],
            &verification_files()
        )
        .iter()
        .any(|why| why.contains("x.md")),
        "rule 12's rule 6 reads every citation in the body, not only the row's"
    );
    assert_eq!(
        uncited(
            (0, 5, 0),
            &record_with_pass_row("[Record 07](../releases/07.%20Release%20v0.7.0.md)", "")
        ),
        Some("its `Independent pass` row links to no verification record".to_owned()),
        "a row linking a record outside projects/verifications/"
    );
    assert_eq!(
        uncited(
            (0, 5, 0),
            &record_with_pass_row("—", &format!("Read by [record 15]({r15})."))
        ),
        Some("its `Independent pass` row links to no verification record".to_owned()),
        "a row citing nothing, with the pass linked below it"
    );
    assert_eq!(
        uncited(
            (0, 5, 0),
            &record_with_pass_row(&format!("[Record 15]({r15})"), "")
        ),
        None,
        "the control"
    );
}

/// **Rule 14 still reads every citation in the body**
/// ([#568](https://github.com/sujanto-gaws/kelir/issues/568)): the row reader
/// is rules 1, 2 and 7's, and a narrower reader there could hide a reader who
/// built the release. Here the row cites record 19, whose reader built
/// nothing, and the body links record 20 below it, whose reader built the
/// range.
#[test]
fn rule_14_reads_a_citation_outside_the_independent_pass_row() {
    let draft = vec![(
        (0, 9, 0),
        "09. Release v0.9.0.md".to_owned(),
        format!(
            "{}\nRead beside it: [record 20]({PROBE_20_CITED}).\n",
            record_at_its_tag("Draft", &[RECORD_19_CITED])
        ),
    )];
    let refused = judge_readers(
        &draft,
        (0, 9, 0),
        |_: &str, _: &str| None,
        &format!("**Reader session:** {RANGE_AUTHOR}"),
    );

    assert!(
        refused
            .iter()
            .any(|why| why.contains(PROBE_20) && why.contains("wrote 970ee0c")),
        "rule 14 read only the row, and the walk found:\n  {}",
        refused.join("\n  ")
    );
}

// ---------------------------------------------------------------------------
// A citation the scan could not parse (#623)
// ---------------------------------------------------------------------------

/// The synthetic record 20 with the spaces its name has on disk: a path only
/// angle brackets or a quoted `href` can carry.
const PROBE_20_SPACED: &str = "../verifications/20. A Probe Pass.md";

/// #623. **A destination in angle brackets, an `href` and a citation ending a
/// CRLF line are citations**, each read as the path a renderer follows, and
/// each naming the record its plain spelling names.
#[test]
fn a_citation_in_angle_brackets_or_an_href_is_read() {
    for (body, cited) in [
        (format!("[Record 20](<{PROBE_20_SPACED}>)"), PROBE_20_SPACED),
        (format!("[Record 20](<{PROBE_20_CITED}>)"), PROBE_20_CITED),
        (
            format!("[Record 20]( <{PROBE_20_SPACED}> \"a title\")"),
            PROBE_20_SPACED,
        ),
        (format!("[r]: <{PROBE_20_SPACED}>"), PROBE_20_SPACED),
        (format!("`<{PROBE_20_SPACED}>`"), PROBE_20_SPACED),
        (
            format!("<a href=\"{PROBE_20_CITED}\">Record 20</a>"),
            PROBE_20_CITED,
        ),
        (
            format!("<a href=\"{PROBE_20_SPACED}\">Record 20</a>"),
            PROBE_20_SPACED,
        ),
        (
            format!("<a href='{PROBE_20_SPACED}'>Record 20</a>"),
            PROBE_20_SPACED,
        ),
        (
            format!("<a href={PROBE_20_CITED}>Record 20</a>"),
            PROBE_20_CITED,
        ),
        (
            format!("<A CLASS=\"x\" HREF = \" {PROBE_20_SPACED} \" >Record 20</A>"),
            PROBE_20_SPACED,
        ),
        (
            format!("<a\n  href=\"{PROBE_20_SPACED}\"\n>Record 20</a>"),
            PROBE_20_SPACED,
        ),
        (
            format!("Read beside it: {PROBE_20_CITED}\r\nAnd more."),
            PROBE_20_CITED,
        ),
        (format!("[r]:{PROBE_20_CITED}\r\n"), PROBE_20_CITED),
        (
            format!("A line ending in a lone CR\r{PROBE_20_CITED}"),
            PROBE_20_CITED,
        ),
    ] {
        assert_eq!(
            citations(&body),
            BTreeSet::from([cited.to_owned()]),
            "read from:\n{body}"
        );
        assert_eq!(
            normalised_citation(cited),
            Ok(PROBE_20.to_owned()),
            "{cited}"
        );
    }

    for (body, cited) in [
        (
            format!("[Record 20](<{PROBE_20_SPACED}#7-findings>)"),
            format!("{PROBE_20_SPACED}#7-findings"),
        ),
        (
            format!("<a href=\"{PROBE_20_SPACED}?plain=1#top\">Record 20</a>"),
            format!("{PROBE_20_SPACED}?plain=1#top"),
        ),
    ] {
        assert_eq!(
            citations(&body),
            BTreeSet::from([cited.clone()]),
            "a query or a fragment is kept, and the tag around an `href` is not read as a \
             path:\n{body}"
        );
        assert_eq!(normalised_citation(&cited), Ok(PROBE_20.to_owned()));
    }

    for body in [
        "[the folder](<../verifications/>)",
        "<a href=\"../verifications/\">the folder</a>",
        "<../verifications/20. A Probe\nPass.md>",
        "<../verifications/20. A Probe Pass.md",
        "href: ../verifications/20. A Probe Pass.md",
        "<a href=\"../verifications/20. A Probe Pass&#46;md\">Record 20</a>",
    ] {
        assert_eq!(
            citations(body),
            BTreeSet::new(),
            "not a citation, as it was not before #623:\n{body}"
        );
    }
}

/// #1192, record 30's finding 1. **Six forms a renderer links, each of which
/// returned no citation at all**: an angle-bracket path whose fragment or
/// query holds `href=`, and a destination with a backslash escape. Each is now
/// read as the record it opens.
#[test]
fn a_citation_with_an_escape_or_an_href_in_its_fragment_is_read() {
    for (body, cited) in [
        (
            format!("[Record 20](<{PROBE_20_SPACED}#href=1>)"),
            format!("{PROBE_20_SPACED}#href=1"),
        ),
        (
            format!("[Record 20](<{PROBE_20_SPACED}?href=1>)"),
            format!("{PROBE_20_SPACED}?href=1"),
        ),
        (
            format!("[Record 20](<{PROBE_20_SPACED}#L1 href=x>)"),
            format!("{PROBE_20_SPACED}#L1 href=x"),
        ),
        (
            format!("[Record 20]({PROBE_20_CITED}\\#top)"),
            format!("{PROBE_20_CITED}#top"),
        ),
        (
            format!("[Record 20]({PROBE_20_CITED}\\?plain=1)"),
            format!("{PROBE_20_CITED}?plain=1"),
        ),
        (
            format!(
                "[Record 20]({})",
                PROBE_20_CITED.replace("verifications/", "verifications\\/")
            ),
            PROBE_20_CITED.to_owned(),
        ),
        // The controls the reading named: read before, and still.
        (
            format!("[Record 20](<{PROBE_20_SPACED}>)"),
            PROBE_20_SPACED.to_owned(),
        ),
        (
            format!("[Record 20](<{PROBE_20_SPACED}#top>)"),
            format!("{PROBE_20_SPACED}#top"),
        ),
    ] {
        assert_eq!(
            citations(&body),
            BTreeSet::from([cited.clone()]),
            "read from:\n{body}"
        );
        assert_eq!(
            normalised_citation(&cited),
            Ok(PROBE_20.to_owned()),
            "{cited}"
        );
    }

    // A tag is still a tag: its `href` is read once, and the tag is no path.
    let tag = format!("<a class=\"x\" href=\"{PROBE_20_SPACED}#href=1\">Record 20</a>");
    assert_eq!(
        citations(&tag),
        BTreeSet::from([format!("{PROBE_20_SPACED}#href=1")])
    );

    // A backslash that escapes nothing is kept, and is no citation or a
    // refused one, as before.
    assert_eq!(
        citations("[Record 20](..\\verifications\\20.%20A%20Probe%20Pass.md)"),
        BTreeSet::new()
    );
    for cited in citations("[Record 20](../verifications/sub\\20.%20A%20Probe%20Pass.md)") {
        assert_eq!(
            normalised_citation(&cited),
            Err(Refusal::Backslash),
            "{cited}"
        );
    }

    assert_eq!(without_escapes(r"a\#b\?c\/d\\e\f\"), r"a#b?c/d\e\f\");
}

/// #623. **Rule 6 judges a citation in the new forms as it judges any**: the
/// path must name a record in the folder, whatever carried it.
#[test]
fn rule_6_resolves_a_citation_in_angle_brackets_or_an_href() {
    let on_disk = listed(&[PROBE_20]);

    for body in [
        format!("[Record 20](<{PROBE_20_SPACED}>)"),
        format!("<a href=\"{PROBE_20_SPACED}\">Record 20</a>"),
    ] {
        for cited in citations(&body) {
            assert_eq!(unresolved(&cited, &on_disk), None, "{body}");
        }
    }

    for body in [
        "[Record 21](<../verifications/21. No Such Pass.md>)",
        "<a href=\"../verifications/21. No Such Pass.md\">Record 21</a>",
        "[Record 20](<../verifications/sub/20. A Probe Pass.md>)",
        "<img src=\"../verifications/20. A Probe Pass.md#top\">",
    ] {
        let cited = citations(body);

        assert_eq!(cited.len(), 1, "{body}");
        assert!(
            cited
                .iter()
                .all(|cited| unresolved(cited, &on_disk).is_some()),
            "rule 6 passed a citation that names no record there:\n{body}"
        );
    }
}

/// #623, record 20's probe P5. **Rule 14 reads a record cited in a form the
/// scan dropped**: the row cites record 19, whose reader built nothing, and
/// the body links the synthetic record 20, whose reader built the range, in
/// angle brackets, in an `href`, and at the end of a CRLF line.
///
/// The control is each same link with a reader who wrote nothing.
#[test]
fn rule_14_reads_a_record_cited_in_angle_brackets_or_an_href() {
    let no_tag = |_: &str, _: &str| None;
    let author = format!("**Reader session:** {RANGE_AUTHOR}");
    let nobody = format!("**Reader session:** {NOBODY_S_SESSION}");

    for link in [
        format!("[Record 20](<{PROBE_20_SPACED}>)"),
        format!("[Record 20](<{PROBE_20_CITED}>)"),
        format!("<a href=\"{PROBE_20_CITED}\">Record 20</a>"),
        format!("<a href='{PROBE_20_SPACED}'>Record 20</a>"),
        format!("record 20, at {PROBE_20_CITED}\r"),
    ] {
        let draft = vec![(
            (0, 9, 0),
            "09. Release v0.9.0.md".to_owned(),
            format!(
                "{}\nRead beside it: {link}\n",
                record_at_its_tag("Draft", &[RECORD_19_CITED])
            ),
        )];
        let refused = judge_readers(&draft, (0, 9, 0), no_tag, &author);

        assert!(
            refused
                .iter()
                .any(|why| why.contains(PROBE_20) && why.contains("wrote 970ee0c")),
            "rule 14 did not read {link}, and the walk found:\n  {}",
            refused.join("\n  ")
        );
        assert_eq!(
            judge_readers(&draft, (0, 9, 0), no_tag, &nobody),
            Vec::<String>::new(),
            "the control: {link}, with a reader who wrote nothing"
        );
    }
}

// ---------------------------------------------------------------------------
// Every follow-ups label (#974)
// ---------------------------------------------------------------------------

/// A fenced example of the label, as a record quoting the template writes it.
const FENCED_LABEL: &str = "```markdown\n- **Follow-ups filed:** none\n```";

/// **R1's first shape: a second label is read**
/// ([#974](https://github.com/sujanto-gaws/kelir/issues/974)). Under a first
/// label answering `none`, record 07's row sat under a second, and passed.
#[test]
fn a_second_follow_ups_label_is_read() {
    let r1_first = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** none\n- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&r1_first),
        "R1: record 07's row under a second label, after a first that says `none`: {:?}",
        read_aftermath(&r1_first)
    );

    let after_a_filed_block = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}\n\n\
         - **Follow-ups filed:** none\n\n- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&after_a_filed_block),
        "a third label, past a filed block and a blank line: {:?}",
        read_aftermath(&after_a_filed_block)
    );

    let first_unfiled = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}\n\
         - **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&first_unfiled),
        "a clean second label does not excuse the first: {:?}",
        read_aftermath(&first_unfiled)
    );
}

/// **A label is a label under any list marker or quote prefix**: R1's first
/// shape, with the second label written each way a reader sees a list item.
#[test]
fn a_label_under_any_marker_is_read() {
    for marker in ["* ", "+ ", "1. ", "2) ", "-  ", "-\t", "*\t "] {
        let body = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** none\n{marker}**Follow-ups filed:** one:\n\
             {RECORD_07_UNFILED_ROW}"
        ));
        assert!(
            refuses_the_unfiled_row(&body),
            "R1 with the second label under {marker:?}: {:?}",
            read_aftermath(&body)
        );
    }

    let indented = record_with_follow_ups(&format!(
        " - **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&indented),
        "a label indented one space: {:?}",
        read_aftermath(&indented)
    );

    // A quoted label's rows are quoted too, and are not read: the record is
    // unreadable, which is a refusal, never a pass.
    for quote in ["> - ", ">- ", "> > * ", ">\t1. "] {
        for follow_ups in [
            format!("- **Follow-ups filed:** none\n{quote}**Follow-ups filed:** one:\n>   - row"),
            format!("{quote}**Follow-ups filed:** none\n{RECORD_07_FILED_ROW}"),
        ] {
            let body = record_with_follow_ups(&follow_ups);
            assert_eq!(
                read_aftermath(&body),
                Aftermath::Unreadable,
                "a label quoted with {quote:?}: {follow_ups:?}"
            );
        }
    }
}

/// **Every block is judged by the same rules**, so a second label that is
/// unreadable makes the record unreadable, whatever the first one says.
#[test]
fn an_unreadable_second_label_makes_the_record_unreadable() {
    for second in ["one:", "none yet", "none of it filed yet"] {
        let body = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** none\n- **Follow-ups filed:** {second}"
        ));
        assert_eq!(
            read_aftermath(&body),
            Aftermath::Unreadable,
            "a second label answering {second:?} with no row under it"
        );
    }
}

/// **R1's second shape: a fenced label does not stand in for the real one**
/// ([#974](https://github.com/sujanto-gaws/kelir/issues/974)). A fenced example
/// before the real label was read in its place, and the real one never was.
#[test]
fn a_fenced_label_does_not_stand_in_for_the_real_one() {
    let r1_second = record_with_follow_ups(&format!(
        "{FENCED_LABEL}\n- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&r1_second),
        "R1: a fenced example label before the real one carrying record 07's row: {:?}",
        read_aftermath(&r1_second)
    );

    let tilde = record_with_follow_ups(&format!(
        "~~~\n- **Follow-ups filed:** none\n~~~\n\n- **Follow-ups filed:** one:\n\
         {RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&tilde),
        "a tilde fence: {:?}",
        read_aftermath(&tilde)
    );

    // The gate's REG1: a closing fence indented five spaces closes nothing, so
    // a fence-skipping search (since dropped) lost the real label and read a
    // later example.
    let reg1 = record_with_follow_ups(&format!(
        "- Example:\n  ```\n  text\n     ```\n- **Follow-ups filed:** one:\n\
         {RECORD_07_UNFILED_ROW}\n\n{FENCED_LABEL}"
    ));
    assert!(
        refuses_the_unfiled_row(&reg1),
        "REG1: a fence that never closes hid the real label: {:?}",
        read_aftermath(&reg1)
    );
}

/// **A fenced label is judged as a label**: alone it is read by its answer, and
/// an unfiled row under it is refused — a false refusal, never a pass; a label
/// in an HTML comment block is judged the same way.
#[test]
fn a_fenced_label_is_judged_as_a_label() {
    let only_fenced = record_with_follow_ups(FENCED_LABEL);
    assert!(
        accepted(&only_fenced),
        "an Aftermath whose only label is fenced is read by that label: {:?}",
        read_aftermath(&only_fenced)
    );

    let fenced_unfiled = record_with_follow_ups(&format!(
        "```markdown\n- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}\n```\n\
         - **Follow-ups filed:** none"
    ));
    assert!(
        refuses_the_unfiled_row(&fenced_unfiled),
        "an unfiled row under a fenced label, beside a clean real one: {:?}",
        read_aftermath(&fenced_unfiled)
    );

    let commented = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** none\n\n<!--\n- **Follow-ups filed:** one:\n\
         {RECORD_07_UNFILED_ROW}\n-->"
    ));
    assert!(
        refuses_the_unfiled_row(&commented),
        "a label in an HTML comment block is read and judged: {:?}",
        read_aftermath(&commented)
    );
}

/// **The label is still found only in the Aftermath, and only at a line's
/// start, after any indent or marker**: a label in a later `## ` section, or
/// the label's words mid-line, is not one.
#[test]
fn a_label_elsewhere_is_still_not_a_label() {
    let later_section = "\n## Notes\n\n- **Follow-ups filed:** one:\n";

    let after_a_clean_one = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** none\n{later_section}{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        accepted(&after_a_clean_one),
        "a label in a later section is not the Aftermath's: {:?}",
        read_aftermath(&after_a_clean_one)
    );

    let in_place_of_one = record_with_follow_ups(&format!("{later_section}{RECORD_07_FILED_ROW}"));
    assert_eq!(
        read_aftermath(&in_place_of_one),
        Aftermath::Unreadable,
        "a label in a later section does not stand in for a missing one"
    );

    for mention in [
        "A second `- **Follow-ups filed:**` line would be read too:",
        "- see **Follow-ups filed:** in the template:",
    ] {
        let mid_line = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** none\n\n{mention}\n{RECORD_07_UNFILED_ROW}"
        ));
        assert!(
            accepted(&mid_line),
            "the label's words mid-line are not a label: {mention:?}: {:?}",
            read_aftermath(&mid_line)
        );
    }
}

/// **The controls**: record 07's row under a single label is still refused,
/// and a clean record with two labels is accepted.
#[test]
fn one_label_and_two_clean_labels_are_judged_as_before() {
    let control = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert!(
        refuses_the_unfiled_row(&control),
        "R1's control: record 07's row under a single label: {:?}",
        read_aftermath(&control)
    );

    for follow_ups in [
        format!(
            "- **Follow-ups filed:** none\n- **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}"
        ),
        format!(
            "- **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}\n\n\
             * **Follow-ups filed:** one:\n{RECORD_07_FILED_ROW}"
        ),
        "- **Follow-ups filed:** none\n- **Follow-ups filed:** `none`".to_owned(),
    ] {
        let clean = record_with_follow_ups(&follow_ups);
        assert!(
            accepted(&clean),
            "a clean record with two labels: {:?}",
            read_aftermath(&clean)
        );
    }
}

// ---------------------------------------------------------------------------
// A block-quoted label with no list marker (#1064)
// ---------------------------------------------------------------------------

/// The label block-quoted with no list marker, as
/// [#1064](https://github.com/sujanto-gaws/kelir/issues/1064)'s criteria write
/// it: Q1 to Q5.
const QUOTED_BARE_LABELS: [&str; 5] = [
    "> **Follow-ups filed:** none",
    ">**Follow-ups filed:** one:",
    "> > **Follow-ups filed:** none",
    ">\t**Follow-ups filed:** none",
    ">   **Follow-ups filed:** none",
];

/// **A block-quoted label needs no list marker to be a label**
/// ([#1064](https://github.com/sujanto-gaws/kelir/issues/1064)). Quoted, it is
/// unreadable (#974); before #1064 the quoted branch still asked for a marker,
/// so Q1 to Q5 were no label at all and a clean first label passed the record.
#[test]
fn a_block_quoted_label_with_no_marker_is_unreadable() {
    let misread: Vec<_> = QUOTED_BARE_LABELS
        .iter()
        .map(|quoted| {
            let body = record_with_follow_ups(&format!("- **Follow-ups filed:** none\n{quoted}"));
            (quoted, read_aftermath(&body))
        })
        .filter(|(_, verdict)| *verdict != Aftermath::Unreadable)
        .collect();
    assert!(
        misread.is_empty(),
        "#1064: after a clean label, read as {misread:?}"
    );
}

/// **#1064's own probe**: record 07's unfiled row under a quoted second label,
/// after a first that says `none`, passed.
#[test]
fn a_block_quoted_second_label_over_record_07s_row_is_unreadable() {
    let probe = record_with_follow_ups(&format!(
        "- **Follow-ups filed:** none\n> **Follow-ups filed:** one:\n{RECORD_07_UNFILED_ROW}"
    ));
    assert_eq!(
        read_aftermath(&probe),
        Aftermath::Unreadable,
        "#1064's probe: record 07's row under a quoted label with no marker"
    );
}

/// **The rows under a quoted label are quoted too, and are not read**
/// ([#1064](https://github.com/sujanto-gaws/kelir/issues/1064)): filed rows
/// quoted under Q1 to Q5 do not make the label readable.
#[test]
fn filed_rows_quoted_under_a_bare_quoted_label_are_not_read() {
    let mut misread = Vec::new();
    for quoted in QUOTED_BARE_LABELS {
        for rows in [
            format!(">\n> {RECORD_07_FILED_ROW}"),
            ">   - [#404](https://github.com/sujanto-gaws/kelir/issues/404) · reproduced"
                .to_owned(),
        ] {
            let body =
                record_with_follow_ups(&format!("- **Follow-ups filed:** none\n{quoted}\n{rows}"));
            let verdict = read_aftermath(&body);
            if verdict != Aftermath::Unreadable {
                misread.push((quoted, rows.lines().count(), verdict));
            }
        }
    }
    assert!(
        misread.is_empty(),
        "#1064: with filed rows quoted under it (label, quoted lines, verdict): {misread:?}"
    );
}

/// **A record whose only label is quoted is unreadable because of that label**
/// ([#1064](https://github.com/sujanto-gaws/kelir/issues/1064)), not because the
/// walk found none: the label is read, as one block with nothing in it.
#[test]
fn a_record_whose_only_label_is_block_quoted_is_unreadable() {
    let mut misread = Vec::new();
    for quoted in QUOTED_BARE_LABELS {
        let body = record_with_follow_ups(quoted);
        assert_eq!(
            read_aftermath(&body),
            Aftermath::Unreadable,
            "#1064: {quoted:?} alone"
        );
        let blocks = follow_up_block(&body);
        if blocks != vec![(String::new(), Vec::new())] {
            misread.push((quoted, blocks));
        }
    }
    assert!(
        misread.is_empty(),
        "#1064: alone, not read as a quoted label (label, blocks): {misread:?}"
    );
}

/// **What #1064 does not change**: a quoted label behind a marker stays
/// unreadable ([#1046](https://github.com/sujanto-gaws/kelir/issues/1046)); a
/// bare label that is not quoted stays no label (#1047's look-alike); a quoted
/// line mentioning the words mid-line is no label; and a quoted label in a
/// later `## ` section is not the Aftermath's.
#[test]
fn a_block_quoted_label_changes_nothing_else() {
    let marked =
        record_with_follow_ups("- **Follow-ups filed:** none\n> - **Follow-ups filed:** none");
    assert_eq!(
        read_aftermath(&marked),
        Aftermath::Unreadable,
        "#1046: a quoted label behind a marker"
    );

    let bare = record_with_follow_ups("**Follow-ups filed:** none");
    assert!(
        follow_up_block(&bare).is_empty(),
        "#1047's look-alike: an unquoted label with no marker is no label: {:?}",
        follow_up_block(&bare)
    );
    let bare_after_a_clean_one =
        record_with_follow_ups("- **Follow-ups filed:** none\n\n**Follow-ups filed:** one:");
    assert!(
        accepted(&bare_after_a_clean_one),
        "#1047's look-alike after a clean label is not read: {:?}",
        read_aftermath(&bare_after_a_clean_one)
    );

    for mention in [
        "> see **Follow-ups filed:** in the template:",
        "> A second `**Follow-ups filed:**` line would be read too.",
        "> > the template's **Follow-ups filed:** none",
    ] {
        let body = record_with_follow_ups(&format!("- **Follow-ups filed:** none\n\n{mention}"));
        assert!(
            accepted(&body),
            "a quoted mention mid-line is no label: {mention:?}: {:?}",
            read_aftermath(&body)
        );
    }

    let later_section = record_with_follow_ups(
        "- **Follow-ups filed:** none\n\n## Notes\n\n> **Follow-ups filed:** one:",
    );
    assert!(
        accepted(&later_section),
        "a quoted label in a later section is not the Aftermath's: {:?}",
        read_aftermath(&later_section)
    );
}

/// **A block quote indented one to three spaces is still a block quote**, so a
/// bare label inside it is `Unreadable` too
/// ([#1064](https://github.com/sujanto-gaws/kelir/issues/1064); #974's "any
/// indent"). Alone, it is read as a quoted label; after a paragraph that ends a
/// clean label's list, it is found there and not passed over. Seen green with
/// the indent before `>` left on the line, which made each no label at all.
#[test]
fn an_indented_block_quoted_label_with_no_marker_is_unreadable() {
    let mut misread = Vec::new();
    for quoted in [
        " > **Follow-ups filed:** none",
        "   >**Follow-ups filed:** one:",
        "  > > **Follow-ups filed:** none",
    ] {
        let alone = record_with_follow_ups(quoted);
        let blocks = follow_up_block(&alone);
        if blocks != vec![(String::new(), Vec::new())] {
            misread.push((quoted, format!("alone, blocks {blocks:?}")));
        }

        let after_a_paragraph = record_with_follow_ups(&format!(
            "- **Follow-ups filed:** none\n\nThe rows below were quoted.\n{quoted}"
        ));
        let verdict = read_aftermath(&after_a_paragraph);
        if verdict != Aftermath::Unreadable {
            misread.push((quoted, format!("after a paragraph, {verdict:?}")));
        }
    }
    assert!(
        misread.is_empty(),
        "#1064: an indented quoted label (label, how it was read): {misread:?}"
    );
}
