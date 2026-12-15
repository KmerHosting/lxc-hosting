rc=/tmp/.kmh-terminal-rc
cat > "$rc" <<'KMHRC'
[ -f /etc/bash.bashrc ] && . /etc/bash.bashrc
[ -f /etc/bashrc ] && . /etc/bashrc
[ -f "$HOME/.bashrc" ] && . "$HOME/.bashrc"
case "$PS1" in *'\e['*|*'\033['*|*'\[\e'*) ;; *) PS1='\[\e[1;32m\]\u@\h\[\e[0m\]:\[\e[1;34m\]\w\[\e[0m\]\$ ' ;; esac
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
echo x | grep --color=auto x >/dev/null 2>&1 && alias grep='grep --color=auto'
ip -color=auto -V >/dev/null 2>&1 && alias ip='ip -color=auto'
export HISTFILE=/root/.bash_history
KMHRC
if command -v bash >/dev/null 2>&1; then exec bash --rcfile "$rc" -i; fi
esc=$(printf '\033')
cat > /tmp/.kmh-terminal-shrc <<KMHSH
PS1='$esc[1;32m\u@\h$esc[0m:$esc[1;34m\w$esc[0m# '
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
KMHSH
ENV=/tmp/.kmh-terminal-shrc exec sh -i