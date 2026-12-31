#!/bin/sh
# Tests for .githooks/commit-msg. Makes real commits in a throwaway repo whose
# core.hooksPath points at this folder, so the hook runs exactly as git runs it.
# Run from anywhere: sh .githooks/test-commit-msg.sh   (exit 0 = all passed)

hooks=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d 2>/dev/null || echo "${TMPDIR:-/tmp}/cmsgtest.$$")
mkdir -p "$work"
trap 'rm -rf "$work"' EXIT
cd "$work" || exit 2
git init -q .
git config user.name "Hook Test"
git config user.email "hooktest@example.invalid"
git config core.hooksPath "$hooks"
git config core.autocrlf false

# The session that runs these tests must not leak into them.
unset STIG_SESSION CLAUDE_CODE_HOST_SESSION_ID CLAUDE_CODE_SESSION_ID

pass=0
fail=0
n=0
# expect <ok|blocked> <name> <message file>
expect() {
  n=$((n + 1))
  echo "change $n" >> file.txt
  git add file.txt
  if git commit -q -F "$3" >"$work/out" 2>&1; then got=ok; else got=blocked; git reset -q; fi
  if [ "$got" = "$1" ]; then
    pass=$((pass + 1)); echo "PASS  $2 ($got)"
  else
    fail=$((fail + 1)); echo "FAIL  $2: expected $1, got $got"; sed 's/^/      /' "$work/out"
  fi
}
msg() { printf "$1" > "$work/msg"; echo "$work/msg"; }

good='feat: thing\n\nBody text.\n\nAgent: claude\nModel: claude-opus-5-5\nSurface: Claude Code\n'

expect blocked "no trailers" "$(msg 'feat: thing\n\nBody only.\n')"
expect ok "all three trailers" "$(msg "$good")"
expect blocked "agent only" "$(msg 'feat: x\n\nAgent: opencode\n')"
expect blocked "model missing" "$(msg 'feat: x\n\nAgent: agy\nSurface: Antigravity\n')"
expect ok "model unknown is honest and allowed" "$(msg 'feat: x\n\nAgent: cursor\nModel: unknown\nSurface: Cursor\n')"
expect ok "sandra by hand" "$(msg 'fix typo\n\nAgent: sandra\n')"
expect ok "sandra capitalised" "$(msg 'fix typo\n\nAgent: Sandra\n')"
expect blocked "placeholders copied from the docs" "$(msg 'feat: x\n\nAgent: <claude>\nModel: <id>\nSurface: <where>\n')"
expect blocked "empty values" "$(msg 'feat: x\n\nAgent:\nModel:\nSurface:\n')"
expect blocked "trailers only in comment lines" "$(msg 'feat: x\n# Agent: claude\n# Model: m\n# Surface: s\n')"
expect ok "CRLF line endings" "$(msg 'feat: x\r\n\r\nAgent: claude\r\nModel: claude-opus-5-5\r\nSurface: claude.ai chat\r\n')"
expect ok "Merge message from git" "$(msg "Merge branch 'x'\n")"
expect ok "Revert message from git" "$(msg 'Revert "feat: x"\n\nThis reverts commit abc.\n')"
expect ok "fixup! message" "$(msg 'fixup! feat: x\n')"

# The documentation guard must still work behind the new check.
i=1
: > doc.md
while [ $i -le 30 ]; do echo "line $i of the doc" >> doc.md; i=$((i + 1)); done
git add doc.md
git commit -q -F "$(msg "$good")" >/dev/null 2>&1
git rm -q doc.md
n=$((n + 1))
if git commit -q -F "$(msg "$good")" >"$work/out" 2>&1; then
  fail=$((fail + 1)); echo "FAIL  doc guard: deleting doc.md was allowed"
else
  pass=$((pass + 1)); echo "PASS  doc guard still blocks a deleted .md (blocked)"
fi
expect ok "doc deletion approved" "$(msg "feat: drop doc\n\nDocs-Removal-Approved: test\n\nAgent: claude\nModel: m\nSurface: s\n")"

# Stale-base guard: agy claims at HEAD, claude then changes file.txt. agy committing
# file.txt from its old picture is blocked; other files, or an approved override, pass.
mkdir -p .stig/claims .stig/evaporated
claim() { # claim <dir> <author> <head> [taken_over_by]
  printf '{\n    "id":  "t-%s",\n    "kind":  "claim",\n    "scope":  "*",\n    "author":  "%s",\n    "created":  "2026-12-14T10:00:00Z",\n    "ttl_hours":  4,\n    "head":  "%s",\n    "taken_over_by":  "%s"\n}\n' "$2" "$2" "$3" "$4" > ".stig/$1/$2.json"
}
agy='feat: agy work\n\nAgent: agy\nModel: gemini-3-pro\nSurface: Antigravity\n'
claim claims agy "$(git rev-parse HEAD)" ""
expect ok "claude changes file.txt after agy claimed" "$(msg "$good")"
expect blocked "agy commits file.txt from a stale base" "$(msg "$agy")"
echo "agy side work" > other.txt
git add other.txt
n=$((n + 1))
if git commit -q -F "$(msg "$agy")" >"$work/out" 2>&1; then
  pass=$((pass + 1)); echo "PASS  agy commits a file nobody else touched (ok)"
else
  fail=$((fail + 1)); echo "FAIL  agy untouched file was blocked"; sed 's/^/      /' "$work/out"; git reset -q
fi
expect ok "stale base approved by hand" "$(msg 'feat: x\n\nStale-Base-Approved: sandra checked the merge\n\nAgent: agy\nModel: m\nSurface: Antigravity\n')"
claim claims agy "$(git rev-parse HEAD)" ""
expect ok "agy after resume -Ack (claim re-based)" "$(msg "$agy")"
expect ok "agy's own commits never count against it" "$(msg "$agy")"
rm -f .stig/claims/agy.json
claim evaporated agy "$(git rev-parse HEAD)" "claude"
expect ok "claude after taking over agy's claim" "$(msg "$good")"
expect blocked "agy after its claim was taken over" "$(msg "$agy")"
rm -f .stig/evaporated/agy.json
expect ok "no claim, no check" "$(msg "$agy")"

echo ""
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
