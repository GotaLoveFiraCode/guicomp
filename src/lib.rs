// use nih_plug::{prelude::*, util::db_to_gain};
use nih_plug::prelude::*;
use std::sync::Arc;

struct Pressure6GUI {
    params: Arc<CompParams>,
}

#[derive(Params)]
struct CompParams {
    #[id = "threshold"]
    pub threshold: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
}

impl Default for Pressure6GUI {
    fn default() -> Self {
        Self {
            params: Arc::new(CompParams::default()),
        }
    }
}

impl Default for CompParams {
    fn default() -> Self {
        Self {
            threshold: FloatParam::new("Threshold", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_step_size(0.01)
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_unit(" compression"),
            mix: FloatParam::new("Wet/Dry", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_step_size(0.01)
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_unit(" mix"),
        }
    }
}

impl Plugin for Pressure6GUI {
    const NAME: &'static str = "Pressure6GUI";
    const VENDOR: &'static str = "Ubercomplicated";
    const URL: &'static str = "https://example.com/";
    const EMAIL: &'static str = "example@example.com";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[],
            aux_output_ports: &[],
            names: PortNames::const_default(),
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::None;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::None;
    // is this ↓ right?
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;
    const HARD_REALTIME_ONLY: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    // ??
    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        _buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        true
    }

    // ??
    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        // just gain for now
        for channel_samples in buffer.iter_samples() {
            let threshold = self.params.threshold.smoothed.next();
            let mix = self.params.mix.smoothed.next();

            for sample in channel_samples {
                *sample *= threshold * (mix / 100.0);
            }
        }

        ProcessStatus::Normal
    }

    fn reset(&mut self) {}

    fn deactivate(&mut self) {}
}

impl ClapPlugin for Pressure6GUI {
    const CLAP_ID: &'static str = "example.com";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("The Airwindows “Pressure6” plugin in Rust.");
    const CLAP_MANUAL_URL: Option<&'static str> = Some("https://www.airwindows.com/pressure6/");
    const CLAP_SUPPORT_URL: Option<&'static str> = Some("https://www.airwindows.com/pressure6/");
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
        ClapFeature::Mono,
        ClapFeature::Utility,
        ClapFeature::Compressor,
        ClapFeature::Mixing,
        ClapFeature::Mastering,
    ];
}

nih_export_clap!(Pressure6GUI);
