#!/usr/bin/env bash
# Target setup for VacuumCore Goal 1: IgH EtherCAT Master 1.6 with the generic
# driver on Debian 12 with the packaged PREEMPT_RT kernel.
#
# This is the tested form of docs/target-setup.md. Read that first.
#
#   sudo docs/target-setup.sh install     build tools, IgH master, permissions,
#                                         and what `access` sets up
#   sudo docs/target-setup.sh access      Goal 5 only: the password-file and
#                                         log directories, access.toml
#   sudo docs/target-setup.sh baseline    cyclictest under load (default 1 h)
#
# Settings, overridable from the environment:
#
#   ETHERCAT_IFACE   dedicated EtherCAT interface         (default enp1s0)
#   IGH_TAG          IgH master tag to build              (default 1.6.13)
#   IGH_SRC          where the IgH checkout lives         (default ~/src/ethercat)
#   OLD_IGH_TREE     source tree of an earlier `make install` to uninstall
#   RT_CPU           isolated core for the baseline       (default 3)
#   DURATION         baseline length, cyclictest syntax   (default 1h)

set -euo pipefail

if [[ $EUID -ne 0 || -z ${SUDO_USER:-} || $SUDO_USER == root ]]; then
    echo "run with sudo from the account that will run VacuumCore" >&2
    exit 1
fi

USER_HOME=$(getent passwd "$SUDO_USER" | cut -d: -f6)
ETHERCAT_IFACE=${ETHERCAT_IFACE:-enp1s0}
IGH_TAG=${IGH_TAG:-1.6.13}
IGH_SRC=${IGH_SRC:-$USER_HOME/src/ethercat}
OLD_IGH_TREE=${OLD_IGH_TREE:-}
RT_CPU=${RT_CPU:-3}
DURATION=${DURATION:-1h}
GROUP=vacuumcore

REPO=$(cd "$(dirname "$0")/.." && pwd)

as_user() { sudo -u "$SUDO_USER" -H "$@"; }
step() { printf '\n== %s\n' "$*"; }

install() {
    uname -v | grep -q PREEMPT_RT || {
        echo "not running a PREEMPT_RT kernel; install linux-image-rt-amd64 and reboot" >&2
        exit 1
    }
    # Secure Boot turns on kernel lockdown, which rejects the unsigned IgH
    # modules this script builds ("Key was rejected by service").
    if ! grep -q '\[none\]' /sys/kernel/security/lockdown 2>/dev/null &&
        [[ -e /sys/kernel/security/lockdown ]]; then
        echo "kernel lockdown is on (usually Secure Boot); the IgH modules will not load." >&2
        echo "turn Secure Boot off in the firmware settings and reboot" >&2
        exit 1
    fi
    local mac
    mac=$(cat "/sys/class/net/$ETHERCAT_IFACE/address")

    step "Packages"
    apt-get update
    apt-get install -y \
        build-essential autoconf automake libtool pkg-config git \
        systemd-dev \
        "linux-headers-$(uname -r)" \
        clang libclang-dev \
        rt-tests stress-ng

    step "Remove earlier IgH installations"
    systemctl stop ethercat 2>/dev/null || true
    if [[ -n $OLD_IGH_TREE ]]; then
        make -C "$OLD_IGH_TREE" uninstall || true
        rm -f /etc/init.d/ethercat /etc/sysconfig/ethercat
    fi
    local old=()
    for package in linuxcnc-ethercat ethercat-master ethercat-dkms libethercat-dev libethercat; do
        dpkg -s "$package" >/dev/null 2>&1 && old+=("$package")
    done
    if ((${#old[@]})); then
        apt-get purge -y "${old[@]}"
    fi

    step "Build IgH EtherCAT Master $IGH_TAG"
    if [[ ! -d $IGH_SRC/.git ]]; then
        as_user mkdir -p "$(dirname "$IGH_SRC")"
        as_user git clone https://gitlab.com/etherlab.org/ethercat.git "$IGH_SRC"
    fi
    as_user git -C "$IGH_SRC" fetch --tags --quiet || true
    as_user git -C "$IGH_SRC" checkout --quiet "$IGH_TAG"
    as_user bash -c "cd '$IGH_SRC' \
        && { [[ -x configure ]] || ./bootstrap; } \
        && ./configure --prefix=/usr/local --sysconfdir=/etc \
               --enable-generic --disable-eoe --disable-initd \
               --with-systemdsystemunitdir=yes \
        && make -j\"\$(nproc)\" all modules"

    step "Install"
    make -C "$IGH_SRC" modules_install install
    depmod
    ldconfig

    step "Configure master 0 on $ETHERCAT_IFACE ($mac)"
    sed -i \
        -e "s|^MASTER0_DEVICE=.*|MASTER0_DEVICE=\"$mac\"|" \
        -e 's|^DEVICE_MODULES=.*|DEVICE_MODULES="generic"|' \
        -e "s|^UPDOWN_INTERFACES=.*|UPDOWN_INTERFACES=\"$ETHERCAT_IFACE\"|" \
        /etc/ethercat.conf
    if [[ -d /etc/NetworkManager/conf.d ]]; then
        cat >/etc/NetworkManager/conf.d/90-ethercat.conf <<EOF
# The EtherCAT port carries nothing else (VacuumCore docs/target-setup.md).
[keyfile]
unmanaged-devices=mac:$mac
EOF
        systemctl reload NetworkManager 2>/dev/null || true
    fi

    step "Permissions for group $GROUP"
    getent group "$GROUP" >/dev/null || groupadd --system "$GROUP"
    usermod -aG "$GROUP" "$SUDO_USER"
    rm -f /etc/udev/rules.d/99-ethercat.rules
    cat >/etc/udev/rules.d/99-ethercat.rules <<EOF
KERNEL=="EtherCAT[0-9]*", MODE="0660", GROUP="$GROUP"
EOF
    # Lets the cyclic task keep CPUs out of deep idle states (step 1.7).
    cat >/etc/udev/rules.d/99-vacuumcore-rt.rules <<EOF
KERNEL=="cpu_dma_latency", MODE="0660", GROUP="$GROUP"
EOF
    cat >/etc/security/limits.d/vacuumcore.conf <<EOF
@$GROUP  -  rtprio   95
@$GROUP  -  memlock  unlimited
EOF
    udevadm control --reload
    udevadm trigger --name-match=cpu_dma_latency || true

    access

    step "Start"
    systemctl daemon-reload
    systemctl enable ethercat
    systemctl restart ethercat
    sleep 3
    ethercat version
    ethercat master | head -8
    ethercat slaves
    echo
    echo "Done. Log out and in again so $SUDO_USER picks up group $GROUP."
}

# Goal 5: where the passwords, the command log, and the access levels live.
access() {
    getent group "$GROUP" >/dev/null || groupadd --system "$GROUP"

    step "Password file directory /var/lib/vacuumcore"
    # Only the station account reads and writes the password file.
    command install -d -o "$SUDO_USER" -g "$GROUP" -m 0700 /var/lib/vacuumcore

    step "Command log directory /var/log/vacuumcore"
    # Writable by the group; new files take the group (setgid).
    command install -d -o root -g "$GROUP" -m 2775 /var/log/vacuumcore

    step "Access levels /etc/vacuumcore/access.toml"
    command install -d -o root -g root -m 0755 /etc/vacuumcore
    if [[ -e /etc/vacuumcore/access.toml ]]; then
        echo "kept the existing file"
    else
        command install -o root -g root -m 0644 "$REPO/configs/access/access.example.toml" \
            /etc/vacuumcore/access.toml
        echo "installed the commented example"
    fi
    ls -ld /var/lib/vacuumcore /var/log/vacuumcore /etc/vacuumcore/access.toml
    echo
    echo "Set the first password as $SUDO_USER, with the real-bus file:"
    echo "  target/release/vc-operator --backend igh --set-password admin"
}

baseline() {
    local isolated
    isolated=$(cat /sys/devices/system/cpu/isolated)
    echo "isolated CPUs: ${isolated:-none}; measuring on CPU $RT_CPU for $DURATION"
    local seconds
    seconds=$(echo "$DURATION" |
        awk '/h$/{print $0*3600} /m$/{print $0*60} /s$/{print $0+0} /^[0-9]+$/{print $0}')
    stress-ng --cpu "$(nproc)" --io 1 --vm 1 --vm-bytes 128M \
        --timeout "$((seconds + 5))s" --quiet &
    # Not `local`: the EXIT trap runs after this function has returned.
    stress=$!
    trap 'kill "$stress" 2>/dev/null || true' EXIT
    cyclictest --mlockall --priority=90 --interval=1000 \
        --affinity="$RT_CPU" --threads=1 --duration="$DURATION" --quiet
    wait "$stress" || true
}

case ${1:-} in
install) install ;;
access) access ;;
baseline) baseline ;;
*)
    sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
    exit 1
    ;;
esac
