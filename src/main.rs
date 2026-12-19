//! Deprecated Rust seed CLI. The maintained entry point is compiler/src/main.eidos.
use eidosc::{Build, Emit, LlvmOptions, Project, Sanitizer};
use std::{
    env,
    path::PathBuf,
    process::{Command, ExitCode},
};
const HELP: &str =
    "eidosc check|expand|type|ir|interpret|run|build|emit|deps|lock FILE_OR_PROJECT [options] [-- args...]
eidosc package PROJECT -o REGISTRY_DIRECTORY [--offline]
eidosc fmt FILE_OR_PROJECT [--check|--stdout]
eidosc lsp
  Deprecated Rust seed compiler. Use the standalone Eidos SDK for new builds.
  --offline           use cached registry data only
  --locked            verify package versions and content digests
  --cache-dir DIR     reuse verified LLVM objects in DIR
  --no-cache          disable object caching
  --cache-stats       report LLVM cache hits and misses
  --entry NAME        entry function or type query (default main)
  --emit rust|llvm|asm|obj|lib|exe
  --backend llvm|rust  direct LLVM (default) or Rust source backend
  --target TRIPLE      cross-compile with the direct LLVM backend
  --freestanding       use host allocation, termination and byte output hooks
  --standalone         link a Windows or Linux executable without a C runtime
  -o PATH             output path
  --native            tune code for the host
  --memory-report     report static ownership and environment decisions on stderr
  --vector-report     report LLVM loop vectorization decisions on stderr
  --scalar            disable LLVM loop and SLP vectorization
  --specialization-budget N   dedicated generic instances per definition
  --no-node-reuse     disable reuse of recursive constructor storage
  -g, --debug         emit native source locations and variable layouts
  --sanitize address|thread  instrument LLVM functions with one sanitizer
  --link FILE         pass an object file to the linker";
fn format_project(project: Project, args: Vec<String>) -> Result<ExitCode, String> {
    let check = match args.as_slice() {
        [] => false,
        [arg] if arg == "--check" => true,
        [arg] if arg == "--stdout" => {
            print!("{}", project.format_entry()?);
            return Ok(ExitCode::SUCCESS);
        }
        _ => return Err(HELP.into()),
    };
    let changed = project.format(!check)?;
    for path in &changed {
        println!("{}", path.display());
    }
    Ok(if check && !changed.is_empty() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}
fn main() -> ExitCode {
    match execute() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}
fn execute() -> Result<ExitCode, String> {
    let mut args = env::args().skip(1);
    let action = args.next().unwrap_or_default();
    if matches!(action.as_str(), "" | "--help" | "-h") {
        println!("{HELP}");
        return Ok(ExitCode::SUCCESS);
    }
    if action == "--version" {
        println!("eidosc {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    if action == "lsp" && args.next().is_none() {
        return eidosc::lsp::serve(std::io::stdin().lock(), std::io::stdout())
            .map(|ok| {
                if ok {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::FAILURE
                }
            })
            .map_err(|e| e.to_string());
    }
    if !matches!(
        action.as_str(),
        "build"
            | "package"
            | "fmt"
            | "expand"
            | "interpret"
            | "run"
            | "emit"
            | "type"
            | "ir"
            | "check"
            | "deps"
            | "lock"
    ) {
        return Err(HELP.into());
    }
    let input = args.next().ok_or(HELP)?;
    let mut args = args.collect::<Vec<_>>();
    let offline = args
        .iter()
        .take_while(|s| s.as_str() != "--")
        .position(|s| s == "--offline");
    if let Some(i) = offline {
        args.remove(i);
    }
    let mut args = args.into_iter();
    let project = if offline.is_some() {
        Project::offline(&input, action == "lock")?
    } else if action == "lock" {
        Project::for_update(&input)?
    } else {
        Project::open(&input)?
    };
    if action == "package" {
        let (Some(flag), Some(dir), None) = (args.next(), args.next(), args.next()) else {
            return Err(HELP.into());
        };
        if flag != "-o" {
            return Err(HELP.into());
        }
        project.analyze().map_err(|e| project.render(&e))?;
        println!("{}", project.package_to(dir)?.display());
        return Ok(ExitCode::SUCCESS);
    }
    if action == "fmt" {
        return format_project(project, args.collect());
    }
    let path = project.entry_path();
    let mut locked = false;
    let mut cache = project.default_cache();
    let mut stats = false;
    let mut entry = None;
    let mut output = None;
    let mut emit = if action == "emit" {
        Emit::Llvm
    } else {
        Emit::Exe
    };
    let mut native_cpu = false;
    let mut backend = None;
    let mut target = None;
    let mut freestanding = false;
    let mut standalone = false;
    let mut scalar = false;
    let mut vector_report = false;
    let mut memory_report = false;
    let mut budget = None;
    let mut reuse = true;
    let mut sanitize = None;
    let mut debug = false;
    let mut links = vec![];
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--locked" => locked = true,
            "--cache-dir" => cache = Some(PathBuf::from(args.next().ok_or(HELP)?)),
            "--no-cache" => cache = None,
            "--cache-stats" => stats = true,
            "--entry" => entry = Some(args.next().ok_or(HELP)?),
            "--native" => native_cpu = true,
            "--backend" => {
                backend = match args.next().as_deref() {
                    Some("llvm") => Some(true),
                    Some("rust") => Some(false),
                    _ => return Err(HELP.into()),
                }
            }
            "--target" => target = Some(args.next().ok_or(HELP)?),
            "--freestanding" => freestanding = true,
            "--standalone" => standalone = true,
            "--scalar" => scalar = true,
            "--vector-report" => vector_report = true,
            "--memory-report" => memory_report = true,
            "--specialization-budget" => {
                budget = Some(
                    args.next()
                        .ok_or(HELP)?
                        .parse::<usize>()
                        .map_err(|_| "--specialization-budget expects a nonnegative integer")?,
                )
            }
            "--no-node-reuse" => reuse = false,
            "-g" | "--debug" => debug = true,
            "--sanitize" => {
                let mode = match args.next().as_deref() {
                    Some("address") => Sanitizer::Address,
                    Some("thread") => Sanitizer::Thread,
                    _ => return Err("--sanitize expects address or thread".into()),
                };
                if sanitize.replace(mode).is_some_and(|old| old != mode) {
                    return Err("address and thread sanitizers cannot be combined".into());
                }
            }
            "--link" => links.push(PathBuf::from(args.next().ok_or(HELP)?)),
            "--emit" => {
                emit = match args.next().as_deref() {
                    Some("llvm") => Emit::Llvm,
                    Some("rust") => Emit::Rust,
                    Some("asm") => Emit::Assembly,
                    Some("obj") => Emit::Object,
                    Some("lib") => Emit::Library,
                    Some("exe") => Emit::Exe,
                    _ => return Err(HELP.into()),
                }
            }
            "-o" => output = Some(PathBuf::from(args.next().ok_or(HELP)?)),
            "--" => break,
            _ => return Err(format!("unknown argument {arg}\n{HELP}")),
        }
    }
    if (vector_report || memory_report)
        && (!matches!(action.as_str(), "build" | "run" | "emit")
            || backend == Some(false)
            || emit == Emit::Rust)
    {
        let option = if vector_report {
            "--vector-report"
        } else {
            "--memory-report"
        };
        return Err(format!(
            "{option} requires build, run or emit with the LLVM backend"
        ));
    }
    if standalone
        && (!matches!(action.as_str(), "build" | "run")
            || emit != Emit::Exe
            || backend == Some(false)
            || freestanding
            || sanitize.is_some())
    {
        return Err(
            "--standalone requires an LLVM executable without --freestanding or sanitizers".into(),
        );
    }
    let default_entry = entry.is_none();
    let entry = entry.as_deref().unwrap_or("main");
    if locked {
        project.verify_lock()?;
    }
    if action == "deps" {
        print!("{}", project.dependencies());
        return Ok(ExitCode::SUCCESS);
    }
    let render = |e: eidosc::Error| project.render(&e);
    let mut program = project.analyze().map_err(render)?;
    if !reuse {
        program.disable_node_reuse().map_err(render)?
    }
    if action == "lock" {
        println!("{}", project.write_lock()?.display());
        return Ok(ExitCode::SUCCESS);
    }
    for warning in program.warnings() {
        eprintln!("{}", project.render(warning))
    }
    if action == "ir" {
        print!("{}", program.ir());
        return Ok(ExitCode::SUCCESS);
    }
    if action == "expand" {
        print!("{}", program.expanded());
        return Ok(ExitCode::SUCCESS);
    }
    if action == "interpret" {
        let (output, status) = program
            .interpret_with_status(entry, &args.collect::<Vec<_>>())
            .map_err(render)?;
        print!("{output}");
        return Ok(ExitCode::from(status));
    }
    if action == "check" {
        return Ok(ExitCode::SUCCESS);
    }
    if action == "type" {
        println!("{}", program.signature(entry).map_err(render)?);
        return Ok(ExitCode::SUCCESS);
    }
    let run = action == "run";
    if run && emit != Emit::Exe {
        return Err("run requires executable output".into());
    }
    let root = match emit {
        Emit::Library | Emit::Object if default_entry => None,
        Emit::Rust | Emit::Assembly | Emit::Llvm
            if default_entry && program.signature(entry).is_err() =>
        {
            None
        }
        _ => Some(entry),
    };
    let direct = backend.unwrap_or(emit != Emit::Rust);
    if !direct && !reuse {
        return Err("--no-node-reuse requires --backend llvm".into());
    }
    if debug && !direct {
        return Err("debug information requires --backend llvm".into());
    }
    if sanitize.is_some() && !direct {
        return Err("--sanitize requires --backend llvm".into());
    }
    if target.is_some() && !direct {
        return Err("--target requires --backend llvm".into());
    }
    if freestanding && !direct {
        return Err("--freestanding requires --backend llvm".into());
    }
    if budget.is_some() && !direct {
        return Err("--specialization-budget requires --backend llvm".into());
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let output = if run {
        dir.path().join("run").with_extension(emit.extension())
    } else {
        output.unwrap_or_else(|| path.with_extension(emit.extension()))
    };
    if project.protects(&output) {
        return Err("refusing to overwrite source".into());
    }
    let build = Build {
        emit,
        output: output.clone(),
        native_cpu,
        links,
        scalar,
    };
    if direct {
        let mut options = LlvmOptions {
            target: target.as_deref(),
            freestanding,
            standalone,
            debug_sources: debug.then_some(&project),
            remark_sources: vector_report.then_some(&project),
            memory_sources: memory_report.then_some(&project),
            ..Default::default()
        };
        if let Some(limit) = budget {
            options.specialization_budget = limit;
        }
        let mut unit = program.compile_llvm_with(root, options).map_err(render)?;
        if build
            .debug_symbols(&unit)
            .is_some_and(|p| project.protects(&p))
        {
            return Err("refusing to overwrite a project input with debug symbols".into());
        }
        if let Some(mode) = sanitize {
            unit.sanitize(mode)?;
        }
        if memory_report {
            eprint!("{}", unit.memory_report);
        }
        let status = match cache {
            _ if vector_report => {
                eprint!("{}", build.write_llvm_with_vector_report(&unit)?);
                "disabled for --vector-report"
            }
            Some(dir) => {
                if build.write_llvm_cached(&unit, &dir)? {
                    "hit"
                } else {
                    "miss"
                }
            }
            None => {
                build.write_llvm(&unit)?;
                "disabled"
            }
        };
        if stats {
            eprintln!("LLVM cache {status}");
        }
    } else {
        let unit = program.compile(root).map_err(render)?;
        build.write(&unit)?;
    }
    if run {
        let status = Command::new(output)
            .args(args)
            .status()
            .map_err(|e| e.to_string())?;
        return Ok(ExitCode::from(status.code().unwrap_or(1) as u8));
    }
    println!("{}", output.display());
    Ok(ExitCode::SUCCESS)
}
