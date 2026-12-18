use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, Read, Write},
    process::{Command, Stdio},
};

fn frame(data: &str) -> String {
    format!(
        "Content-Length: {}\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{data}",
        data.len()
    )
}
fn messages(bytes: &[u8]) -> Vec<Value> {
    let mut out = vec![];
    let mut input = bytes;
    while !input.is_empty() {
        let mut header = String::new();
        input.read_line(&mut header).unwrap();
        let size = header
            .strip_prefix("Content-Length: ")
            .unwrap()
            .trim()
            .parse::<usize>()
            .unwrap();
        let mut sep = String::new();
        input.read_line(&mut sep).unwrap();
        assert_eq!(sep, "\r\n");
        let mut body = vec![0; size];
        input.read_exact(&mut body).unwrap();
        out.push(serde_json::from_slice(&body).unwrap());
    }
    out
}
fn rpc(id: i32, method: &str, params: Value) -> Value {
    let mut data = json!({"jsonrpc":"2.0","method":method,"params":params});
    if id >= 0 {
        data["id"] = json!(id)
    }
    data
}
fn run(items: Vec<Value>) -> Vec<Value> {
    let input = items
        .iter()
        .map(|v| frame(&v.to_string()))
        .collect::<String>();
    run_bytes(input.into_bytes(), true)
}

fn run_bytes(input: Vec<u8>, success: bool) -> Vec<Value> {
    let exe = std::env::var_os("EIDOS_TEST_NATIVE")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_eidosc").into());
    let mut child = Command::new(exe)
        .arg("lsp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut send = child.stdin.take().unwrap();
    // Read and write concurrently. The bounded server queue must also work
    // when a sequence of live edits fills both operating system pipes.
    let writer = std::thread::spawn(move || send.write_all(&input));
    let result = child.wait_with_output().unwrap();
    writer.join().unwrap().unwrap();
    assert_eq!(
        result.status.success(),
        success,
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    messages(&result.stdout)
}
fn open(url: &str, text: &str) -> Value {
    rpc(
        -1,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":url,"text":text,"version":1,"languageId":"eidos"}}),
    )
}
fn request(id: i32, method: &str, uri: &str, character: usize) -> Value {
    rpc(
        id,
        &format!("textDocument/{method}"),
        json!({"textDocument":{"uri":uri},"position":{"line":0,"character":character},"context":{"includeDeclaration":true}}),
    )
}
fn response(replies: &[Value], id: i32) -> &Value {
    let reply = replies.iter().find(|v| v["id"] == id).unwrap();
    assert!(reply.get("result").is_some(), "{reply}");
    &reply["result"]
}
fn init() -> Value {
    rpc(0, "initialize", json!({"capabilities":{}}))
}
fn stop() -> Value {
    rpc(100, "shutdown", Value::Null)
}
fn exit() -> Value {
    rpc(-1, "exit", Value::Null)
}

#[test]
fn registry_dependency_overlays_refresh_callers_and_restore_on_close() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let package = root.join("vendor/lib/1.0.0");
    fs::create_dir_all(&package).unwrap();
    fs::write(root.join("Eidos.toml"), "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\nregistry='vendor'\n[dependencies]\nLib={package='lib',version='^1'}").unwrap();
    fs::write(
        package.join("Eidos.toml"),
        "[package]\nname='lib'\nversion='1.0.0'\nentry='lib.eidos'",
    )
    .unwrap();
    let source = "main :: () -> i32 { () => Lib.value() }";
    let lib = "pub value :: () -> i32 { () => 42 }";
    let file = root.join("main.eidos");
    let dependency = package.join("lib.eidos");
    fs::write(&file, source).unwrap();
    fs::write(&dependency, lib).unwrap();
    let main = url::Url::from_file_path(file).unwrap().to_string();
    let other = url::Url::from_file_path(&dependency).unwrap().to_string();
    let col = source.find("value").unwrap();
    let replies = run(vec![
        init(),
        open(&main, source),
        open(&other, lib),
        request(1, "definition", &main, col),
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":other,"version":2},"contentChanges":[{"text":"pub value :: () -> bool { () => false }"}]}),
        ),
        rpc(
            -1,
            "textDocument/didClose",
            json!({"textDocument":{"uri":other}}),
        ),
        request(2, "hover", &main, col),
        stop(),
        exit(),
    ]);
    assert_eq!(response(&replies, 1)["uri"], other);
    let messages = replies
        .iter()
        .map(|v| &v["params"])
        .filter(|p| p["uri"] == main)
        .collect::<Vec<_>>();
    assert_eq!(messages.len(), 3, "{replies:?}");
    assert_eq!(messages[1]["diagnostics"][0]["code"], "E202");
    assert_eq!(messages[2]["diagnostics"], json!([]));
    assert_eq!(
        response(&replies, 2)["contents"]["value"],
        "Lib.value :: () -> i32"
    );
    assert_eq!(fs::read_to_string(dependency).unwrap(), lib);
}

#[test]
fn workspace_handles_unicode_overlays_and_cross_module_navigation() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("测试 space");
    fs::create_dir(&root).unwrap();
    fs::write(
        root.join("Eidos.toml"),
        "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\n[modules]\nMath='math.eidos'",
    )
    .unwrap();
    let url = |p: &str| url::Url::from_file_path(root.join(p)).unwrap().to_string();
    let main = url("main.eidos");
    let math = url("math.eidos");
    let a = "main::()=>(\"🌙一\",Math.add(40));";
    let b = "pub add :: i32 -> i32 { (x) => x + 2 }";
    fs::write(root.join("main.eidos"), "main :: () => 0;").unwrap();
    fs::write(root.join("math.eidos"), b).unwrap();
    let col = a[..a.find("add").unwrap()].encode_utf16().count();
    let change = |version, from, to, text: &str| {
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":main,"version":version},"contentChanges":[{"range":{"start":{"line":0,"character":from},"end":{"line":0,"character":to}},"text":text}]}),
        )
    };
    let replies = run(vec![
        init(),
        open(&main, a),
        open(&math, b),
        request(1, "definition", &main, col + 1),
        request(2, "hover", &main, col),
        request(3, "references", &math, 5),
        request(4, "completion", &main, col),
        request(5, "documentSymbol", &math, 0),
        request(6, "formatting", &main, 0),
        change(2, col, col + 3, "bad"),
        change(3, col, col + 3, "add"),
        change(2, col, col + 3, "bad"),
        request(7, "hover", &main, col),
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":math,"version":2},"contentChanges":[{"text":"pub add :: Text -> Text { (x) => x }"}]}),
        ),
        rpc(
            -1,
            "textDocument/didClose",
            json!({"textDocument":{"uri":math}}),
        ),
        stop(),
        exit(),
    ]);
    let r = |id| response(&replies, id);
    assert_eq!(r(0)["capabilities"]["textDocumentSync"]["change"], 2);
    assert_eq!(r(1)["uri"], math, "{replies:?}");
    assert_eq!(r(1)["range"]["start"]["character"], 4);
    assert_eq!(r(2)["contents"]["value"], "Math.add :: i32 -> i32");
    assert_eq!(r(3).as_array().unwrap().len(), 2);
    assert_eq!(r(4)[0]["label"], "add");
    assert_eq!(r(5)[0]["name"], "Math.add");
    assert_eq!(r(6)[0]["newText"], eidosc::format_source(a).unwrap());
    assert_eq!(r(2), r(7));
    let notes = replies
        .iter()
        .map(|v| &v["params"])
        .filter(|v| v["uri"] == main)
        .collect::<Vec<_>>();
    assert_eq!(notes[1]["diagnostics"][0]["code"], "E200");
    assert_eq!(
        notes[1]["diagnostics"][0]["range"]["end"]["character"],
        col + 3
    );
    assert_eq!(notes[2]["diagnostics"], json!([]));
    assert_eq!(notes[3]["diagnostics"][0]["code"], "E202");
    assert_eq!(notes[4]["diagnostics"], json!([]));
    assert_eq!(
        fs::read_to_string(root.join("main.eidos")).unwrap(),
        "main :: () => 0;"
    );
}

#[test]
fn editor_recovers_scoped_declarations_after_lexical_and_syntax_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("broken.eidos"))
        .unwrap()
        .to_string();
    let text = r#"Bad :: module { broken :: () => ; pub next :: () -> i32 { () => 42 } } invalid :: () => "bad\q hidden :: () => 0;"; main :: () => Bad.next();"#;
    assert_eq!(eidosc::check(text).unwrap_err().code, "E001");
    let repaired = text.replace("=> ;", "=> 0;").replace("\\q", "q");
    let replies = run(vec![
        init(),
        open(&url, text),
        request(1, "documentSymbol", &url, 0),
        request(2, "definition", &url, text.rfind("next").unwrap()),
        request(3, "formatting", &url, 0),
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":url,"version":2},"contentChanges":[{"text":repaired}]}),
        ),
        request(4, "hover", &url, repaired.rfind("next").unwrap()),
        stop(),
        exit(),
    ]);
    let names = response(&replies, 1)
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(
        names.contains(&"Bad.next") && names.contains(&"main"),
        "{names:?}"
    );
    assert!(!names.contains(&"hidden"));
    assert_eq!(
        response(&replies, 2)["range"]["start"]["character"],
        text.find("next").unwrap()
    );
    assert_eq!(response(&replies, 3), &json!([]));
    assert_eq!(
        response(&replies, 4)["contents"]["value"],
        "Bad.next :: () -> i32"
    );
    let reports = replies
        .iter()
        .filter(|r| r["method"] == "textDocument/publishDiagnostics")
        .map(|r| &r["params"]["diagnostics"])
        .collect::<Vec<_>>();
    assert_eq!(reports[0].as_array().unwrap().len(), 2, "{reports:?}");
    assert_eq!(reports[1], &json!([]));
}

#[test]
fn type_and_constructor_references_are_disjoint() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("packet.eidos"))
        .unwrap()
        .to_string();
    let src = "Packet :: union { Packet(i32) } make :: i32 -> Packet { (x) => Packet(x) } main :: () => trace(make(7));";
    let offsets = src
        .match_indices("Packet")
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let replies = run(vec![
        init(),
        open(&url, src),
        request(1, "definition", &url, offsets[2]),
        request(2, "definition", &url, offsets[3]),
        request(3, "references", &url, offsets[0]),
        request(4, "hover", &url, src.find("trace").unwrap()),
        stop(),
        exit(),
    ]);
    assert_eq!(
        response(&replies, 1)["range"]["start"]["character"],
        offsets[0]
    );
    assert_eq!(
        response(&replies, 2)["range"]["start"]["character"],
        offsets[1]
    );
    assert_eq!(response(&replies, 3).as_array().unwrap().len(), 2);
    assert!(
        response(&replies, 4)["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("IO")
    );
}

#[test]
fn nested_bindings_do_not_capture_their_initializer() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("new.eidos"))
        .unwrap()
        .to_string();
    let src = "main :: () { x := 1; x := x + 1; x }";
    let positions = src.match_indices('x').map(|(i, _)| i).collect::<Vec<_>>();
    let result = run(vec![
        init(),
        open(&url, src),
        request(1, "definition", &url, positions[2]),
        request(2, "references", &url, positions[3]),
        request(3, "definition", &url, positions[3]),
        stop(),
        exit(),
    ]);
    assert_eq!(
        response(&result, 1)["range"]["start"]["character"],
        positions[0]
    );
    assert_eq!(response(&result, 2).as_array().unwrap().len(), 2);
    assert_eq!(
        response(&result, 3)["range"]["start"]["character"],
        positions[1]
    );
}

#[test]
fn malformed_json_and_unsupported_methods_do_not_break_framing() {
    let mut input = frame("{");
    for item in [
        rpc(1, "unknown", Value::Null),
        init(),
        rpc(2, "unknown", Value::Null),
        stop(),
        exit(),
    ] {
        input += &frame(&item.to_string());
    }
    let output = run_bytes(input.into_bytes(), true);
    assert_eq!(output[0]["error"]["code"], -32700);
    assert_eq!(output[1]["error"]["code"], -32002);
    assert_eq!(output[3]["error"]["code"], -32601);
    assert!(run_bytes(frame(&exit().to_string()).into_bytes(), false).is_empty());
}

fn checked_position(version: &str, pos: &Value) -> (usize, usize) {
    let line = pos["line"].as_u64().unwrap() as usize;
    let col = pos["character"].as_u64().unwrap() as usize;
    let lines = version.replace("\r\n", "\n").replace('\r', "\n");
    let text = lines.split('\n').nth(line).unwrap();
    // Count only legal UTF-16 cursor boundaries, including end of line.
    assert!(
        text.char_indices()
            .map(|(i, _)| i)
            .chain([text.len()])
            .any(|end| text[..end].encode_utf16().count() == col),
        "{pos} in {version:?}"
    );
    (line, col)
}

#[test]
fn incomplete_unicode_edits_keep_diagnostics_in_their_own_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = url::Url::from_file_path(tmp.path().join("编辑.eidos"))
        .unwrap()
        .to_string();
    let start = "id :: (x) => x;\r\n";
    let end = "\r\nnext :: () => id(42);\r";
    let good = r#"main :: () => ("🌙一",next());"#;
    let snapshot = |line: &str| format!("{start}{line}{end}");
    let mut versions = vec![snapshot(good)];
    let mut input = vec![init(), open(&uri, &versions[0])];
    let mut previous = good.to_owned();
    let mut edit = |line: &str| {
        let common = line
            .chars()
            .zip(previous.chars())
            .take_while(|(a, b)| a == b)
            .map(|(c, _)| c.len_utf8())
            .sum::<usize>();
        versions.push(snapshot(line));
        let version = versions.len();
        let change = json!({
            "range":{"start":{"line":1,"character":previous[..common].encode_utf16().count()},
                     "end":{"line":1,"character":previous.encode_utf16().count()}},
            "text":&line[common..]
        });
        input.push(rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":uri,"version":version},"contentChanges":[change]}),
        ));
        input.push(request(1000 + version as i32, "documentSymbol", &uri, 0));
        previous = line.to_owned();
    };
    for snippet in [
        r#"main :: () { s := "🍊字\""; (s, id(1)) }"#,
        r#"main :: () => "字🌕" + λ(1);"#,
        "main :: () { \0 } } @derive(Functor)",
        "test :: (forall a. a -> a) -> i32 { (f) => f(1) }",
        "Nested :: module { pub x :: () => (1, 2); }",
        good,
    ] {
        for end in snippet
            .char_indices()
            .map(|(i, _)| i)
            .chain([snippet.len()])
        {
            edit(&snippet[..end]);
        }
    }
    input.extend([stop(), exit()]);
    let framed = input
        .iter()
        .map(|v| frame(&v.to_string()))
        .collect::<String>();
    let replies = run_bytes(framed.into_bytes(), true);
    let reports = replies
        .iter()
        .filter(|v| v["method"] == "textDocument/publishDiagnostics")
        .map(|v| &v["params"])
        .collect::<Vec<_>>();
    assert_eq!(reports.len(), versions.len());
    let mut failed = 0;
    for (index, (report, text)) in reports.iter().zip(&versions).enumerate() {
        assert_eq!(report["uri"], uri);
        assert_eq!(report["version"], index + 1);
        let errors = report["diagnostics"].as_array().unwrap();
        failed += usize::from(!errors.is_empty());
        for item in errors {
            let range = &item["range"];
            assert!(
                checked_position(text, &range["start"]) <= checked_position(text, &range["end"])
            );
        }
        if index > 0 {
            let symbols = response(&replies, 1001 + index as i32).as_array().unwrap();
            assert!(
                symbols.iter().any(|s| s["name"] == "id"),
                "{text:?} {symbols:?}"
            );
        }
    }
    assert!(failed > 0);
    assert_eq!(reports.last().unwrap()["diagnostics"], json!([]));
    let symbols = response(&replies, 1000 + versions.len() as i32)
        .as_array()
        .unwrap();
    assert!(symbols.iter().any(|s| s["name"] == "next"));
    assert!(symbols.iter().any(|s| s["name"] == "main"));
}

#[test]
fn missing_braces_do_not_hide_siblings_or_export_declarations_from_balanced_blocks() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("scopes.eidos"))
        .unwrap()
        .to_string();
    let broken = "Outer :: module {\r\n    broken :: () {\r\n        1\r\n    sibling :: () => 42;\r\nmain :: () => 7;";
    let balanced =
        "Outer :: module {\nfirst :: () => 1;\nsecond :: () => first();\n}\nmain :: () => 7;";
    assert_eq!(eidosc::check(broken).unwrap_err().code, "E001");
    eidosc::check(balanced).unwrap();
    let replies = run(vec![
        init(),
        open(&url, broken),
        request(1, "documentSymbol", &url, 0),
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":url,"version":2},"contentChanges":[{"text":balanced}]}),
        ),
        request(2, "documentSymbol", &url, 0),
        stop(),
        exit(),
    ]);
    let names = |id| {
        response(&replies, id)
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(names(1), ["Outer", "Outer.broken", "Outer.sibling", "main"]);
    assert_eq!(names(2), ["Outer", "Outer.first", "Outer.second", "main"]);
    let reports = replies
        .iter()
        .filter(|r| r["method"] == "textDocument/publishDiagnostics")
        .map(|r| &r["params"]["diagnostics"])
        .collect::<Vec<_>>();
    assert!(
        reports[0]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["range"]["start"]["line"] == 4)
    );
    assert_eq!(reports[1], &json!([]));
}

#[test]
fn macro_bindings_resolve_against_the_expanded_scope_and_keep_source_offsets() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("syntax.eidos"))
        .unwrap()
        .to_string();
    let src = "main :: () { _ := \"💬\"; x := 1; (@collect{ x <- [x]; x <- range(x,3); x },@do{ x <- Some(x); Some(x) },x) }";
    let x = src
        .match_indices('x')
        .map(|(at, _)| src[..at].encode_utf16().count())
        .collect::<Vec<_>>();
    let mut items = vec![init(), open(&url, src)];
    for (k, &at) in x.iter().enumerate() {
        items.push(request(1 + k as i32, "definition", &url, at));
    }
    items.push(request(20, "references", &url, x[1]));
    items.push(request(21, "references", &url, x[0]));
    items.push(request(22, "hover", &url, x[6]));
    items.extend([stop(), exit()]);
    let replies = run(items);
    for (k, owner) in [0, 1, 0, 3, 1, 3, 6, 0, 6, 0].into_iter().enumerate() {
        assert_eq!(
            response(&replies, 1 + k as i32)["range"]["start"]["character"],
            x[owner],
            "binding {k}: {replies:?}"
        );
    }
    assert_eq!(response(&replies, 20).as_array().unwrap().len(), 2);
    assert_eq!(response(&replies, 21).as_array().unwrap().len(), 4);
    assert_eq!(response(&replies, 22)["contents"]["value"], "x :: i32");
}

#[test]
fn delimiter_recovery_preserves_the_enclosing_module_and_its_siblings() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("nested.eidos"))
        .unwrap()
        .to_string();
    for broken in ["{ get([1,2", "{ get([1,2),0) }", "{ [1,2} ]", "{ [1,2]"] {
        let src = format!(
            "M :: module {{\r\n    bad :: () {broken}\r\n    pub next :: () => 42;\r\n}}\r\nmain :: () => M.next();"
        );
        assert!(eidosc::check(&src).is_err());
        let replies = run(vec![
            init(),
            open(&url, &src),
            request(1, "documentSymbol", &url, 0),
            stop(),
            exit(),
        ]);
        let names = response(&replies, 1)
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["name"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(names, ["M", "M.bad", "M.next", "main"], "{src}");
    }
}

#[test]
fn failed_incremental_changes_keep_text_and_version_until_a_valid_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("unsaved one.eidos");
    let uri = url::Url::from_file_path(&path).unwrap().to_string();
    let src = "// 🌙\r\nmain::()=>1;";
    let change = |version, changes| {
        rpc(
            -1,
            "textDocument/didChange",
            json!({
                "textDocument":{"uri":uri,"version":version},"contentChanges":changes
            }),
        )
    };
    let warning = "choose :: bool -> i32 { (_) => 1, (true) => 2 }";
    let items = run(vec![
        init(),
        open(&uri, src),
        change(
            2,
            json!([{"text":"// 🌙"},{"range":{"start":{"line":0,"character":4},"end":{"line":0,"character":5}},"text":"!"}]),
        ),
        request(1, "formatting", &uri, 0),
        change(2, json!([{"text":warning}])),
        change(1, json!([{"text":"old"}])),
        rpc(
            -1,
            "textDocument/didClose",
            json!({"textDocument":{"uri":uri}}),
        ),
        stop(),
        exit(),
    ]);
    assert!(items.iter().any(|x| {
        x["method"] == "window/logMessage"
            && x["params"]["message"]
                .as_str()
                .unwrap()
                .contains("surrogate")
    }));
    assert_eq!(
        response(&items, 1)[0]["newText"],
        eidosc::format_source(src).unwrap()
    );
    let notes = items
        .iter()
        .filter(|x| x["method"] == "textDocument/publishDiagnostics")
        .map(|x| &x["params"])
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 3, "{items:?}");
    assert_eq!(notes[0]["version"], 1);
    assert_eq!(notes[1]["version"], 2);
    assert_eq!(notes[1]["diagnostics"][0]["code"], "W103");
    assert_eq!(notes[1]["diagnostics"][0]["severity"], 2);
    assert_eq!(notes[2]["diagnostics"], json!([]));
    assert!(notes[2].get("version").is_none());
    assert!(!path.exists());
}

#[test]
fn malformed_headers_are_rejected_before_allocating_the_body() {
    for frame in [
        "Content-Length: 4\r\nContent-Length: 4\r\n\r\nnull",
        "Content-Length: 67108865\r\n\r\n",
        "Content-Type: application/json\r\n\r\n",
        "Content-Length: 8\r\n\r\nnull",
    ] {
        assert!(run_bytes(frame.as_bytes().to_vec(), false).is_empty());
    }
}

fn rename(id: i32, uri: &str, at: usize, name: &str) -> Value {
    let mut req = request(id, "rename", uri, at);
    req["params"]["newName"] = json!(name);
    req
}

#[test]
fn rename_uses_the_current_unicode_buffers_and_versions_without_touching_disk() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Eidos.toml"),
        "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\n[modules]\nMath='math.eidos'",
    )
    .unwrap();
    let url = |name: &str| {
        url::Url::from_file_path(root.join(name))
            .unwrap()
            .to_string()
    };
    let main = url("main.eidos");
    let math = url("math.eidos");
    let text = r#"main :: () => ("🌙add",Math.add(40),Math.add(1)); // add"#;
    let module = "pub add :: i32 -> i32 { (n) => n+2 }";
    fs::write(root.join("main.eidos"), "main :: () => 1;").unwrap();
    fs::write(root.join("math.eidos"), module).unwrap();
    let col = text[..text.find("add(40)").unwrap()].encode_utf16().count();
    let mut setup = init();
    setup["params"]["capabilities"]["workspace"]["workspaceEdit"]["documentChanges"] = json!(true);
    let replies = run(vec![
        setup,
        open(&main, text),
        request(1, "prepareRename", &main, col + 2),
        rename(2, &main, col, "offset"),
        request(3, "references", &main, col),
        stop(),
        exit(),
    ]);
    assert_eq!(
        response(&replies, 0)["capabilities"]["renameProvider"]["prepareProvider"],
        true
    );
    let prepared = response(&replies, 1);
    assert_eq!(prepared["placeholder"], "add");
    assert_eq!(prepared["range"]["start"]["character"], col);
    assert_eq!(prepared["range"]["end"]["character"], col + 3);
    let docs = response(&replies, 2)["documentChanges"].as_array().unwrap();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0]["textDocument"], json!({"uri":main,"version":1}));
    assert_eq!(docs[0]["edits"].as_array().unwrap().len(), 2);
    assert_eq!(docs[0]["edits"][0]["range"], prepared["range"]);
    assert_eq!(docs[1]["textDocument"], json!({"uri":math,"version":null}));
    assert_eq!(docs[1]["edits"][0]["newText"], "offset");
    assert_eq!(response(&replies, 3).as_array().unwrap().len(), 3);
    assert_eq!(fs::read_to_string(root.join("math.eidos")).unwrap(), module);
    assert_eq!(
        fs::read_to_string(root.join("main.eidos")).unwrap(),
        "main :: () => 1;"
    );
}

#[test]
fn local_rename_checks_binding_identity_in_both_directions() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("scope.eidos"))
        .unwrap()
        .to_string();
    let text = "main :: () { x := 2; y := 3; x+y }";
    let x = text.find('x').unwrap();
    let y = text.find('y').unwrap();
    let replies = run(vec![
        init(),
        open(&url, text),
        rename(1, &url, x, "number"),
        rename(2, &url, x, "y"),
        rename(3, &url, y, "x"),
        rename(4, &url, x, "foo.bar"),
        rename(5, &url, x, "if"),
        rename(6, &url, x, "_"),
        rename(7, &url, x, "x"),
        stop(),
        exit(),
    ]);
    let edits = response(&replies, 1)["changes"][&url].as_array().unwrap();
    assert_eq!(edits.len(), 2);
    assert_eq!(
        edits[1]["range"]["start"]["character"],
        text.rfind('x').unwrap()
    );
    for id in 2..=6 {
        let err = &replies.iter().find(|r| r["id"] == id).unwrap()["error"];
        assert!(err["message"].is_string(), "{id}: {replies:?}");
        if id <= 3 {
            assert!(err["message"].as_str().unwrap().contains("binding"));
        }
    }
    assert_eq!(response(&replies, 7), &Value::Null);
}

#[test]
fn rename_distinguishes_macro_binders_types_constructors_and_protocol_methods() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("names.eidos"))
        .unwrap()
        .to_string();
    let src = "Packet :: union { Packet(i32) } Extract :: protocol(a:Type) { read: a -> i32; } impl Extract(Packet) { read :: match { (Packet(n)) => n } } main :: () { x := 7; @collect{ x <- [x]; read(Packet(x)) } }";
    let positions = |word: &str| src.match_indices(word).map(|(i, _)| i).collect::<Vec<_>>();
    let packets = positions("Packet");
    let x = positions("x ")
        .into_iter()
        .filter(|i| src.as_bytes()[i - 1] == b' ')
        .collect::<Vec<_>>();
    let replies = run(vec![
        init(),
        open(&url, src),
        rename(1, &url, packets[0], "Message"),
        rename(2, &url, packets[1], "Wrap"),
        rename(3, &url, src.find("read").unwrap(), "extract"),
        rename(4, &url, x[1], "byte"),
        stop(),
        exit(),
    ]);
    let edits = |id| {
        response(&replies, id)["changes"][&url]
            .as_array()
            .unwrap()
            .iter()
            .map(|edit| edit["range"]["start"]["character"].as_u64().unwrap() as usize)
            .collect::<Vec<_>>()
    };
    assert_eq!(edits(1), [packets[0], packets[2]]);
    assert_eq!(edits(2), [packets[1], packets[3], packets[4]]);
    assert_eq!(edits(3), positions("read"));
    assert_eq!(edits(4), [x[1], src.rfind('x').unwrap()]);
}

#[test]
fn rename_respects_package_and_external_boundaries_and_requires_a_checked_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    fs::create_dir(dir.join("lib")).unwrap();
    let manifest = "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\n";
    fs::write(
        dir.join("Eidos.toml"),
        format!("{manifest}[dependencies]\nLib={{path='lib',version='1'}}"),
    )
    .unwrap();
    fs::write(
        dir.join("lib/Eidos.toml"),
        manifest.replace("'app'", "'lib'"),
    )
    .unwrap();
    fs::write(
        dir.join("lib/main.eidos"),
        "pub add :: i32 -> i32 { (x) => x+1 }",
    )
    .unwrap();
    let text =
        "@export pub addOne :: i32 -> i32 { (n) => Lib.add(n) } main :: () => trace(addOne(41));";
    fs::write(dir.join("main.eidos"), text).unwrap();
    let url = url::Url::from_file_path(dir.join("main.eidos"))
        .unwrap()
        .to_string();
    let bad = rpc(
        -1,
        "textDocument/didChange",
        json!({"textDocument":{"uri":url,"version":2},"contentChanges":[{"text":"main :: () => missing;"}]}),
    );
    let replies = run(vec![
        init(),
        open(&url, text),
        request(1, "prepareRename", &url, text.find("addOne").unwrap()),
        request(2, "prepareRename", &url, text.find("trace").unwrap()),
        request(3, "prepareRename", &url, text.find("add(n)").unwrap()),
        request(4, "prepareRename", &url, text.find("main").unwrap()),
        bad,
        request(5, "prepareRename", &url, 1),
        stop(),
        exit(),
    ]);
    assert_eq!(response(&replies, 4)["placeholder"], "main");
    for id in [1, 2, 3, 5] {
        assert!(response(&replies, id).is_null(), "{id}: {replies:?}");
    }
}

#[test]
fn references_and_rename_edit_a_shared_source_once_for_all_its_modules() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Eidos.toml"),
        "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\n[modules]\nA='same.eidos'\nB='same.eidos'",
    ).unwrap();
    let entry = "pub step :: i32 -> i32 { (x) => x+1 } main :: () => A.f(B.f(1));";
    let shared = "pub f :: i32 -> i32 { (x) => step(step(x)) }";
    fs::write(root.join("main.eidos"), entry).unwrap();
    fs::write(root.join("same.eidos"), shared).unwrap();
    let uri = |file: &str| {
        url::Url::from_file_path(root.join(file))
            .unwrap()
            .to_string()
    };
    let main = uri("main.eidos");
    let same = uri("same.eidos");
    let at = entry.find("step").unwrap();
    let mut setup = init();
    setup["params"]["capabilities"]["workspace"]["workspaceEdit"]["documentChanges"] = json!(true);
    let replies = run(vec![
        setup,
        open(&main, entry),
        request(1, "references", &main, at),
        rename(2, &main, at, "increment"),
        request(3, "prepareRename", &main, entry.find("f(B").unwrap()),
        stop(),
        exit(),
    ]);
    let edits = response(&replies, 2)["documentChanges"].as_array().unwrap();
    assert_eq!(edits.len(), 2, "{edits:?}");
    assert_eq!(edits[1]["textDocument"]["uri"], same);
    assert_eq!(edits[1]["edits"].as_array().unwrap().len(), 2);
    assert_eq!(response(&replies, 1).as_array().unwrap().len(), 3);
    assert_eq!(response(&replies, 3), &Value::Null);
}

fn signature_request(id: i32, url: &str, text: &str, prefix: &str) -> Value {
    let end = text.find(prefix).unwrap() + prefix.len();
    request(id, "signatureHelp", url, text[..end].encode_utf16().count())
}

#[test]
fn signature_help_tracks_applied_groups_nested_arguments_and_local_calls() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("签名.eidos"))
        .unwrap()
        .to_string();
    let text = r#"add :: i32 -> i32 -> i32 { (a,b) => a+b } main :: () { f:=add(3); ("🌙",add(1)(f(2)),add(f(3),4)) }"#;
    let mut setup = init();
    setup["params"]["capabilities"]["textDocument"]["signatureHelp"]["signatureInformation"]["parameterInformation"]
        ["labelOffsetSupport"] = json!(true);
    let replies = run(vec![
        setup,
        open(&url, text),
        signature_request(1, &url, text, "add(1)("),
        signature_request(2, &url, text, "f(2"),
        signature_request(3, &url, text, "add(f(3),"),
        signature_request(4, &url, text, "add(f(3),4)"),
        signature_request(5, &url, text, "add(1"),
        stop(),
        exit(),
    ]);
    assert_eq!(
        response(&replies, 0)["capabilities"]["signatureHelpProvider"]["triggerCharacters"],
        json!(["(", ","])
    );
    for id in [1, 3, 5] {
        let helper = response(&replies, id);
        assert_eq!(
            helper["activeParameter"],
            usize::from(id != 5),
            "{replies:#?}"
        );
        let signature = &helper["signatures"][0];
        assert_eq!(signature["label"], "add :: i32 -> i32 -> i32");
        assert_eq!(
            signature["parameters"],
            json!([{"label":[7,10]},{"label":[14,17]}])
        );
    }
    assert_eq!(
        response(&replies, 2)["signatures"][0]["label"],
        "f :: i32 -> i32"
    );
    assert!(response(&replies, 4).is_null());
}

#[test]
fn unfinished_calls_use_live_headers_and_preserve_effects_and_callback_types() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Eidos.toml"),
        "[package]\nname='app'\nversion='1.0.0'\nentry='main.eidos'\n[modules]\nApi='api.eidos'",
    )
    .unwrap();
    let url = |p: &str| url::Url::from_file_path(root.join(p)).unwrap().to_string();
    let main = url("main.eidos");
    let api = url("api.eidos");
    fs::write(
        root.join("api.eidos"),
        "pub combine :: bool -> bool { (x)=>x }",
    )
    .unwrap();
    let header = "pub combine :: (i32 -> i32) -> (Text, Array(i32)) -> i32 ->{IO} i32 { (f,_,x) => trace(f(x)) }";
    let text = r#"main :: () => Api.combine(x => x, ("字,)",[1,2]), get([1,2],"#;
    let replies = run(vec![
        init(),
        open(&api, header),
        open(&main, text),
        signature_request(1, &main, text, "[1,"),
        signature_request(2, &main, text, "[1,2]),"),
        signature_request(3, &main, text, "get([1,2],"),
        stop(),
        exit(),
    ]);
    for id in [1, 2] {
        let help = response(&replies, id);
        assert_eq!(help["activeParameter"], id, "{replies:#?}");
        let signature = &help["signatures"][0];
        assert_eq!(
            signature["label"],
            "Api.combine :: (i32 -> i32) -> (Text, Array(i32)) -> i32 ->{IO} i32"
        );
        assert_eq!(
            signature["parameters"],
            json!([{"label":"(i32 -> i32)"},{"label":"(Text, Array(i32))"},{"label":"i32"}])
        );
    }
    assert_eq!(response(&replies, 3)["activeParameter"], 1);
    assert_eq!(
        response(&replies, 3)["signatures"][0]["parameters"][1]["label"],
        "i32"
    );
}

#[test]
fn recovered_signature_help_never_publishes_an_invalid_document_as_checked() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("probe.eidos"))
        .unwrap()
        .to_string();
    let broken = "pair :: (x,y) => (x,y); main :: () => pair(1,";
    let fixed = "pair :: (x,y,z) => (z,x,y); main :: () => pair(1,2,true);";
    let replies = run(vec![
        init(),
        open(&url, broken),
        signature_request(1, &url, broken, "pair(1,"),
        request(2, "prepareRename", &url, 1),
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":url,"version":2},"contentChanges":[{"text":fixed}]}),
        ),
        signature_request(3, &url, fixed, "pair(1,2,"),
        stop(),
        exit(),
    ]);
    let label = |id| &response(&replies, id)["signatures"][0]["label"];
    assert_eq!(label(1), "pair :: a -> b -> (a, b)");
    assert_eq!(label(3), "pair :: a -> b -> c -> (c, a, b)");
    let reports = replies
        .iter()
        .filter(|m| m["method"] == "textDocument/publishDiagnostics")
        .collect::<Vec<_>>();
    assert_eq!(reports.len(), 2);
    assert!(
        !reports[0]["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(reports[1]["params"]["diagnostics"], json!([]));
    assert!(
        replies
            .iter()
            .any(|r| r["id"] == 2 && (r.get("error").is_some() || r["result"].is_null()))
    );
}

#[test]
fn method_receivers_units_and_trailing_commas_count_as_applied_arguments() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("calls.eidos"))
        .unwrap()
        .to_string();
    let text = "add :: i32 -> i32 -> i32 -> i32 { (a,b,c)=>a+b+c } start :: () -> i32 -> i32 { ((),x)=>x } main :: () { x:=1; (x.add(2)(3), add(1,)(2,3), start()(4), x.add()(2,3)) }";
    let replies = run(vec![
        init(),
        open(&url, text),
        signature_request(1, &url, text, "x.add(2)("),
        signature_request(2, &url, text, "add(1,)("),
        signature_request(3, &url, text, "start()("),
        signature_request(4, &url, text, "x.add()("),
        stop(),
        exit(),
    ]);
    for (id, index) in [(1, 2), (2, 1), (3, 1), (4, 1)] {
        assert_eq!(
            response(&replies, id)["activeParameter"],
            index,
            "{replies:#?}"
        );
    }
    assert!(
        !replies.iter().any(|v| v["params"]["diagnostics"]
            .as_array()
            .is_some_and(|d| !d.is_empty())),
        "{replies:?}"
    );
}

#[test]
fn unfinished_local_application_uses_the_binding_in_the_active_buffer() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("partial.eidos"))
        .unwrap()
        .to_string();
    let declarations =
        "step :: bool -> bool { (x)=>x } add :: i32 -> i32 -> i32 -> i32 { (x,y,z)=>x+y+z }";
    for (fragment, index) in [
        ("step(", 0),
        ("step(1,", 1),
        ("step() }", 0),
        ("step(1, }", 1),
    ] {
        let text = format!("{declarations} main :: () {{ step := add(3); {fragment}");
        let cursor = text.find("; step(").unwrap() + "; step(".len() + 2 * index;
        let replies = run(vec![
            init(),
            open(&url, &text),
            request(1, "signatureHelp", &url, cursor),
            stop(),
            exit(),
        ]);
        let help = response(&replies, 1);
        assert_eq!(help["activeParameter"], index, "{fragment}: {replies:#?}");
        assert_eq!(help["signatures"][0]["label"], "step :: i32 -> i32 -> i32");
    }
}
#[test]
fn incomplete_macro_groups_keep_expanded_bindings_but_cannot_authorize_renames() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("partial.eidos"))
        .unwrap()
        .to_string();
    for src in [
        "main :: () { x := 1; @collect{ x <- [x]; x <- range(x,3); x",
        "main :: () { x := 1; @collect{ x <- [x]; x <- range(x,3); x } }\nbroken :: (",
    ] {
        let x = src.match_indices('x').map(|(i, _)| i).collect::<Vec<_>>();
        let replies = run(vec![
            init(),
            open(&url, src),
            request(1, "definition", &url, x[5]),
            request(2, "definition", &url, x[4]),
            request(3, "references", &url, x[1]),
            request(4, "hover", &url, x[5]),
            request(5, "prepareRename", &url, x[5]),
            request(6, "completion", &url, x[5] + 1),
            stop(),
            exit(),
        ]);
        assert_eq!(
            response(&replies, 1)["range"]["start"]["character"],
            x[3],
            "{replies:?}"
        );
        assert_eq!(response(&replies, 2)["range"]["start"]["character"], x[1]);
        assert_eq!(response(&replies, 3).as_array().unwrap().len(), 2);
        assert_eq!(response(&replies, 4)["contents"]["value"], "x :: i32");
        assert!(response(&replies, 5).is_null());
        assert!(
            response(&replies, 6)
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v["label"] == "x" && v["detail"] == "i32")
        );
    }
}

#[test]
fn macro_completion_survives_an_unresolved_prefix_and_derived_names_lead_to_fields() {
    let tmp = tempfile::tempdir().unwrap();
    let uri = url::Url::from_file_path(tmp.path().join("names.eidos"))
        .unwrap()
        .to_string();
    let src = "main :: () { @collect{ item <- [1]; item + it";
    let replies = run(vec![
        init(),
        open(&uri, src),
        request(1, "completion", &uri, src.len()),
        request(2, "definition", &uri, src.rfind("item").unwrap()),
        stop(),
        exit(),
    ]);
    assert!(
        response(&replies, 1)
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["label"] == "item")
    );
    assert_eq!(
        response(&replies, 2)["range"]["start"]["character"],
        src.find("item").unwrap()
    );
    let src = "@derive(Accessors) Point :: union { Point(left: i32) } main :: () => Point.left(Point(42));";
    let replies = run(vec![
        init(),
        open(&uri, src),
        request(3, "definition", &uri, src.rfind("left").unwrap()),
        stop(),
        exit(),
    ]);
    assert_eq!(
        response(&replies, 3)["range"]["start"]["character"],
        src.find("left").unwrap()
    );
}

#[test]
fn incomplete_body_before_an_attribute_preserves_the_following_definition() {
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("input.eidos");
    let uri = url::Url::from_file_path(&file).unwrap().to_string();
    let source =
        "unfinished :: () {\n    x := 1;\n@noalloc\nanswer :: () => 42;\nmain :: () => answer();";
    fs::write(&file, source).unwrap();
    let replies = run(vec![
        init(),
        open(&uri, source),
        rpc(
            1,
            "textDocument/definition",
            json!({"textDocument":{"uri":uri},"position":{"line":4,"character":15}}),
        ),
        stop(),
        exit(),
    ]);
    assert_eq!(response(&replies, 1)["range"]["start"]["line"], 3);
    assert!(eidosc::check(source).is_err());
}

#[test]
fn editor_tree_semantics_and_repairs_use_the_live_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("editor.eidos");
    fs::write(&file, "main :: () { 0 }").unwrap();
    let url = url::Url::from_file_path(file).unwrap().to_string();
    let source =
        "// 🌙\r\nColor :: union { Red, Blue(i32) }\r\nid :: (x) => x;\r\nmain :: () { id(42) }";
    let broken = "main :: () { x := 1 // 🌙\r\n x";
    let range = json!({"start":{"line":0,"character":0},"end":{"line":3,"character":25}});
    let actions = |id, only: Value| {
        rpc(
            id,
            "textDocument/codeAction",
            json!({
                "textDocument":{"uri":url},"range":{"start":{"line":0,"character":0},"end":{"line":1,"character":2}},
                "context":{"diagnostics":[],"only":only}
            }),
        )
    };
    let replies = run(vec![
        rpc(
            0,
            "initialize",
            json!({"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":true}}}}),
        ),
        open(&url, source),
        rpc(1, "eidos/syntaxTree", json!({"textDocument":{"uri":url}})),
        request(2, "semanticTokens/full", &url, 0),
        rpc(
            3,
            "textDocument/inlayHint",
            json!({"textDocument":{"uri":url},"range":range}),
        ),
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":url,"version":2},"contentChanges":[{"text":broken}]}),
        ),
        actions(4, json!(["source.fixAll"])),
        actions(5, json!(["quickfix"])),
        rpc(6, "eidos/syntaxTree", json!({"textDocument":{"uri":url}})),
        stop(),
        exit(),
    ]);
    let tree = response(&replies, 1);
    assert_eq!(tree["errors"], 0);
    let nodes = tree["nodes"].as_array().unwrap();
    let blue = nodes.iter().find(|n| n["label"] == "Blue").unwrap();
    assert_eq!(blue["arity"], 1);
    assert_eq!(
        blue["start"],
        source[..source.find("Blue").unwrap()]
            .encode_utf16()
            .count()
    );
    assert_eq!(
        nodes[blue["parent"].as_u64().unwrap() as usize]["kind"],
        "Union"
    );
    assert!(
        nodes
            .iter()
            .any(|n| n["kind"] == "Call" && n["label"] == "id")
    );
    let data = response(&replies, 2)["data"].as_array().unwrap();
    assert_eq!(
        &data[..5],
        &[json!(1), json!(0), json!(5), json!(3), json!(1)]
    );
    assert!(
        response(&replies, 3)
            .as_array()
            .unwrap()
            .iter()
            .any(|h| h["position"]["line"] == 2)
    );
    let edit = &response(&replies, 4)[0]["edit"]["documentChanges"][0];
    assert_eq!(edit["textDocument"]["version"], 2);
    assert_eq!(
        edit["edits"][0]["newText"],
        "main :: () { x := 1; // 🌙\r\n x}"
    );
    assert_eq!(response(&replies, 5)[0]["kind"], "quickfix");
    assert_eq!(response(&replies, 6)["version"], 2);
    assert_ne!(response(&replies, 6)["errors"], 0);
}

#[test]
fn receiver_completion_and_non_automatic_repairs_are_scoped() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("editor.eidos");
    fs::write(&file, "").unwrap();
    let url = url::Url::from_file_path(file).unwrap().to_string();
    let source = "main :: () { values := [1]; values.ma";
    let actions = |id, kind: &str| {
        rpc(
            id,
            "textDocument/codeAction",
            json!({
                "textDocument":{"uri":url},"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":80}},
                "context":{"diagnostics":[],"only":[kind]}
            }),
        )
    };
    let change = |v, text: &str| {
        rpc(
            -1,
            "textDocument/didChange",
            json!({"textDocument":{"uri":url,"version":v},"contentChanges":[{"text":text}]}),
        )
    };
    let replies = run(vec![
        init(),
        open(&url, source),
        request(1, "completion", &url, source.len()),
        change(2, "Color :: union { Red Blue }"),
        actions(2, "quickfix"),
        actions(3, "source.fixAll"),
        change(3, "main := () { 1 }"),
        actions(4, "quickfix"),
        actions(5, "source.fixAll"),
        stop(),
        exit(),
    ]);
    assert!(
        response(&replies, 1)
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x["label"] == "map" && x["kind"] == 2)
    );
    assert_eq!(
        response(&replies, 2)[0]["edit"]["changes"][&url][0]["newText"],
        ","
    );
    assert_eq!(response(&replies, 3), &json!([]));
    assert_eq!(
        response(&replies, 4)[0]["edit"]["changes"][&url][0]["newText"],
        "::"
    );
    assert_eq!(response(&replies, 5), &json!([]));
}

#[test]
fn scalar_integer_hovers_and_completions_respect_type_positions() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("integers.eidos"))
        .unwrap()
        .to_string();
    let text = "read :: Text -> Result(Int.ParseError,u257) { (s) => Int.parse(s) } f :: i7 -> i7 { (u257) => u257 }";
    let ty = text.find("u257").unwrap();
    let call = text.find("parse(s)").unwrap();
    let local = text.rfind("u257").unwrap();
    let replies = run(vec![
        init(),
        open(&url, text),
        request(1, "hover", &url, ty + 1),
        request(2, "completion", &url, ty + 4),
        request(3, "hover", &url, call + 2),
        request(4, "hover", &url, local + 1),
        request(5, "completion", &url, call),
        stop(),
        exit(),
    ]);
    assert_eq!(
        response(&replies, 1)["contents"]["value"],
        "u257 :: Type (257-bit unsigned integer)"
    );
    assert!(
        response(&replies, 2)
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["label"] == "u257")
    );
    assert!(
        response(&replies, 3)["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("ScalarInteger(a)")
    );
    assert_eq!(response(&replies, 4)["contents"]["value"], "u257 :: i7");
    let names = response(&replies, 5).as_array().unwrap();
    for name in ["ParseError", "InvalidDigit", "parse", "fromBytesLE"] {
        assert!(names.iter().any(|v| v["label"] == name), "{names:?}");
    }
}

#[test]
fn completions_expose_public_numeric_apis_without_private_limbs() {
    let tmp = tempfile::tempdir().unwrap();
    let url = url::Url::from_file_path(tmp.path().join("numeric.eidos"))
        .unwrap()
        .to_string();
    for call in ["BigInt.zero()", "BigInt.z"] {
        let text = format!("main :: () => {call};");
        let replies = run(vec![
            init(),
            open(&url, &text),
            request(1, "completion", &url, text.find('.').unwrap() + 1),
            stop(),
            exit(),
        ]);
        let labels = response(&replies, 1)
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v["label"].as_str().unwrap())
            .collect::<Vec<_>>();
        for name in [
            "BigInt",
            "parse",
            "zero",
            "DivisionError",
            "DivisionByZero",
            "timesPowerOfTen",
        ] {
            assert!(labels.contains(&name), "{name}: {labels:?}");
        }
        for name in ["Parts", "limb", "scale", "readDigits"] {
            assert!(!labels.contains(&name), "{name}: {labels:?}");
        }
    }
}
