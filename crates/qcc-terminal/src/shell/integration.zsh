# qcc starts zsh with ZDOTDIR at the directory of this file. It gives the user's own back at
# once, and zsh goes on to read the rest of the startup files from there.
if [[ -n "${QCC_TERMINAL_ZDOTDIR+x}" ]]; then
  export ZDOTDIR="$QCC_TERMINAL_ZDOTDIR"
  unset QCC_TERMINAL_ZDOTDIR
else
  unset ZDOTDIR
fi
[[ -r "${ZDOTDIR:-$HOME}/.zshenv" ]] && source "${ZDOTDIR:-$HOME}/.zshenv"

typeset -g __qcc_mark="$QCC_TERMINAL_MARK"
unset QCC_TERMINAL_MARK

if [[ -o interactive && -n "$__qcc_mark" ]]; then
  __qcc_precmd() {
    local exit_status=$?
    local line=plain
    [[ -o zle ]] && line=edits
    builtin printf '\e]7727;%s;D;%s\a\e]7727;%s;P;%s\a' "$__qcc_mark" "$exit_status" "$__qcc_mark" "$line"
  }
  __qcc_preexec() {
    builtin printf '\e]7727;%s;C\a' "$__qcc_mark"
  }
  typeset -ga precmd_functions preexec_functions
  precmd_functions=(__qcc_precmd $precmd_functions)
  preexec_functions+=(__qcc_preexec)
fi
