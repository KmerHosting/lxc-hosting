
set -eu
export DEBIAN_FRONTEND=noninteractive

# Install OpenSSH (and sudo, best effort) only when missing: some images ship them already and
# their package managers fail on "already installed".
need_sshd=false
[ -x /usr/sbin/sshd ] || need_sshd=true
install_ssh_packages() {
  if [ -f /etc/openwrt_release ]; then
    if command -v apk >/dev/null 2>&1; then
      # A single unavailable feed makes the update fail although the packages are there.
      apk update || true
      apk add openssh-server openssh-sftp-server
    else
      opkg update || true
      opkg install openssh-server openssh-sftp-server
    fi
  elif command -v apt-get >/dev/null 2>&1; then
    apt-get update && apt-get install -y openssh-server sudo
  elif command -v dnf >/dev/null 2>&1; then
    dnf install -y openssh-server sudo
  elif command -v yum >/dev/null 2>&1; then
    yum install -y openssh-server sudo
  elif command -v apk >/dev/null 2>&1; then
    apk add --no-cache openssh sudo
  elif command -v pacman >/dev/null 2>&1; then
    pacman -Sy --noconfirm --needed openssh sudo
  elif command -v zypper >/dev/null 2>&1; then
    zypper --non-interactive refresh && zypper --non-interactive install openssh sudo
  elif command -v xbps-install >/dev/null 2>&1; then
    xbps-install -Sy openssh sudo
  elif command -v emerge >/dev/null 2>&1; then
    emerge --quiet-build=y --noreplace net-misc/openssh app-admin/sudo
  elif command -v slackpkg >/dev/null 2>&1; then
    # Signature checks stay on (#382). One primary mirror for the image's release instead of the
    # mirrors.slackware.com redirector, which can hand out a mirror that lags behind the signed lists.
    slack_tree=slackware
    [ "$(uname -m)" = x86_64 ] && slack_tree=slackware64
    if [ -f /var/lib/slackpkg/current ]; then
      slack_release=current
    else
      slack_release=$(cut -d' ' -f2 /etc/slackware-version | tr -d '+')
    fi
    [ -z "$slack_release" ] \
      || printf 'https://slackware.osuosl.org/%s-%s/\n' "$slack_tree" "$slack_release" > /etc/slackpkg/mirrors
    # The image ships the Slackware key. "slackpkg update gpg" deletes it before fetching it again
    # and needs ping to www.slackware.com (or an answer on stdin): only run it when the key is missing.
    slack_gpg=gpg
    command -v gpg1 >/dev/null 2>&1 && slack_gpg=gpg1
    if ! "$slack_gpg" --list-keys security@slackware.com >/dev/null 2>&1; then
      slackpkg -batch=on -default_answer=y update gpg </dev/null
    fi
    slackpkg -batch=on -default_answer=y update && slackpkg -batch=on -default_answer=y install openssh
  fi
}

if [ "$need_sshd" = true ] || ! command -v sudo >/dev/null 2>&1; then
  # Mirrors time out now and then: three attempts.
  attempt=1
  until install_ssh_packages; do
    [ "$attempt" -lt 3 ] || break
    attempt=$((attempt + 1))
    sleep 10
  done || [ "$need_sshd" = false ]
fi
[ -x /usr/sbin/sshd ]

# ALT keeps its configuration in /etc/openssh; openSUSE ships only /usr/etc/ssh and reads /etc/ssh.
ssh_dir=/etc/ssh
if [ ! -f /etc/ssh/sshd_config ] && [ -f /etc/openssh/sshd_config ]; then ssh_dir=/etc/openssh; fi
main_config="$ssh_dir/sshd_config"
drop_in="$ssh_dir/sshd_config.d/00-yourtinyserver-root-password.conf"
mkdir -p "$ssh_dir/sshd_config.d" /run/sshd /root/.ssh
# openSUSE reads /usr/etc/ssh/sshd_config only while /etc/ssh/sshd_config does not exist.
if [ ! -f "$main_config" ] && [ -f /usr/etc/ssh/sshd_config ]; then
  cp /usr/etc/ssh/sshd_config "$main_config"
fi

for file in "$main_config" "$ssh_dir"/sshd_config.d/*.conf; do
  [ -f "$file" ] || continue
  sed -i -E 's/^[[:space:]]*(PermitRootLogin|PasswordAuthentication|KbdInteractiveAuthentication|ChallengeResponseAuthentication|PermitEmptyPasswords|UsePAM|DenyUsers|DenyGroups|AllowUsers|AllowGroups)[[:space:]]+/# disabled by YourTinyServer: &/' "$file"
done

# Older configurations (EL8, ALT) do not read sshd_config.d: add the Include at the top.
if [ -f "$main_config" ] && ! grep -qiE "^[[:space:]]*Include[[:space:]]+$ssh_dir/sshd_config[.]d/" "$main_config"; then
  { printf 'Include %s/sshd_config.d/*.conf\n' "$ssh_dir"; cat "$main_config"; } > "$main_config.yts"
  cat "$main_config.yts" > "$main_config"
  rm -f "$main_config.yts"
fi

cat > "$drop_in" <<'EOF'
PermitRootLogin yes
PasswordAuthentication yes
PermitEmptyPasswords no
EOF

ssh-keygen -A >/dev/null 2>&1 || true
# OpenSSH before 8.7 only knows ChallengeResponseAuthentication; builds without PAM (Alpine edge)
# refuse UsePAM.
# Before 8.7 ChallengeResponseAuthentication also controls keyboard-interactive, so set both.
for keyword in KbdInteractiveAuthentication ChallengeResponseAuthentication; do
  if /usr/sbin/sshd -t -o "$keyword=no" >/dev/null 2>&1; then
    echo "$keyword no" >> "$drop_in"
  fi
done
# Without a PAM service file for sshd (Void), PAM would refuse every password.
if /usr/sbin/sshd -t -o UsePAM=yes >/dev/null 2>&1 \
  && { [ -f /etc/pam.d/sshd ] || [ -f /usr/lib/pam.d/sshd ] || [ -f /usr/etc/pam.d/sshd ]; }; then
  echo 'UsePAM yes' >> "$drop_in"
fi
/usr/sbin/sshd -t

if [ -f /etc/openwrt_release ] && [ -x /etc/init.d/sshd ]; then
  # OpenWrt answers on port 22 with Dropbear by default.
  /etc/init.d/dropbear stop >/dev/null 2>&1 || true
  /etc/init.d/dropbear disable >/dev/null 2>&1 || true
  /etc/init.d/sshd enable >/dev/null 2>&1 || true
  /etc/init.d/sshd restart >/dev/null 2>&1 || /etc/init.d/sshd start >/dev/null 2>&1 || true
  # eth0 is the WAN side, where the OpenWrt firewall rejects port 22.
  if command -v uci >/dev/null 2>&1 && ! uci -q get firewall.yts_ssh >/dev/null; then
    uci -q batch <<'UCI'
set firewall.yts_ssh=rule
set firewall.yts_ssh.name='Allow-SSH-KmerHosting'
set firewall.yts_ssh.src='wan'
set firewall.yts_ssh.proto='tcp'
set firewall.yts_ssh.dest_port='22'
set firewall.yts_ssh.target='ACCEPT'
commit firewall
UCI
    /etc/init.d/firewall reload >/dev/null 2>&1 || true
  fi
elif command -v systemctl >/dev/null 2>&1; then
  systemctl enable ssh >/dev/null 2>&1 || systemctl enable sshd >/dev/null 2>&1 || true
  systemctl restart ssh >/dev/null 2>&1 || systemctl restart sshd >/dev/null 2>&1 || true
elif command -v rc-service >/dev/null 2>&1; then
  rc-update add sshd default >/dev/null 2>&1 || true
  rc-service sshd restart >/dev/null 2>&1 || true
elif command -v sv >/dev/null 2>&1; then
  ln -sfn /etc/sv/sshd /var/service/sshd
  sv restart sshd >/dev/null 2>&1 || true
elif [ -f /etc/rc.d/rc.sshd ]; then
  chmod +x /etc/rc.d/rc.sshd
  /etc/rc.d/rc.sshd restart >/dev/null 2>&1 || /etc/rc.d/rc.sshd start >/dev/null 2>&1 || true
elif command -v service >/dev/null 2>&1; then
  service ssh restart >/dev/null 2>&1 || service sshd restart >/dev/null 2>&1 || true
else
  /usr/sbin/sshd >/dev/null 2>&1 || true
fi

# OpenSSH 10.6+ prints these keys as PermitRootLogin etc., older versions in lower case.
effective="$(/usr/sbin/sshd -T)"
printf '%s\n' "$effective" | grep -qix 'permitrootlogin yes'
printf '%s\n' "$effective" | grep -qix 'passwordauthentication yes'
! printf '%s\n' "$effective" | grep -qiE '^(kbdinteractiveauthentication|challengeresponseauthentication) yes$'
