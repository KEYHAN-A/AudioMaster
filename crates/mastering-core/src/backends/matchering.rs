use anyhow::{Context, Result};
use tokio::process::Command;
use tracing::{debug, info};

use super::{BackendOutput, MasteringOptions};
use crate::config::Config;

#[derive(Debug, Clone)]
pub struct MatcheringBackend {
    python_path: String,
    scripts_dir: std::path::PathBuf,
}

impl MatcheringBackend {
    pub fn new(config: &Config) -> Self {
        Self {
            python_path: config.backends.matchering.python_path.clone(),
            scripts_dir: Config::python_scripts_dir(),
        }
    }

    pub async fn process(&self, opts: &MasteringOptions) -> Result<BackendOutput> {
        anyhow::ensure!(
            !opts.no_limiter,
            "The Matchering compatibility backend cannot guarantee limiter-free processing"
        );
        let reference = opts
            .reference_path
            .as_ref()
            .context("Matchering backend requires a reference track (--reference)")?;

        let script = self.scripts_dir.join("matchering_bridge.py");
        anyhow::ensure!(
            script.exists(),
            "Matchering bridge script not found at: {}",
            script.display()
        );

        info!(
            "Running Matchering: target={}, reference={}",
            opts.input_path.display(),
            reference.display()
        );

        let request = serde_json::json!({
            "target": opts.input_path.to_string_lossy(),
            "reference": reference.to_string_lossy(),
            "output": opts.output_path.to_string_lossy(),
            "bit_depth": opts.bit_depth,
            "no_limiter": opts.no_limiter,
            "target_lufs": opts.target_lufs,
            "true_peak_ceiling": matchering_ceiling(opts.delivery_format),
        });

        let output = Command::new(&self.python_path)
            .arg(&script)
            .arg(request.to_string())
            .output()
            .await
            .with_context(|| {
                format!(
                    "Failed to run matchering bridge script. Is Python installed at '{}'?",
                    self.python_path
                )
            })?;

        debug!(
            "Matchering stdout: {}",
            String::from_utf8_lossy(&output.stdout)
        );

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!(
                "Matchering failed: {}\n{stderr}",
                String::from_utf8_lossy(&output.stdout)
            );
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let response: serde_json::Value = serde_json::from_str(stdout.trim())
            .with_context(|| format!("Parsing matchering output: {stdout}"))?;

        let result_path = response["output"]
            .as_str()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| opts.output_path.clone());

        let message = response["message"]
            .as_str()
            .unwrap_or("Matchering completed successfully")
            .to_string();

        opts.control.check_cancelled()?;
        let warnings = response["warnings"]
            .as_array()
            .context("Matchering bridge did not return loudness verification warnings")?
            .iter()
            .map(|value| {
                value
                    .as_str()
                    .map(str::to_owned)
                    .context("Invalid Matchering warning")
            })
            .collect::<Result<Vec<_>>>()?;

        Ok(BackendOutput {
            output_path: result_path,
            params_applied: None,
            backend_name: "matchering".into(),
            message,
            warnings,
        })
    }

    pub async fn check_available(&self) -> Result<bool> {
        let script = self.scripts_dir.join("matchering_bridge.py");
        if !script.exists() {
            return Ok(false);
        }

        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            Command::new(&self.python_path)
                .arg("-c")
                .arg("import matchering; print('ok')")
                .kill_on_drop(true)
                .output(),
        )
        .await;
        if !matches!(result, Ok(Ok(output)) if output.status.success()) {
            return Ok(false);
        }

        // Probe the actual filters used by the bridge, not just the executable.
        let result = tokio::time::timeout(
            std::time::Duration::from_secs(10),
            Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "anullsrc=r=44100:cl=stereo",
                    "-t",
                    "1",
                    "-af",
                    "volume=0dB,loudnorm=I=-14:TP=-1:LRA=7",
                    "-f",
                    "null",
                    "-",
                ])
                .kill_on_drop(true)
                .output(),
        )
        .await;
        anyhow::ensure!(
            matches!(result, Ok(Ok(output)) if output.status.success()),
            "Matchering requires FFmpeg with volume and loudnorm filters available on PATH"
        );
        Ok(true)
    }
}

/// Extra codec headroom reduces overshoot on lossy delivery.
pub(crate) fn matchering_ceiling(format: crate::types::AudioFormat) -> f64 {
    match format {
        crate::types::AudioFormat::Mp3 | crate::types::AudioFormat::Aac => -2.0,
        _ => -1.0,
    }
}
