# Listens in the background while the session is idle, and wakes it with the Notice.

# A headless run could be a helper that shares its parent's Identity Token.
[ "$CLAUDE_CODE_SESSION_ATTENDED" = 0 ] && exit 0

# Only the Notice is said, not what goes wrong, neither by forge-broker nor by the shell.
exec 3>&2 2>/dev/null

# The output goes straight to Claude Code, not through $(...), so that forge-broker sees when
# nobody is there to read it any more. Only exit 2 wakes the session. No other code may pass
# through, since forge-broker's own usage error is 2 too.
forge-broker notices --session "claude:$CLAUDE_CODE_SESSION_ID" --wait >&3 && exit 2
exit 0
