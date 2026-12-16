//! Time a statically linked harness inside a Linux container.
//! Process and Docker startup are outside the measured interval.
use super::*;

const IMAGE: &str = "rust:1.83-bookworm";

pub(super) struct Linux {
    arch: &'static str,
    pub triple: String,
    image_id: String,
}

impl Linux {
    pub fn detect(settings: &Settings) -> Result<Self> {
        let engine = settings.tool("docker", &["version", "--format", "{{.Server.Arch}}"])?;
        let arch = match engine.trim() {
            "amd64" => "x86_64",
            "arm64" => "aarch64",
            other => return Err(format!("unsupported Docker architecture {other}").into()),
        };
        let image_id = settings
            .tool(
                "docker",
                &["image", "inspect", "--format", "{{.Id}}", IMAGE],
            )?
            .trim()
            .to_owned();
        let linux = Self {
            arch,
            triple: format!("{arch}-unknown-linux-musl"),
            image_id,
        };
        linux.metadata(settings)?;
        Ok(linux)
    }

    fn metadata(&self, settings: &Settings) -> Result<()> {
        let kernel = settings.invoke(self.command(settings)?.args(["uname", "-smr"]))?;
        if kernel.split_whitespace().last() != Some(self.arch) {
            return Err(format!(
                "engine and guest architectures differ: {} {kernel}",
                self.arch
            )
            .into());
        }
        let info = settings.invoke(self.command(settings)?.args(["cat", "/proc/cpuinfo"]))?;
        let cpu = info
            .split("\n\n")
            .next()
            .filter(|s| !s.trim().is_empty())
            .ok_or("missing guest CPU description")?;
        let mut metadata = settings.identity()?;
        metadata["elements"] = json!(settings.n);
        metadata["toolchains"]["zig"] = json!(settings.tool("zig", &["version"])?.trim());
        metadata["guest"] = json!({"target":self.triple,"kernel":kernel.trim(),"processor":cpu,"image":IMAGE,"id":self.image_id});
        fs::write(
            settings.dir.join("metadata.json"),
            serde_json::to_vec_pretty(&metadata)?,
        )?;
        Ok(())
    }

    pub fn command(&self, settings: &Settings) -> Result<Command> {
        let dir = std::path::absolute(&settings.dir)?;
        let mut cmd = Command::new("docker");
        cmd.args([
            "run",
            "--rm",
            "--pull=never",
            "--network",
            "none",
            "--read-only",
            "-v",
            &format!("{}:/case:ro", dir.display()),
            "-w",
            "/case",
            "-e",
            &format!("EIDOS_BENCH_WARMUP={}", settings.warm),
            "-e",
            &format!("EIDOS_BENCH_REPEATS={}", settings.count),
            &self.image_id,
        ]);
        Ok(cmd)
    }

    pub fn linker(&self) -> Command {
        let mut cmd = Command::new("zig");
        cmd.args([
            "cc",
            "-target",
            &format!("{}-linux-musl", self.arch),
            "-static",
        ]);
        cmd
    }
}
