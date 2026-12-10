#!/usr/bin/env bash
#
# Probes `check-commit-messages.sh`'s session rule: one scratch commit per
# shape, in a throwaway repository, each expected to be refused or accepted.
#
# #476 ran these probes by hand and recorded them in a comment. Record 17
# finding 4 (#485) then found four more shapes the rule accepted, and a
# comment could not show them failing. **Here each shape is a case that runs
# on every pull request.** A probe that has stopped refusing turns the job red.
#
# Usage: scripts/check-commit-messages.probe.sh

set -euo pipefail

CHECK="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/check-commit-messages.sh"
REPO="$(mktemp -d)"
trap 'rm -rf "${REPO}"' EXIT

git -C "${REPO}" init -q
git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
  commit -q --allow-empty -m "chore: base"
BASE="$(git -C "${REPO}" rev-parse HEAD)"

UUID='1d834a2a-7eed-483a-84d2-149758e94129'
CLAUDE='Co-Authored-By: Claude Opus 5 (1M context) <noreply@anthropic.com>'
FENCE='```'
LONG_FENCE='````'
# Whitespace a probe needs where an editor would strip it, written by name.
SPACES='  '
TAB=$'\t'

failures=0

# probe <refused|accepted> <name> <body> [title]: one commit on BASE, then the
# check.
probe() {
  local expected="$1" name="$2" body="$3" title="${4:-test: probe}"

  git -C "${REPO}" checkout -q --detach "${BASE}"
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
    commit -q --allow-empty -F - <<< "${title}

${body}"

  judge "${expected}" "${name}"
}

# probe_verbatim <refused|accepted> <name> <body>: probe's commit, kept as
# written. git's own cleanup drops the spaces and tabs that end a line, so a
# shape that needs them needs this.
probe_verbatim() {
  local expected="$1" name="$2" body="$3"

  git -C "${REPO}" checkout -q --detach "${BASE}"
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
    commit -q --allow-empty --cleanup=verbatim -F - <<< "test: probe

${body}"

  judge "${expected}" "${name}"
}

# probe_merge <refused|accepted> <name> <title> <body>: a commit of two parents
# on BASE, then the check.
probe_merge() {
  local expected="$1" name="$2" title="$3" body="$4"
  local side

  git -C "${REPO}" checkout -q --detach "${BASE}"
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
    commit -q --allow-empty -m "chore: side"
  side="$(git -C "${REPO}" rev-parse HEAD)"
  git -C "${REPO}" checkout -q --detach "${BASE}"
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
    commit -q --allow-empty -m "chore: main"
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
    merge -q --no-ff -m "${title}

${body}" "${side}"

  judge "${expected}" "${name}"
}

# probe_octopus <name> <title>: a commit of three parents on BASE, then the
# check, which should not read it.
probe_octopus() {
  local name="$1" title="$2"
  local tree first second third merge

  tree="$(git -C "${REPO}" rev-parse "${BASE}^{tree}")"
  first="$(commit_tree "${tree}" -p "${BASE}" -m "chore: first")"
  second="$(commit_tree "${tree}" -p "${BASE}" -m "chore: second")"
  third="$(commit_tree "${tree}" -p "${BASE}" -m "chore: third")"
  merge="$(commit_tree "${tree}" -p "${first}" -p "${second}" -p "${third}" -m "${title}")"
  git -C "${REPO}" checkout -q --detach "${merge}"

  judge accepted "${name}"
}

commit_tree() {
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com commit-tree "$@"
}

# probe_says <name> <body> <text>: refused, and the log holds the text.
probe_says() {
  local name="$1" body="$2" text="$3"
  local output actual=accepted

  git -C "${REPO}" checkout -q --detach "${BASE}"
  git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
    commit -q --allow-empty -F - <<< "test: probe

${body}"

  if ! output="$(cd "${REPO}" && "${CHECK}" "${BASE}" HEAD)"; then
    actual=refused
  fi
  if [[ "${actual}" == refused ]] && ! grep -qF -- "${text}" <<< "${output}"; then
    actual="refused without '${text}'"
  fi

  if [[ "${actual}" == refused ]]; then
    echo "  ok    refused  ${name}"
  else
    echo "  FAIL  ${name}: expected refused, was ${actual}"
    failures=$((failures + 1))
  fi
}

# judge <refused|accepted> <name>: the check over what HEAD holds.
judge() {
  local expected="$1" name="$2"

  local actual=accepted
  if ! (cd "${REPO}" && "${CHECK}" "${BASE}" HEAD > /dev/null); then
    actual=refused
  fi

  if [[ "${actual}" == "${expected}" ]]; then
    echo "  ok    ${expected}  ${name}"
  else
    echo "  FAIL  ${name}: expected ${expected}, was ${actual}"
    failures=$((failures + 1))
  fi
}

echo "Probing the session rule in ${CHECK##*/}"

# #476's refusals.
probe refused "no session line" "${CLAUDE}"
probe refused "an empty value" "Claude-Session:
${CLAUDE}"
probe refused "a placeholder" "Claude-Session: <your id>
${CLAUDE}"
probe refused "a truncated UUID" "Claude-Session: 1d834a2a-7eed-483a
${CLAUDE}"
probe refused "a session URL on another host" "Claude-Session: https://example.com/code/session_01Pk4iAR9KWF38Jq2z9ECDqY
${CLAUDE}"
probe refused "the co-author key in lower case" "co-authored-by: claude <noreply@anthropic.com>"

# Record 17 finding 4 (#485): each was accepted before this change.
probe refused "an Anthropic address without the word claude" \
  "Co-Authored-By: Opus 5 (1M context) <noreply@anthropic.com>"
probe refused "another Anthropic address" \
  "Co-authored-by: Anthropic Assistant <assistant@anthropic.com>"
probe refused "a space before the key's colon" \
  "Co-Authored-By : Claude <noreply@anthropic.com>"
probe refused "another session's line quoted in a fence" "Record 17 read this range:

${FENCE}text
Claude-Session: ${UUID}
${FENCE}

${CLAUDE}"
probe refused "the nil UUID" "Claude-Session: 00000000-0000-0000-0000-000000000000
${CLAUDE}"

# The Sprint 20 mutation campaign: each shape below held nothing, so a
# loosened rule stayed green. Seen red, 2026-09-25: the fence regex without
# its leading [[:space:]]* (the indented fence's line counted), the co-author
# pattern without its ^ anchor (the sentence was governed), and the address
# loosened to `anthropic` (the fan site was governed).
probe refused "another session's line inside an indented fence" "- the range record 17 read:
  ${FENCE}text
Claude-Session: ${UUID}
  ${FENCE}

${CLAUDE}"

# **A fence never closed hides only what is not the trailer block** (#557,
# record 19's P15). Each was accepted before this change. Seen red with the
# held lines never printed, and the next with them held past a blank line.
probe refused "the co-author inside a fence never closed" "${FENCE}text
${CLAUDE}"
probe refused "a fence opened in a list, never closed, the co-author after" "- the range:
  ${FENCE}text
  quoted

${CLAUDE}"
probe refused "a blank line closing the message after a fence never closed" "${FENCE}text
${CLAUDE}
"
# What the fence still hides, though nothing closes it: a line quoted in an
# earlier paragraph. Seen red with a fence never closed taken for no fence.
probe refused "a session line quoted before the trailers, fence never closed" "${FENCE}text
Claude-Session: ${UUID}

${CLAUDE}"
probe accepted "a human commit quoting a trailer, fence never closed" "${FENCE}text
${CLAUDE}

Written by hand."

# **A merge is a commit of more than one parent, not a title** (#557). Each
# `Merge …` refused below was accepted before this change. Seen red with the
# skip keyed on the title again; the two-parent refusals with a merge's message
# left unread, which let one land with no session line.
probe refused "one parent, a Merge title, the co-author, no session line" \
  "${CLAUDE}" "Merge the outbox work"
probe refused "one parent, a Merge title, and no co-author" \
  "Written by hand." "Merge the outbox work"
probe_merge refused "two parents, a Merge title, the co-author, no session line" \
  "Merge branch 'main' into work" "${CLAUDE}"
probe_merge accepted "two parents, a Merge title, the co-author and its session line" \
  "Merge branch 'main' into work" "Claude-Session: ${UUID}
${CLAUDE}"
probe_merge accepted "two parents and git's own message" "Merge branch 'main' into work" ""
probe_merge accepted "two parents and another title" "Bring main in" "Written by hand."

# **A commit's body closes issues too** (#730): `Closes #1, #2` closes #1 alone,
# as it does in a pull-request body. Seen red with the closing-keyword check
# not called; the wrap against the check before it joined lines.
probe refused "a list in a commit body" "Closes #1, #2"
probe refused "a list wrapped across a commit body" "Closes #1,
#2"
probe refused "a list on the commit's first line" "" "fix: closes #1, #2"
probe accepted "one keyword per line in a commit body" "Closes #1
Closes #2"
probe accepted "a list quoted in a commit body's fence" "Refused:

${FENCE}
Closes #1, #2
${FENCE}"
probe_merge refused "two parents and a list in the body" "Merge branch 'main' into work" \
  "Closes #1, #2"

# **The closing gate's mutation campaign on row 16.** Each shape held nothing,
# so the mutation named stayed green: seen red under it, in a copy of the check.
#
# Each fence starts with nothing held, so a line a closed fence hid is not
# revealed by one left open after it. Seen red with `held` kept at a fence line.
probe refused "a session line in a closed fence, then a fence never closed" "${CLAUDE}

${FENCE}text
Claude-Session: ${UUID}
${FENCE}

${FENCE}text
quoted"
# More than one parent, not exactly two. Seen red with the skip narrowed to two.
probe_octopus "three parents and another title" "Bring three lines in"
# The commit's refusal says what to write. Seen red with the report's lines not
# printed, which left a failure naming nothing.
probe_says "the log names what will not close" "Closes #1, #2" "write   Closes #2"

# **A fence closes only on its opener's character, at least as long, with
# nothing after it** (#973). Each was accepted before this change: any fence
# line closed any fence, so the quoted lines between were read as the commit's
# own. The plain-fence control is "another session's line quoted in a fence".
# Seen red with any fence line closing again (P1 to P5), the length not compared
# (P1, P4), the character not compared (P2) and the text after a close not read
# (P5).
probe refused "P1 a longer backtick fence quoting a plain one" "Body.

${LONG_FENCE}md
${FENCE}
Claude-Session: ${UUID}
${FENCE}
${LONG_FENCE}

${CLAUDE}"
probe refused "P2 a backtick fence quoting a tilde one" "Body.

${FENCE}md
~~~
Claude-Session: ${UUID}
~~~
${FENCE}

${CLAUDE}"
probe refused "P3 a longer tilde fence quoting a shorter one" "Body.

~~~~
~~~
Claude-Session: ${UUID}
~~~
~~~~

${CLAUDE}"
probe refused "P4 an indented longer fence quoting a plain one" "- the range record 25 read:
  ${LONG_FENCE}
  ${FENCE}
Claude-Session: ${UUID}
  ${FENCE}
  ${LONG_FENCE}

${CLAUDE}"
probe refused "P5 a would-be close with text after it" "Body.

${FENCE}
quoted
${FENCE} still quoted
Claude-Session: ${UUID}
${FENCE}

${CLAUDE}"

# Controls, last: each shape above has a correct neighbour that still passes.
probe accepted "a UUID in the trailer block" "Claude-Session: ${UUID}
${CLAUDE}"
probe accepted "the URL form" "Claude-Session: https://claude.ai/code/session_01Pk4iAR9KWF38Jq2z9ECDqY
${CLAUDE}"
probe accepted "the line in a paragraph above the co-author" "Claude-Session: ${UUID}

${CLAUDE}"
probe accepted "a quoted line plus the commit's own" "${FENCE}text
Claude-Session: 00000000-0000-0000-0000-000000000000
${FENCE}

Claude-Session: ${UUID}
${CLAUDE}"
probe accepted "a human commit with no co-author" "Written by hand."
probe accepted "the commit's own trailers after a fence never closed" "${FENCE}text
quoted

Claude-Session: ${UUID}
${CLAUDE}"
probe accepted "its own trailers inside a fence never closed" "${FENCE}text
Claude-Session: ${UUID}
${CLAUDE}"
probe accepted "a human commit quoting a Claude trailer in a fence" "The trailer looks like this:

~~~
${CLAUDE}
~~~"
# #973's controls. C2 and C4 put the co-author in a paragraph of its own, so a
# close not recognised leaves the session line in a fence never closed: C2 seen
# red with only a longer line closing, C4 with only an equal one.
probe accepted "C1 a longer fence quoting a plain one, then the commit's own" "${LONG_FENCE}md
${FENCE}
Claude-Session: 00000000-0000-0000-0000-000000000000
${FENCE}
${LONG_FENCE}

Claude-Session: ${UUID}
${CLAUDE}"
probe accepted "C2 the same, the commit's own session in a later paragraph" "${LONG_FENCE}md
${FENCE}
quoted
${FENCE}
${LONG_FENCE}

Claude-Session: ${UUID}

${CLAUDE}"
probe accepted "C3 a human commit quoting a Claude trailer in a longer fence" "The trailers look like this:

${LONG_FENCE}md
${FENCE}
${CLAUDE}
${FENCE}
${LONG_FENCE}

Written by hand."
probe accepted "C4 a plain fence closed by a longer line" "${FENCE}text
quoted
${LONG_FENCE}

Claude-Session: ${UUID}

${CLAUDE}"
# #973's gate-6 mutation campaign: each shape C2's neighbour, so a close not
# recognised leaves the session line in a fence never closed. C6 seen red with
# the closer's indent not stripped, the opener's not stripped, and a closer
# looked for only at column 0; C7 with spaces alone stripped from the closer,
# from the opener, and a closer looked for behind spaces alone; C8 with nothing
# allowed after a close, and tabs alone; C9 with nothing allowed, and spaces
# alone.
probe accepted "C6 an indented longer fence closed at its indent" "- the range:
  ${LONG_FENCE}md
  ${FENCE}
  quoted
  ${FENCE}
  ${LONG_FENCE}

Claude-Session: ${UUID}

${CLAUDE}"
probe accepted "C7 a tab-indented longer fence closed at its indent" "- the range:
${TAB}${LONG_FENCE}md
${TAB}${FENCE}
${TAB}quoted
${TAB}${FENCE}
${TAB}${LONG_FENCE}

Claude-Session: ${UUID}

${CLAUDE}"
probe_verbatim accepted "C8 a close with spaces after it" "${LONG_FENCE}md
${FENCE}
quoted
${FENCE}
${LONG_FENCE}${SPACES}

Claude-Session: ${UUID}

${CLAUDE}"
probe_verbatim accepted "C9 a close with a tab after it" "${LONG_FENCE}md
${FENCE}
quoted
${FENCE}
${LONG_FENCE}${TAB}

Claude-Session: ${UUID}

${CLAUDE}"
probe accepted "a human commit naming the trailer mid-sentence" \
  "Whether Co-authored-by: Claude belongs on a human commit was asked and answered."
probe accepted "a human co-author whose address only contains anthropic" \
  "Co-authored-by: Jane Doe <jane@anthropicfans.org>"

# **A closing-keyword check that does not finish is not a list.** It stays a
# refusal, and it says what happened. Seen red with every failure of that script
# reported as a list, which sent the author looking for one that was not there.
# The log names the cause and no list, and a `FAIL` in a path is not a report's
# own line: seen red with the report not printed, with the branch falling through
# to the list's message, and with that match not anchored.
STUB="$(mktemp -d)"
cp "${CHECK}" "${STUB}/"
printf '#!/usr/bin/env bash\necho "/tmp/FAIL/check: Argument list too long" >&2\nexit 126\n' \
  > "${STUB}/check-closing-keywords.sh"
chmod +x "${STUB}/check-closing-keywords.sh"
git -C "${REPO}" checkout -q --detach "${BASE}"
git -C "${REPO}" -c user.name=probe -c user.email=probe@example.com \
  commit -q --allow-empty -m "test: probe"
actual=accepted
if ! output="$(cd "${REPO}" && "${STUB}/check-commit-messages.sh" "${BASE}" HEAD)"; then
  actual=refused
fi
rm -rf "${STUB}"
if [[ "${actual}" == refused ]]; then
  if ! grep -q 'could not read this message' <<< "${output}" \
    || grep -q 'a closing keyword followed by a list' <<< "${output}"; then
    actual="refused for a list it does not hold"
  elif ! grep -q 'Argument list too long' <<< "${output}"; then
    actual="refused without the cause"
  fi
fi
if [[ "${actual}" == refused ]]; then
  echo "  ok    refused  a closing-keyword check that did not finish"
else
  echo "  FAIL  a closing-keyword check that did not finish: was ${actual}"
  failures=$((failures + 1))
fi

if (( failures > 0 )); then
  echo
  echo "${failures} probe(s) did not behave. The session rule has changed shape."
  exit 1
fi

echo
echo "Every probe behaved."
