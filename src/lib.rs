// use nih_plug::{prelude::*, util::db_to_gain};
// use core::f64;
use core::f64;
use nih_plug::prelude::*;
use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use nih_plug_egui::{
    EguiState, create_egui_editor,
    egui::{self, Vec2},
    resizable_window::ResizableWindow,
    widgets,
};

const DEFAULT_COMPRES: f32 = 0.00;
const DEFAULT_MIX: f32 = 1.00;
const PEAK_METER_DECAY_MS: f64 = 300.0;

struct Pressure6GUI {
    params: Arc<CompParams>,

    // persistent state
    mu_comp: f64, // derived compression multiplier (0..1)
    mu_spd: f64,  // speed / responsiveness control

    // sample-rate dependent scaling
    overall_scale: f64,

    peak_meter_decay_weight: f32,
    dry_peak_meter: Arc<AtomicF32>,
    wet_peak_meter: Arc<AtomicF32>,
    comp_meter: Arc<AtomicF32>,
}

#[derive(Params)]
struct CompParams {
    #[persist = "editor-state"]
    editor_state: Arc<EguiState>,

    #[id = "compres"]
    pub compres: FloatParam,

    #[id = "mix"]
    pub mix: FloatParam,
}

impl Default for Pressure6GUI {
    fn default() -> Self {
        Self {
            params: Arc::new(CompParams::default()),

            mu_comp: 1.0,
            mu_spd: 100.0,

            overall_scale: 1.0,

            peak_meter_decay_weight: 1.0,
            wet_peak_meter: Arc::new(AtomicF32::new(util::MINUS_INFINITY_DB)),
            dry_peak_meter: Arc::new(AtomicF32::new(util::MINUS_INFINITY_DB)),
            comp_meter: Arc::new(AtomicF32::new(0.0)),
        }
    }
}

impl Default for CompParams {
    fn default() -> Self {
        Self {
            editor_state: EguiState::from_size(400, 300),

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

        self.peak_meter_decay_weight = 0.25_f64
            .powf((buffer_config.sample_rate as f64 * PEAK_METER_DECAY_MS / 1000.0).recip())
            as f32;

        true
    }

    fn reset(&mut self) {
        // reset persistent state
        self.mu_comp = 1.0;
        self.mu_spd = 100.0;
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let params = self.params.clone();
        let dry_peak_meter = self.dry_peak_meter.clone();
        let wet_peak_meter = self.wet_peak_meter.clone();
        let comp_meter = self.comp_meter.clone();
        let egui_state = params.editor_state.clone();

        create_egui_editor(
            self.params.editor_state.clone(),
            (),
            |_, _| {},
            move |egui_ctx, setter, _state| {
                ResizableWindow::new("res-wind")
                    .min_size(Vec2::new(128.0, 128.0))
                    .show(egui_ctx, egui_state.as_ref(), |ui| {
                        ui.label("Compression");
                        ui.add(widgets::ParamSlider::for_param(&params.compres, setter));

                        ui.label("Dry/Wet");
                        ui.add(widgets::ParamSlider::for_param(&params.mix, setter));

                        // START dry peak meter
                        let peak_meter = util::gain_to_db(
                            dry_peak_meter.load(std::sync::atomic::Ordering::Relaxed),
                        );
                        let peak_meter_text = if peak_meter > util::MINUS_INFINITY_DB {
                            format!("{peak_meter:.1} dBFS")
                        } else {
                            String::from("-inf dBFS")
                        };

                        let peak_meter_normalized = (peak_meter + 60.0) / 60.0;
                        ui.allocate_space(egui::Vec2::splat(2.0));
                        ui.add(
                            egui::widgets::ProgressBar::new(peak_meter_normalized)
                                .text(peak_meter_text),
                        );
                        // END dry peak meter

                        // START wet peak meter
                        let peak_meter = util::gain_to_db(
                            wet_peak_meter.load(std::sync::atomic::Ordering::Relaxed),
                        );
                        let peak_meter_text = if peak_meter > util::MINUS_INFINITY_DB {
                            format!("{peak_meter:.1} dBFS")
                        } else {
                            String::from("-inf dBFS")
                        };

                        let peak_meter_normalized = (peak_meter + 60.0) / 60.0;
                        ui.allocate_space(egui::Vec2::splat(2.0));
                        ui.add(
                            egui::widgets::ProgressBar::new(peak_meter_normalized)
                                .text(peak_meter_text),
                        );
                        // END wet peak meter

                        // START compession meter
                        let peak_meter =
                            util::gain_to_db(comp_meter.load(std::sync::atomic::Ordering::Relaxed));
                        let peak_meter_text = format!("{peak_meter:.1} dBFS");

                        let peak_meter_normalized = (peak_meter + 60.0) / 60.0;
                        ui.allocate_space(egui::Vec2::splat(2.0));
                        ui.add(
                            egui::widgets::ProgressBar::new(peak_meter_normalized)
                                .text(peak_meter_text),
                        );
                        // END compression meter
                    });
            },
        )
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

            let mut new_peak: f32 = 0.0;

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

                if *sample > new_peak {
                    new_peak = *sample;
                }
            }

            self.mu_spd = (((self.mu_spd * (self.mu_spd - 1.0)) + (input_sample.abs() * adj_spd))
                / self.mu_spd)
                .clamp(adj_spd, adj_spd * 2.0);

            if self.params.editor_state.is_open() {
                let amplitude = env.abs() as f32;
                let current_peak_meter = self
                    .dry_peak_meter
                    .load(std::sync::atomic::Ordering::Relaxed);
                let new_peak_meter = if amplitude > current_peak_meter {
                    amplitude
                } else {
                    current_peak_meter * self.peak_meter_decay_weight
                        + amplitude * (1.0 - self.peak_meter_decay_weight)
                };

                self.dry_peak_meter
                    .store(new_peak_meter, std::sync::atomic::Ordering::Relaxed);

                // wet
                let amplitude = new_peak;
                let current_peak_meter = self
                    .wet_peak_meter
                    .load(std::sync::atomic::Ordering::Relaxed);
                let new_peak_meter = if amplitude > current_peak_meter {
                    amplitude
                } else {
                    current_peak_meter * self.peak_meter_decay_weight
                        + amplitude * (1.0 - self.peak_meter_decay_weight)
                };

                self.wet_peak_meter
                    .store(new_peak_meter, std::sync::atomic::Ordering::Relaxed);

                // comp
                let comp = applied_mu_comp as f32;
                let current_meter = self.comp_meter.load(std::sync::atomic::Ordering::Relaxed);
                let new_meter = if comp > current_meter {
                    comp
                } else {
                    current_meter * self.peak_meter_decay_weight
                        + comp * (1.0 - self.peak_meter_decay_weight)
                };

                self.comp_meter
                    .store(new_meter, std::sync::atomic::Ordering::Relaxed)
            }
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
