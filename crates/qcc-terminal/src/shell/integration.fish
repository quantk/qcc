# qcc has fish read this after the user's own configuration.
set -g __qcc_mark $QCC_TERMINAL_MARK
set -e QCC_TERMINAL_MARK

if test -n "$__qcc_mark"
    function __qcc_preexec --on-event fish_preexec
        printf '\e]7727;%s;C\a' $__qcc_mark
    end
    function __qcc_postexec --on-event fish_postexec
        printf '\e]7727;%s;D;%s\a' $__qcc_mark $status
    end
    function __qcc_prompt --on-event fish_prompt
        printf '\e]7727;%s;P;edits\a' $__qcc_mark
    end
end
