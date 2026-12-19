# Ends the listener of a session that ends. /clear leaves it running, and it would wake the new
# context with a Notice meant for the old one.

# A headless run could be a helper that shares its parent's Identity Token.
[ "$CLAUDE_CODE_SESSION_ATTENDED" = 0 ] && exit 0

# Nothing that goes wrong is said, neither by forge-broker nor by the shell.
exec 2>/dev/null

forge-broker notices --session "claude:$CLAUDE_CODE_SESSION_ID" --stop >/dev/null
exit 0
