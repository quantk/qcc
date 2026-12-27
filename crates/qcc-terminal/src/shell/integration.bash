# qcc starts bash with this as its --rcfile. A login shell reads no rcfile, so what a login
# shell reads is read here.
[ -r /etc/profile ] && . /etc/profile
for __qcc_rc in ~/.bash_profile ~/.bash_login ~/.profile; do
  if [ -r "$__qcc_rc" ]; then
    . "$__qcc_rc"
    break
  fi
done
unset __qcc_rc

__qcc_mark=$QCC_TERMINAL_MARK
unset QCC_TERMINAL_MARK

if [ -n "$__qcc_mark" ]; then
  __qcc_prompt() {
    local status=$? line=plain
    if [[ -o emacs || -o vi ]]; then line=edits; fi
    printf '\e]7727;%s;D;%s\a\e]7727;%s;P;%s\a' "$__qcc_mark" "$status" "$__qcc_mark" "$line"
    return "$status"
  }
  PS0="\e]7727;$__qcc_mark;C\a${PS0-}"
  # Of an array this is the first element, which is run first.
  PROMPT_COMMAND="__qcc_prompt${PROMPT_COMMAND:+
$PROMPT_COMMAND}"
fi
