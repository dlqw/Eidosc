#[path = "support/outputs.rs"]
mod support;
use support::outputs;

#[test]
fn localhost_ipv4_and_ipv6() {
    let source = include_str!("../examples/network.eidos");
    for address in ["127.0.0.1", "::1"] {
        let example = source.replace("127.0.0.1", address);
        for answer in outputs(&example) {
            assert_eq!(answer, "(Ok(true), Ok(true))", "{address}");
        }
    }
}

#[test]
fn timeouts_invalid_addresses_and_scoped_cleanup() {
    let source = r#"
        main :: () {
            host := "127.0.0.1";
            invalid := Net.withTcp("not an address", 10, 0, socket => Ok(true));
            attempt := Net.withListener(host, 0, listener => {
                port := Net.port(listener)?;
                conflict := Net.withListener(host, port, other => Ok(0));
                timeout := Net.withAccepted(listener, 2, socket => Ok(false));
                Ok((conflict == Err(Net.Failed(Net.BindFailed, 0)), timeout == Err(Net.Failed(Net.Timeout, 0))))
            });
            udp := Net.withUdp(host, 0, socket => {
                result := Net.receiveFrom(socket, 0);
                Ok(result == Err(Net.Failed(Net.Timeout, 0)))
            });
            (invalid == Err(Net.Failed(Net.InvalidAddress, 0)),attempt,udp)
        }
    "#;
    for answer in outputs(source) {
        assert_eq!(answer, "(true, Ok((true, true)), Ok(true))");
    }
}

#[test]
fn sockets_cannot_escape_or_cross_a_thread_boundary() {
    for source in [
        r#"main :: () => Net.withTcp("127.0.0.1",1,0,s => Ok(s));"#,
        r#"main :: () => Net.withListener("127.0.0.1",0,s => Ok(fn(){ Net.port(s) }));"#,
        r#"main :: () => Net.withUdp("127.0.0.1",0,s => Ok(Async.runFor(10, t => Net.receiveFrom(s,1))));"#,
        r#"main :: () => Net.request(9, 1, "", 0, 0, 0, []);"#,
    ] {
        assert!(eidosc::CheckedProgram::analyze(source).is_err(), "{source}");
    }
}

#[test]
fn worker_owns_its_socket_and_exchanges_binary_data() {
    for answer in outputs(include_str!("../examples/async_datagram.eidos")) {
        assert_eq!(answer, "Ok(true)");
    }
}

#[test]
fn early_return_releases_the_bound_port() {
    let source = r#"
        main :: () {
            host := "127.0.0.1";
            outcome := Net.withListener(host, 0, listener => {
                port := Net.port(listener)?;
                Err(Net.Failed(Net.ReadFailed, Int.wrapCast(port)))
            });
            match {
                (Err(Net.Failed(Net.ReadFailed, port))) =>
                    Net.withListener(host, Int.wrapCast(port), listener => Ok(true)),
                (Err(other)) => Err(other),
                (Ok(false)) => Ok(false),
                (Ok(true)) => Ok(false),
            }(outcome)
        }
    "#;
    for answer in outputs(source) {
        assert_eq!(answer, "Ok(true)");
    }
}
