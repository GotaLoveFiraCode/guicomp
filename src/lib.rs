// use nih_plug::{prelude::*, util::db_to_gain};
// use core::f64;
use core::f64;
use nih_plug::prelude::*;
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

const DEFAULT_COMPRES: f32 = 0.00;
const DEFAULT_MIX: f32 = 1.00;

#[derive(Params)]
struct CompParams {
    #[id = "compres"]
    pub compres: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,
}

impl Default for CompParams {
    fn default() -> Self {
        Self {
            compres: FloatParam::new(
                "Compres",
                DEFAULT_COMPRES,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_step_size(0.001)
            .with_smoother(SmoothingStyle::Linear(5.0)),

            mix: FloatParam::new(
                "Wet/Dry",
                DEFAULT_MIX,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_step_size(0.01)
            .with_smoother(SmoothingStyle::Linear(5.0)),
        }
    }
}

struct Pressure6GUI {
    params: Arc<CompParams>,

    // persistent state
    mu_comp: f64, // derived compression multiplier (0..1)
    mu_spd: f64,  // speed / responsiveness control

    // sample-rate dependent scaling
    overall_scale: f64,
}

impl Default for Pressure6GUI {
    fn default() -> Self {
        Self {
            params: Arc::new(CompParams::default()),

            mu_comp: 1.0,
            mu_spd: 100.0,

            overall_scale: 1.0,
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
    const HARD_REALTIME_ONLY: bool = false;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    // ??
    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl InitContext<Self>,
    ) -> bool {
        // store the sample-rate scaling used by Airwindows code
        self.overall_scale = buffer_config.sample_rate as f64 / 44100.0;

        // initialize state to sensible values
        self.mu_comp = 1.0;
        self.mu_spd = 100.0;

        true
    }

    fn reset(&mut self) {
        // reset persistent state
        self.mu_comp = 1.0;
        self.mu_spd = 100.0;
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        _context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let compres_val = self.params.compres.smoothed.next() as f64; // A in [0..1]
        let mix_val = self.params.mix.smoothed.next() as f64; // B in [0..1]

        // compute internal constants (like original code)
        let threshold = 1.0 - (compres_val * 0.9).powi(3); // amplitude threshold (0.27..1.0)
        // adj_spd approximates the internal 'adjSpd' used to scale responsiveness:
        let adj_spd = ((compres_val * 92.0) + 92.0) * self.overall_scale;

        nih_log!("==> threshold: {threshold}.");

        // map mix to the original code's approximate wet/dry handling
        let wet_mult = mix_val * 0.9;
        let dry_mult = 1.0 - (wet_mult * 1.1);

        for mut channels in buffer.iter_samples() {
            let mut env: f64 = 0.0;

            // iterates over the two samples from the respective stereo channels,
            // and chooses the larger one.
            for sample in channels.iter_mut() {
                let s = (*sample as f64).abs();
                if s > env {
                    env = s
                }
            }

            nih_log!("==> env: {env}.");

            let mut input_sample = env;
            input_sample *= self.mu_comp / threshold;

            if input_sample.abs() > threshold {
                self.mu_comp *= self.mu_spd;
                if threshold / input_sample.abs() < threshold {
                    self.mu_comp += threshold * input_sample.abs();
                } else {
                    self.mu_comp -= threshold / input_sample.abs();
                }
                self.mu_comp /= self.mu_spd;
            } else {
                self.mu_comp *= self.mu_spd * self.mu_spd;
                self.mu_comp += (1.1 + threshold) - input_sample.abs();
                self.mu_comp /= self.mu_spd * self.mu_spd;
            }

            // clamp muComp between threshold and 1.0
            self.mu_comp = self.mu_comp.clamp(threshold, 1.0);

            // apply square as in original Airwindows
            let applied_mu_comp = self.mu_comp * self.mu_comp;

            nih_log!("==> mu_comp: {applied_mu_comp}.");

            // update both L and R
            for sample in channels {
                // apply stereo-linked gain.
                let s = *sample as f64;
                let proc = s * applied_mu_comp;

                // soft clip the processed (wet) signal similar to Airwindows:
                // clamp to ±PI/2 then sin() -> smooth soft-clip
                let wet = (proc * wet_mult).clamp(-FRAC_PI_2, FRAC_PI_2).sin();

                // final wet/dry mix (using same dry handling as original code)
                *sample = ((s * dry_mult) + (wet * wet_mult)) as f32;
            }

            self.mu_spd = (((self.mu_spd * (self.mu_spd - 1.0)) + (input_sample.abs() * adj_spd))
                / self.mu_spd)
                .clamp(adj_spd, adj_spd * 2.0);
        }

        ProcessStatus::Normal
    }

    fn deactivate(&mut self) {}
}

impl ClapPlugin for Pressure6GUI {
    const CLAP_ID: &'static str = "com.example.pressure6";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("The Airwindows “Pressure6” plugin in Rust.");
    const CLAP_MANUAL_URL: Option<&'static str> = Some("https://www.airwindows.com/pressure6/");
    const CLAP_SUPPORT_URL: Option<&'static str> = Some("https://www.airwindows.com/pressure6/");
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
        ClapFeature::Mono,
        ClapFeature::Compressor,
        ClapFeature::Mixing,
    ];
}

nih_export_clap!(Pressure6GUI);
