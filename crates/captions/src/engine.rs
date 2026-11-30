//! whisper.cpp. Runs in a process of its own; see the crate's first page.

use std::io::{Read, Write};
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use screenforge_core::threads::{self, Role, Topology};
use whisper_rs::{
    DtwMode, DtwModelPreset, DtwParameters, FullParams, SamplingStrategy, WhisperContext,
    WhisperContextParameters,
};

use crate::protocol::{Event, Segment, Token};

pub struct Options<'a> {
    pub model: &'a Path,
    pub language: Option<&'a str>,
    pub cpu: bool,
}

/// Samples on stdin, events on stdout.
pub fn run(options: &Options) -> Result<()> {
    let mut bytes = Vec::new();
    std::io::stdin().lock().read_to_end(&mut bytes)?;
    let samples: Vec<f32> = bytes
        .as_chunks()
        .0
        .iter()
        .map(|part| f32::from_le_bytes(*part))
        .collect();
    drop(bytes);
    let topology = Topology::detect();
    let cores = topology.cpus_for(Role::Realtime).len().max(1);
    let device = device(options.cpu);
    let cpu = device.is_none();
    if cpu {
        // Its threads wait for each other, so one on a slow core holds back the rest. They inherit
        // this thread's cores.
        threads::settle(&topology, Role::Realtime);
    }
    // whisper.cpp says a great deal. With no listener installed this drops all of it.
    whisper_rs::install_logging_hooks();

    let mut setup = WhisperContextParameters::default();
    setup.use_gpu(!cpu).flash_attn(false);
    setup.dtw_parameters(DtwParameters {
        mode: alignment(options.model),
        ..Default::default()
    });
    let context = WhisperContext::new_with_params(options.model, setup)
        .map_err(|error| anyhow!("the caption model could not be loaded: {error}"))?;
    let mut state = context
        .create_state()
        .map_err(|error| anyhow!("the caption engine could not start: {error}"))?;
    tell(&Event::Ready {
        device: device.unwrap_or_else(|| format!("CPU, {cores} threads")),
    })?;

    let mut plan = FullParams::new(SamplingStrategy::BeamSearch {
        beam_size: 5,
        patience: -1.0,
    });
    plan.set_language(options.language.or(Some("auto")));
    plan.set_token_timestamps(true);
    // "(music)", "[applause]" and the like.
    plan.set_suppress_nst(true);
    plan.set_print_special(false);
    plan.set_print_progress(false);
    plan.set_print_realtime(false);
    plan.set_print_timestamps(false);
    plan.set_n_threads(if cpu { cores as i32 } else { 4 });
    plan.set_progress_callback_safe(|percent: i32| {
        // The reader going away ends this process soon enough.
        let _ = tell(&Event::Progress {
            value: percent.clamp(0, 100) as f32 / 100.0,
        });
    });
    state
        .full(plan, &samples)
        .map_err(|error| anyhow!("the recording could not be captioned: {error}"))?;

    let end_of_text = context.token_eot();
    let seconds = |centiseconds: i64| centiseconds as f64 / 100.0;
    for segment in state.as_iter() {
        let mut tokens = Vec::new();
        for index in 0..segment.n_tokens() {
            let token = segment.get_token(index).context("a token is missing")?;
            let data = token.token_data();
            // Those after it are marks, not text.
            if data.id >= end_of_text {
                continue;
            }
            // Alignment fails on rare stretches; the engine's guess is there then.
            let end = if data.t_dtw >= 0 { data.t_dtw } else { data.t1 };
            tokens.push(Token {
                bytes: token
                    .to_bytes()
                    .map_err(|error| anyhow!("{error}"))?
                    .to_vec(),
                end: seconds(end),
            });
        }
        tell(&Event::Segment(Segment {
            start: seconds(segment.start_timestamp()),
            end: seconds(segment.end_timestamp()),
            tokens,
        }))?;
    }
    tell(&Event::Done {
        language: whisper_rs::get_lang_str(state.full_lang_id_from_state())
            .unwrap_or("en")
            .to_owned(),
    })
}

fn tell(event: &Event) -> Result<()> {
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    let mut out = std::io::stdout().lock();
    out.write_all(&line)?;
    out.flush()?;
    Ok(())
}

/// The GPU it will run on, the first one. None for the CPU.
fn device(cpu: bool) -> Option<String> {
    if cpu {
        return None;
    }
    #[cfg(feature = "vulkan")]
    return whisper_rs::vulkan::list_devices()
        .into_iter()
        .next()
        .map(|device| device.name);
    #[cfg(not(feature = "vulkan"))]
    None
}

/// Which of a model's attention heads follow the sound, by its name.
fn alignment(model: &Path) -> DtwMode<'static> {
    let name = model
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let preset = match name.trim_start_matches("ggml-").split(['-', '.']).next() {
        Some("tiny") => DtwModelPreset::Tiny,
        Some("base") => DtwModelPreset::Base,
        Some("small") => DtwModelPreset::Small,
        Some("medium") => DtwModelPreset::Medium,
        _ => return DtwMode::None,
    };
    DtwMode::ModelPreset {
        model_preset: preset,
    }
}
