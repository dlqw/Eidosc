#!/bin/busybox sh
# PID 1 inside the test VM. Keep the verifier outside the compiler root.
export PATH=/bin:/tools
/bin/busybox --install -s /bin
set -eu
trap 'echo "Guest terminated with status $?"; poweroff -f' EXIT
mount -t proc proc /proc
ulimit -s 65536
uname -a
target=$(cat /target)
package=$(cat /package)
test "$(uname -m)" = "${target%%-*}"
opt --version
llc --version | head -n 4
ld.lld --version

readonly_tree() {
    mkdir -p "/cell/$2"
    mount -o bind "/$1" "/cell/$2"
    mount -o remount,ro,bind "/cell/$2"
}

mkdir -p /cell/work /cell/dev
readonly_tree source src
readonly_tree tools tools
readonly_tree lib lib
readonly_tree usr/lib usr/lib
readonly_tree seed bin
test ! -e /cell/work/runtime.o
test ! -e /cell/src/manifest.json
# All file descriptors except stdin, stdout and stderr are private to strace.
invoke() {
    expected=$1
    children=$2
    shift 2
    echo "RUN $*"
    rc=0
    EIDOS_SYSROOT=/src EIDOS_RUNTIME_ROOT=/absent TMPDIR=/work HOME=/work \
        OPT=/tools/opt LLC=/tools/llc LD_LLD=/tools/ld.lld PATH=/tools \
        /bin/strace -f --seccomp-bpf -s 512 -e trace=execve,execveat -o /trace \
        /bin/busybox chroot /cell "$@" >/out 2>/err || rc=$?
    cat /trace
    if [ "$rc" != "$expected" ]; then
        cat /err /out
        dmesg | tail -n 30
        echo "Unexpected exit $rc"
        exit 1
    fi
    if grep -q 'execveat(' /trace; then exit 1; fi
    images=$(sed -n 's/.*execve("\([^"]*\)".*/\1/p' /trace | xargs)
    test "$images" = "/bin/busybox $1$children"
    if [ "$rc" = 0 ] && [ -s /err ]; then cat /err; exit 1; fi
    if [ "$rc" != 0 ]; then test ! -s /out; fi
}

inspect() {
    llvm-readobj --needed-libs --program-headers "$1" > /headers
    grep -Fx "Arch: $(uname -m)" /headers
    grep -A1 '^NeededLibraries \[$' /headers | tail -n 1 | grep -Fx ']'
    if grep -Eq 'PT_INTERP|PT_DYNAMIC' /headers; then exit 1; fi
    llvm-nm --undefined-only --just-symbol-name "$1" > /undefined
    test ! -s /undefined
    sha256sum "$1"
}

build() {
    output=$1
    shift
    test ! -e "/cell/work/$output"
    extra=""
    case "$output" in
        simd|rounding) extra=" /tools/llvm-objdump" ;;
    esac
    invoke 0 " /tools/opt /tools/llc$extra /tools/ld.lld" /bin/eidosc build "$@" \
        --standalone --no-cache --offline --target "$target" \
        --runtime-object /work/runtime.o -o "/work/$output"
    echo "/work/$output" | cmp - /out
    inspect "/cell/work/$output"
}

publish() {
    echo "BEGIN $1"
    gzip -1 -c "/cell/work/$1" | base64
    echo "END $1"
}

inspect /seed/eidosc
invoke 0 "" /bin/eidosc check /src/fixtures/integer.eidos --offline
test ! -s /out
invoke 0 " /tools/opt /tools/llc" /bin/eidosc build "/src/runtime/native/$package" \
    --locked --offline --no-cache --freestanding --target "$target" \
    --emit runtime -o /work/runtime.o
echo /work/runtime.o | cmp - /out
sha256sum /cell/work/runtime.o
llvm-nm --undefined-only --extern-only --just-symbol-name /cell/work/runtime.o >/undefined
echo eidos_main | cmp - /undefined
llvm-nm --defined-only --extern-only --just-symbol-name /cell/work/runtime.o >/symbols
grep '^eidos_' /symbols | sort >/exports
cmp /exports /expected/exports
case "$(cat /mode)" in
    rebuild)
        build eidosc /src/compiler --locked
        test "$(ls -A /cell/work | wc -l)" = 2
        publish runtime.o
        publish eidosc
        ;;
    test)
        . /test.sh
        ;;
    regression)
        . /regression.sh
        ;;
    *) exit 1 ;;
esac
echo "VERIFIED $target $(cat /mode)"
