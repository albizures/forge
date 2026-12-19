# Tells a working session of its Notice as context. Claude Code waits for it, up to the hook's
# timeout. Takes the event's name. Always exits 0: exit 2 would block the prompt or stop the turn.

# A headless run could be a helper that shares its parent's Identity Token.
[ "$CLAUDE_CODE_SESSION_ATTENDED" = 0 ] && exit 0

# Nothing that goes wrong is said, neither by forge-broker nor by the shell.
exec 2>/dev/null

# In a subagent the hook input has an agent_id, and the Notice would be lost on it. Text inside the
# input cannot look like this field, because its quotes are escaped. An argument of a tool can, and
# then the Notice waits for the next call.
while IFS= read -r line || [ -n "$line" ]; do
  case $line in *'"agent_id":'*) exit 0 ;; esac
done

notice=$(forge-broker notices --session "claude:$CLAUDE_CODE_SESSION_ID") || exit 0

# A Notice holds no character that JSON must escape, apart from its line breaks.
text=
set -f
IFS='
'
for line in $notice; do text="$text$line\\n"; done
printf '{"hookSpecificOutput":{"hookEventName":"%s","additionalContext":"%s"}}\n' "$1" "$text"
exit 0
