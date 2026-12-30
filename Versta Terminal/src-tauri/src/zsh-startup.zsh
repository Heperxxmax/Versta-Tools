if (( ${+VERSTA_USER_ZDOTDIR} )); then
    export ZDOTDIR="$VERSTA_USER_ZDOTDIR"
else
    unset ZDOTDIR
fi

if [[ -r "${ZDOTDIR-$HOME}/@STARTUP_FILE@" ]]; then
    source "${ZDOTDIR-$HOME}/@STARTUP_FILE@"
fi

if [[ "@STARTUP_FILE@" == .zlogin ]]; then
    eval "$(command "$VERSTA_TERMINAL_HELPER" shell-init zsh)"
    unset VERSTA_USER_ZDOTDIR VERSTA_ZSH_STARTUP
elif [[ -o rcs ]]; then
    if (( ${+ZDOTDIR} )); then
        export VERSTA_USER_ZDOTDIR="$ZDOTDIR"
    else
        unset VERSTA_USER_ZDOTDIR
    fi
    export ZDOTDIR="$VERSTA_ZSH_STARTUP"
else
    unset VERSTA_USER_ZDOTDIR VERSTA_ZSH_STARTUP
fi
