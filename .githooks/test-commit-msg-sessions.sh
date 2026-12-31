#!/bin/sh
# Tests for the stale-base guard of .githooks/commit-msg with several sessions of one agent
# (Sandra, 2026-12-31). Real commits in a throwaway repo, as in test-commit-msg.sh; a script
# of its own, so that both can run at the same time.
# Run from anywhere: sh .githooks/test-commit-msg-sessions.sh   (exit 0 = all passed)

hooks=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d 2>/dev/null || echo "${TMPDIR:-/tmp}/cmsgsess.$$")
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
# expect <ok|blocked> <name> <message>
expect() {
  n=$((n + 1))
  echo "change $n" >> file.txt
  git add file.txt
  printf "$3" > msg.txt
  if git commit -q -F msg.txt >out.txt 2>&1; then got=ok; else got=blocked; git reset -q; fi
  if [ "$got" = "$1" ]; then
    pass=$((pass + 1)); echo "PASS  $2 ($got)"
  else
    fail=$((fail + 1)); echo "FAIL  $2: expected $1, got $got"; sed 's/^/      /' out.txt
  fi
}
claim() { # claim <session> <created>: a claim of claude on the current HEAD
  printf '{\n    "id":  "t-%s",\n    "kind":  "claim",\n    "scope":  "*",\n    "author":  "claude",\n    "session":  "%s",\n    "created":  "%s",\n    "head":  "%s"\n}\n' \
    "$1" "$1" "$2" "$(git rev-parse HEAD)" > ".stig/claims/claude-$1.json"
}
plain='feat: x\n\nAgent: claude\nModel: m\nSurface: s\n'
as_a='feat: A\n\nAgent: claude\nAgent-Session: aaaaaaaa\nModel: m\nSurface: s\n'
as_b='feat: B\n\nAgent: claude\nAgent-Session: bbbbbbbb\nModel: m\nSurface: s\n'

mkdir -p .stig/claims
expect ok "first commit" "$plain"
claim aaaaaaaa 2026-12-31T10:00:00Z
expect ok "session B changes file.txt after A claimed" "$as_b"
claim bbbbbbbb 2026-12-31T11:00:00Z
expect blocked "session A from a stale base, although B has a newer claim" "$as_a"
CLAUDE_CODE_HOST_SESSION_ID=local_AAAAAAAA-bf3d-4a43
export CLAUDE_CODE_HOST_SESSION_ID
expect blocked "session A known from the environment" "$plain"
unset CLAUDE_CODE_HOST_SESSION_ID
expect ok "session B from its own claim" "$as_b"
expect ok "session B again: its own commits do not count against it" "$as_b"

rm -f .stig/claims/claude-*.json
claim "" 2026-12-31T10:00:00Z
expect ok "session B after a claim without a session" "$as_b"
expect blocked "a claim without a session counts for session A too" "$as_a"

echo ""
echo "$pass passed, $fail failed"
[ "$fail" -eq 0 ]
