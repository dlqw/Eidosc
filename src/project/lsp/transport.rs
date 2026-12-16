use super::*;
use std::io::{self, BufRead, Read, Write};
use std::sync::{Mutex, mpsc::sync_channel};

const LIMIT: usize = 64 * 1024 * 1024;

fn read_message(input: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut size = None;
    let mut remaining = 8192u64;
    loop {
        let mut line = String::new();
        let n = input.by_ref().take(remaining).read_line(&mut line)?;
        if n == 0 && remaining == 8192 {
            return Ok(None);
        }
        remaining -= n as u64;
        if n == 0 || remaining == 0 {
            return Err(io::Error::other("invalid LSP header"));
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((key, value)) = line.split_once(':')
            && key.eq_ignore_ascii_case("Content-Length")
        {
            if size.is_some() {
                return Err(io::Error::other("duplicate Content-Length"));
            }
            size = value.trim().parse::<usize>().ok().filter(|n| *n <= LIMIT);
            if size.is_none() {
                return Err(io::Error::other("invalid Content-Length"));
            }
        }
    }
    let mut body = vec![0; size.ok_or_else(|| io::Error::other("missing Content-Length"))?];
    input.read_exact(&mut body)?;
    Ok(Some(body))
}
fn send(out: &mut impl Write, body: Value) -> io::Result<()> {
    let body = serde_json::to_vec(&body)?;
    write!(out, "Content-Length: {}\r\n\r\n", body.len())?;
    out.write_all(&body)?;
    out.flush()
}
fn error(id: &Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

#[derive(PartialEq, Eq)]
enum State {
    New,
    Running,
    Stopped,
}

// Read frames independently of type checking. One worker owns the session
// and writer so diagnostics and queries always refer to the same snapshot.
// Bound the backlog and let cancellation bypass the analysis queue.
type Pending = Mutex<BTreeMap<String, bool>>;

pub fn serve(mut input: impl BufRead, out: impl Write + Send) -> io::Result<bool> {
    let pending = Pending::default();
    std::thread::scope(|scope| {
        let (tx, rx) = sync_channel(16);
        let worker = std::thread::Builder::new()
            .name("eidos-lsp".into())
            .spawn_scoped(scope, || process(rx, out, &pending))?;
        let read = (|| -> io::Result<()> {
            while let Some(body) = read_message(&mut input)? {
                let msg = serde_json::from_slice::<Value>(&body).ok();
                let mut exit = false;
                if let Some(msg) = &msg
                    && msg["jsonrpc"] == "2.0"
                {
                    if let Some(id) = msg.get("id") {
                        if msg["method"].as_str().is_some_and(supports) {
                            pending.lock().unwrap().insert(id.to_string(), false);
                        }
                    } else if msg["method"] == "$/cancelRequest" {
                        if let Some(flag) = pending
                            .lock()
                            .unwrap()
                            .get_mut(&msg["params"]["id"].to_string())
                        {
                            *flag = true;
                        }
                        continue;
                    } else {
                        exit = msg["method"] == "exit";
                    }
                }
                if tx.send(msg).is_err() || exit {
                    break;
                }
            }
            Ok(())
        })();
        drop(tx);
        let result = worker
            .join()
            .map_err(|_| io::Error::other("LSP analysis worker failed"))?;
        read?;
        result
    })
}

fn process(
    messages: impl IntoIterator<Item = Option<Value>>,
    mut out: impl Write,
    pending: &Pending,
) -> io::Result<bool> {
    let mut state = State::New;
    let mut workspace = Workspace::default();
    for message in messages {
        let Some(msg) = message else {
            send(&mut out, error(&Value::Null, -32700, "Parse error"))?;
            continue;
        };
        let id = &msg["id"];
        let Some(method) = msg["method"].as_str().filter(|_| msg["jsonrpc"] == "2.0") else {
            send(&mut out, error(id, -32600, "Invalid Request"))?;
            continue;
        };
        if msg.get("id").is_none() {
            if method == "exit" {
                return Ok(state == State::Stopped);
            }
            if state == State::Running {
                match workspace.notify(method, &msg["params"]) {
                    Ok(notes) => {
                        for note in notes {
                            send(&mut out, note)?
                        }
                    }
                    Err(e) => send(
                        &mut out,
                        json!({"jsonrpc":"2.0","method":"window/logMessage","params":{"type":1,"message":e}}),
                    )?,
                }
            }
            continue;
        }
        let key = id.to_string();
        if supports(method) && pending.lock().unwrap().get(&key) == Some(&true) {
            pending.lock().unwrap().remove(&key);
            send(&mut out, error(id, -32800, "Request cancelled"))?;
            continue;
        }
        let result = match (&state, method) {
            (State::New, "initialize") => {
                state = State::Running;
                workspace.document_changes = msg["params"]["capabilities"]["workspace"]["workspaceEdit"]
                    ["documentChanges"]
                    == true;
                workspace.label_offsets = msg["params"]["capabilities"]["textDocument"]["signatureHelp"]
                    ["signatureInformation"]["parameterInformation"]["labelOffsetSupport"]
                    == true;
                Ok(capabilities())
            }
            (State::New, _) => Err((-32002, "Server not initialized".into())),
            (State::Stopped, _) | (_, "initialize") => Err((-32600, "Invalid Request".into())),
            (State::Running, "shutdown") => {
                state = State::Stopped;
                Ok(Value::Null)
            }
            (_, m) if supports(m) => workspace.query(m, &msg["params"]).map_err(|e| (-32602, e)),
            _ => Err((-32601, "Method not found".into())),
        };
        if supports(method) && pending.lock().unwrap().remove(&key) == Some(true) {
            send(&mut out, error(id, -32800, "Request cancelled"))?;
            continue;
        }
        send(
            &mut out,
            match result {
                Ok(value) => json!({"jsonrpc":"2.0","id":id,"result":value}),
                Err((code, message)) => error(id, code, &message),
            },
        )?;
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_queries_do_not_enter_the_project_loader() {
        let pending = Pending::default();
        pending.lock().unwrap().insert("2".to_owned(), true);
        let requests = [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
            json!({"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{}}),
            json!({"jsonrpc":"2.0","id":3,"method":"shutdown"}),
            json!({"jsonrpc":"2.0","method":"exit"}),
        ];
        let mut bytes = vec![];
        assert!(process(requests.map(Some), &mut bytes, &pending).unwrap());
        let mut input = bytes.as_slice();
        read_message(&mut input).unwrap().unwrap();
        let reply: Value =
            serde_json::from_slice(&read_message(&mut input).unwrap().unwrap()).unwrap();
        assert_eq!(reply["id"], 2);
        assert_eq!(reply["error"]["code"], -32800);
        assert!(pending.lock().unwrap().is_empty());
    }
}
