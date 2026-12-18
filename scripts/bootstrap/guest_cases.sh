# Applications can exercise the loopback interface and the system's shell.
# Only the compiler runs under /cell. No virtual NIC is attached.
ip link set lo up
if [ ! -c /dev/null ]; then mknod /dev/null c 1 3; fi
export EIDOS_HOST_TEST=ok
mkdir /denied /invalid
chmod 000 /denied
touch "/invalid/$(printf '\377')"

execute_case() {
    case "$1" in
        roundtrip) /cell/work/roundtrip '/tmp/测试 文件.txt' '天气 ☀️' ;;
        bytes) /cell/work/bytes /tmp/in /tmp/out ;;
        stream) /cell/work/stream /tmp/out /tmp/copy ;;
        host_permissions) su -s /bin/sh nobody -c /cell/work/host_permissions ;;
        *) "/cell/work/$1" ;;
    esac
}

while read -r name; do
    set -- "/src/cases/$name.eidos"
    if [ "$name" = rounding ]; then set -- "$@" --entry verify; fi
    if [ -f "/source/cases/$name.o" ]; then set -- "$@" --link "/src/cases/$name.o"; fi
    build "$name" "$@"
    if ! execute_case "$name" </dev/null >/out 2>/err || [ -s /err ] || ! cmp /out "/expected/$name"; then
        echo "FAILED $name"
        cat /err /out
        exit 1
    fi
    echo "PASSED $name"
done </cases
