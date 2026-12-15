u=$1
home=$(grep "^$u:" /etc/passwd | head -n 1 | cut -d: -f6)
if [ -z "$home" ]; then echo "The user $u does not exist on this server."; sleep 3; exit 1; fi
dir=/run/kmh-terminal
mask=$(umask)
umask 022
mkdir -p "$dir" && chmod 755 "$dir" || exit 1
cat > "$dir/bashrc" <<'KMHRC'
[ -f /etc/bash.bashrc ] && . /etc/bash.bashrc
[ -f /etc/bashrc ] && . /etc/bashrc
[ -f "$HOME/.bashrc" ] && . "$HOME/.bashrc"
case "$PS1" in *'\e['*|*'\033['*|*'\[\e'*) ;; *) PS1='\[\e[1;32m\]\u@\h\[\e[0m\]:\[\e[1;34m\]\w\[\e[0m\]\$ ' ;; esac
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
echo x | grep --color=auto x >/dev/null 2>&1 && alias grep='grep --color=auto'
ip -color=auto -V >/dev/null 2>&1 && alias ip='ip -color=auto'
export HISTFILE="$HOME/.bash_history"
KMHRC
esc=$(printf '\033')
cat > "$dir/shrc" <<KMHSH
PS1='$esc[1;32m\u@\h$esc[0m:$esc[1;34m\w$esc[0m\\\$ '
ls --color=auto -d / >/dev/null 2>&1 && alias ls='ls --color=auto'
HISTFILE="\$HOME/.ash_history"
KMHSH
chmod 644 "$dir/bashrc" "$dir/shrc"
umask "$mask"
chown "$u" "$(tty)" 2>/dev/null
cd "$home" 2>/dev/null || cd /
export HOME="$home" USER="$u" LOGNAME="$u"
if bash=$(command -v bash); then SHELL=$bash exec su -s "$bash" -- "$u" --rcfile "$dir/bashrc" -i; fi
SHELL=/bin/sh ENV="$dir/shrc" exec su -s /bin/sh -- "$u" -i