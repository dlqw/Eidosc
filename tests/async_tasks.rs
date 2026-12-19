#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn worker_publishes_arrays_and_finishes() {
    for result in outputs(include_str!("../examples/async_tasks.eidos")) {
        assert_eq!(
            result,
            r#"Ok(Ok(Ok((Some("task"), Some("task!"), Ok(4), true))))"#
        );
    }
}

#[test]
fn channels_enforce_capacity_drain_and_close() {
    let source = r#"
        main :: () {
            Async.withChannel(1, ch => {
                first := Async.receive(ch, Async.NoWait);
                sent := Async.send(ch, "text", Async.NoWait);
                blocked := Async.send(ch, "other", Async.NoWait);
                timed := Async.send(ch, "other", Async.ForMillis(1));
                closed := Async.close(ch);
                closedAgain := Async.close(ch);
                (first == Err(Async.WouldBlock), sent == Ok(()), blocked == Err(Async.WouldBlock),
                    timed == Err(Async.Timeout),closed, closedAgain == false,
                    Async.receive(ch,Async.NoWait) == Ok("text"),
                    Async.receive(ch,Async.NoWait) == Err(Async.Closed),
                    Async.send(ch,"late",Async.NoWait) == Err(Async.Closed))
            })
        }
    "#;
    for result in outputs(source) {
        assert_eq!(result, format!("Ok(({}))", ["true"; 9].join(", ")));
    }
}

#[test]
fn cancellation_and_timeout_release_a_waiting_worker() {
    let source = r#"
        main :: () {
            Async.withChannel(2, ch => {
                timed := Async.runFor(1, token => Async.receive(ch, Async.ForTask(token, 2000)));
                answer := Async.withTask(
                    token => Async.receive(ch, Async.ForTask(token, 2000)),
                    task => {
                        first := Async.cancel(task);
                        again := Async.cancel(task);
                        result := Async.await(task, Async.NoWait);
                        (first, again == false, result == Err(Async.Cancelled))
                    }
                );
                _ := Async.send(ch, 10, Async.NoWait);
                (timed == Err(Async.Timeout), answer)
            })
        }
    "#;
    for result in outputs(source) {
        assert_eq!(result, "Ok((true, Ok((true, true, true))))");
    }
}

#[test]
fn generation_changes_wake_all_waiters_even_when_published_before_parking() {
    for result in outputs(include_str!("fixtures/async_generations.eidos")) {
        assert_eq!(result, "true");
    }
}

#[test]
fn exactly_one_transition_wins() {
    for result in outputs(include_str!("fixtures/async_race.eidos")) {
        assert_eq!(result, "true");
    }
}

#[test]
fn handles_after_scope_exit_cannot_access_old_data() {
    let source = r#"
        main :: () {
            escaped := Async.withChannel(1, ch => {
                _ := Async.send(ch, [123], Async.NoWait);
                ch
            })?;
            old := Async.withTask(
                token => (Async.cancelled(token), [1]),
                job => {
                    _ := Async.await(job, Async.ForMillis(5000));
                    job
                }
            )?;
            Ok((Async.receive(escaped, Async.NoWait) == Err(Async.Closed),
                Async.await(old, Async.NoWait) == Err(Async.Cancelled)))
        }
    "#;
    for result in outputs(source) {
        assert_eq!(result, "Ok((true, true))");
    }
}

#[test]
fn async_cannot_capture_scoped_files_or_hide_effects() {
    for source in [
        r#"main :: () => File.withRead("file", f => Async.runFor(10, token => File.readText(f)));"#,
        r#"main :: () => @eval(Async.runFor(10, token => Async.cancelled(token)));"#,
        r#"main :: () => Parallel.join(fn(){ Async.runFor(10, token => Async.cancelled(token)) },fn(){0});"#,
        r#"main :: () => Async.create(1);"#,
    ] {
        assert!(eidosc::CheckedProgram::analyze(source).is_err(), "{source}");
    }
}
