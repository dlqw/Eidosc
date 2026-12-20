# Sourced by guest.sh in a fresh VM for each compiler under test.
record() {
    echo "RESULT $1 $(sha256sum "$2" | cut -d ' ' -f 1)"
}

exercise() {
    name=$1
    shift
    invoke 0 "" /bin/eidosc check "$@" --offline
    test ! -s /out
    invoke 0 "" /bin/eidosc infer "$@" --offline
    grep -q "main ::" /out
    if [ "$name" = integer ]; then echo "main :: () -> i32" | cmp - /out; fi
    if [ "$name" = standalone ]; then grep -Fq -- "->{IO}" /out; fi
    record "$name.types" /out
    invoke 0 "" /bin/eidosc ir "$@" --offline
    test -s /out
    record "$name.ir" /out
    invoke 0 "" /bin/eidosc interpret "$@" --offline
    cmp /out "/expected/$name"
    build "$name" "$@"
    record "$name.binary" "/cell/work/$name"
    invoke 0 "" "/work/$name"
    cmp /out "/expected/$name"
    record "$name.stdout" /out
}

record runtime /cell/work/runtime.o
exercise integer /src/fixtures/integer.eidos
exercise weather /src/fixtures/examples/weather --locked
exercise standalone /src/fixtures/examples/standalone.eidos
exercise readings /src/fixtures/examples/readings.eidos
invoke 1 "" /bin/eidosc check /src/fixtures/type-error.eidos --offline
sed 's|/src/fixtures/type-error.eidos|type-error.eidos|g' /err | cmp - /expected/type-error
record type-error /err
invoke 1 "" /bin/eidosc check /src/fixtures/effect-error.eidos --offline
grep -Fq '/src/fixtures/effect-error.eidos:1:26 [E304] effects {IO.ConsoleWrite} exceed pure function (no effects allowed) in f. IO.ConsoleWrite required by trace' /err
record effect-error /err
invoke 2 "" /bin/eidosc check --invalid
grep -Fq 'usage:' /err
record invalid-args /err

sed 's/17/19/' /source/fixtures/integer.eidos >/cell/work/changed.eidos
invoke 0 "" /bin/eidosc interpret /work/changed.eidos --offline
echo 19 | cmp - /out
build changed /work/changed.eidos
if cmp -s /cell/work/integer /cell/work/changed; then exit 1; fi
invoke 0 "" /work/changed
echo 19 | cmp - /out
record changed /cell/work/changed

cp -R /source/compiler /cell/work/broken
{ echo 'main :: () => ;'; cat /source/compiler/src/main.eidos; } >/cell/work/broken/src/main.eidos
invoke 1 "" /bin/eidosc build /work/broken --locked --offline --standalone --no-cache \
    --runtime-object /work/runtime.o --target "$target" -o /work/rejected
grep -Fq '/work/broken/src/main.eidos:1:15 [E001]' /err
test ! -e /cell/work/rejected
record broken /err
build services /src/services.eidos
invoke 0 "" /work/services
echo "Some(true)" | cmp - /out
record services /cell/work/services
