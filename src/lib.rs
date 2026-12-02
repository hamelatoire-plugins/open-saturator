use nice_plug::prelude::*;
use nice_plug_egui::EguiEditorState;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

pub mod dsp;
mod editor;
pub mod presets;
pub mod user_presets;

use dsp::curves::Curve;
use dsp::oversampling::Factor;
use dsp::saturator::{Saturator, Settings, MAX_CHANNELS};

/// How often the emphasis filters and the auto gain are recalculated, in samples.
const CONTROL_BLOCK: usize = 16;

/// What the audio thread hands to the editor: the highest input and output samples per
/// channel since the editor last took them, as gains.
pub struct Shared {
    pub input_peak: [AtomicF32; MAX_CHANNELS],
    pub output_peak: [AtomicF32; MAX_CHANNELS],
    pub sample_rate: AtomicF32,
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveType {
    #[id = "soft"]
    #[name = "Soft"]
    Soft,
    #[id = "hard"]
    #[name = "Hard"]
    Hard,
    #[id = "tube"]
    #[name = "Tube"]
    Tube,
    #[id = "tape"]
    #[name = "Tape"]
    Tape,
    #[id = "fold"]
    #[name = "Foldback"]
    Foldback,
    #[id = "sine"]
    #[name = "Sine Fold"]
    SineFold,
}

impl CurveType {
    pub fn curve(self) -> Curve {
        match self {
            Self::Soft => Curve::Soft,
            Self::Hard => Curve::Hard,
            Self::Tube => Curve::Tube,
            Self::Tape => Curve::Tape,
            Self::Foldback => Curve::Foldback,
            Self::SineFold => Curve::SineFold,
        }
    }
}

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum OversamplingFactor {
    #[id = "x1"]
    #[name = "1x"]
    X1,
    #[id = "x2"]
    #[name = "2x"]
    X2,
    #[id = "x4"]
    #[name = "4x"]
    X4,
    #[id = "x8"]
    #[name = "8x"]
    X8,
}

impl OversamplingFactor {
    pub fn factor(self) -> Factor {
        match self {
            Self::X1 => Factor::X1,
            Self::X2 => Factor::X2,
            Self::X4 => Factor::X4,
            Self::X8 => Factor::X8,
        }
    }
}

pub const MAX_DRIVE_DB: f32 = 36.0;
pub const MAX_TILT_DB: f32 = 18.0;
pub const MIN_TILT_HZ: f32 = 50.0;
pub const MAX_TILT_HZ: f32 = 10_000.0;

fn format_hz(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else {
        format!("{hz:.0} Hz")
    }
}

fn parse_hz(text: &str) -> Option<f32> {
    let text = text.trim().to_lowercase();
    let (number, scale) = if let Some(k) = text.strip_suffix("khz").or_else(|| text.strip_suffix('k')) {
        (k, 1000.0)
    } else {
        (text.strip_suffix("hz").unwrap_or(&text), 1.0)
    };
    number.trim().parse::<f32>().ok().map(|v| v * scale)
}

#[derive(Params)]
pub struct SaturatorParams {
    /// Whether the editor shows every control or the main ones (ADR 0013). Saved with the
    /// session, but not a parameter, so hosts don't offer it for automation.
    #[persist = "advanced_view"]
    pub advanced_view: Arc<AtomicBool>,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "curve"]
    pub curve: EnumParam<CurveType>,
    /// An offset before the curve, which makes it lopsided and adds even harmonics.
    #[id = "bias"]
    pub bias: FloatParam,
    /// Positive pushes the highs into the curve, negative the lows (ADR 0005).
    #[id = "tilt"]
    pub tilt: FloatParam,
    #[id = "tilt_freq"]
    pub tilt_freq: FloatParam,
    #[id = "dc"]
    pub dc_block: BoolParam,
    #[id = "auto_gain"]
    pub auto_gain: BoolParam,
    #[id = "output"]
    pub output: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    /// Changes the latency, so it isn't automatable.
    #[id = "oversampling"]
    pub oversampling: EnumParam<OversamplingFactor>,

    /// The user preset last loaded or saved, so the menu still shows it after the editor or
    /// the project is reopened (ADR 0014).
    #[persist = "user-preset"]
    pub user_preset: Arc<RwLock<String>>,
}

impl Default for SaturatorParams {
    fn default() -> Self {
        Self {
            advanced_view: Arc::new(AtomicBool::new(false)),
            drive: FloatParam::new("Drive", 6.0, FloatRange::Linear { min: 0.0, max: MAX_DRIVE_DB })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            curve: EnumParam::new("Curve", CurveType::Soft),
            bias: FloatParam::new("Bias", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.01),
            tilt: FloatParam::new(
                "Emphasis",
                0.0,
                FloatRange::Linear { min: -MAX_TILT_DB, max: MAX_TILT_DB },
            )
            .with_smoother(SmoothingStyle::Linear(30.0))
            .with_step_size(0.1)
            .with_unit(" dB"),
            tilt_freq: FloatParam::new(
                "Emphasis Freq",
                800.0,
                FloatRange::Skewed {
                    min: MIN_TILT_HZ,
                    max: MAX_TILT_HZ,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_value_to_string(Arc::new(format_hz))
            .with_string_to_value(Arc::new(parse_hz)),
            dc_block: BoolParam::new("DC Filter", true),
            auto_gain: BoolParam::new("Auto Gain", true),
            output: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_step_size(0.1)
                .with_unit(" dB"),
            mix: FloatParam::new("Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(0))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            oversampling: EnumParam::new("Oversampling", OversamplingFactor::X4).non_automatable(),
            user_preset: Arc::new(RwLock::new(String::new())),
        }
    }
}

impl SaturatorParams {
    /// The controls only the advanced view shows that are away from their defaults, by the
    /// names the editor gives them, so the simple view can say they're still shaping the sound.
    pub fn hidden_changes(&self) -> Vec<&'static str> {
        fn changed<P: Param>(param: &P) -> bool {
            param.unmodulated_normalized_value() != param.default_normalized_value()
        }
        [
            ("Bias", changed(&self.bias)),
            // The pivot does nothing while the emphasis is flat.
            ("Emphasis", changed(&self.tilt) || (self.tilt.value() != 0.0 && changed(&self.tilt_freq))),
            ("DC Filter", changed(&self.dc_block)),
            ("Oversampling", changed(&self.oversampling)),
        ]
        .into_iter()
        .filter_map(|(name, changed)| changed.then_some(name))
        .collect()
    }

    /// The settings at the parameters' unsmoothed values, as the editor draws them.
    pub fn settings(&self) -> Settings {
        Settings {
            drive: util::db_to_gain(self.drive.value()),
            bias: self.bias.value(),
            tilt_db: self.tilt.value(),
            tilt_hz: self.tilt_freq.value(),
            dc_block: self.dc_block.value(),
            auto_gain: self.auto_gain.value(),
            output: util::db_to_gain(self.output.value()),
            mix: self.mix.value(),
        }
    }

    /// The next smoothed settings.
    fn next_settings(&self) -> Settings {
        Settings {
            drive: util::db_to_gain_fast(self.drive.smoothed.next()),
            bias: self.bias.smoothed.next(),
            tilt_db: self.tilt.smoothed.next(),
            tilt_hz: self.tilt_freq.smoothed.next(),
            dc_block: self.dc_block.value(),
            auto_gain: self.auto_gain.value(),
            output: util::db_to_gain_fast(self.output.smoothed.next()),
            mix: self.mix.smoothed.next(),
        }
    }
}

pub struct SaturatorPlugin {
    params: Arc<SaturatorParams>,
    shared: Arc<Shared>,
    editor_state: Arc<EguiEditorState>,

    /// Created in `activate()`, once the sample rate is known.
    saturator: Option<Saturator>,
    input_peak: [f32; MAX_CHANNELS],
    output_peak: [f32; MAX_CHANNELS],
}

impl Default for SaturatorPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(SaturatorParams::default()),
            shared: Arc::new(Shared {
                input_peak: Default::default(),
                output_peak: Default::default(),
                sample_rate: AtomicF32::new(48_000.0),
            }),
            editor_state: editor::default_state(),
            saturator: None,
            input_peak: [0.0; MAX_CHANNELS],
            output_peak: [0.0; MAX_CHANNELS],
        }
    }
}

impl SaturatorPlugin {
    fn publish_meters(&mut self) {
        for ch in 0..MAX_CHANNELS {
            for (local, shared) in [
                (&mut self.input_peak[ch], &self.shared.input_peak[ch]),
                (&mut self.output_peak[ch], &self.shared.output_peak[ch]),
            ] {
                if *local > shared.load(Ordering::Relaxed) {
                    shared.store(*local, Ordering::Relaxed);
                }
                *local = 0.0;
            }
        }
    }
}

impl Plugin for SaturatorPlugin {
    const NAME: &'static str = "Open Saturator";
    const VENDOR: &'static str = "hamelatoire";
    const URL: &'static str = "";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(1),
            main_output_channels: NonZeroU32::new(1),
            ..AudioIOLayout::const_default()
        },
    ];

    type Editor = editor::Editor;
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Self::Editor> {
        editor::create(self.editor_state.clone(), self.params.clone(), self.shared.clone())
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl ActivateContext<Self>,
    ) -> bool {
        let sample_rate = buffer_config.sample_rate;
        self.shared.sample_rate.store(sample_rate, Ordering::Relaxed);
        let mut saturator = Saturator::new(
            sample_rate,
            self.params.oversampling.value().factor(),
            self.params.curve.value().curve(),
        );
        // Start at the saved settings rather than gliding there.
        saturator.update(&self.params.settings());
        saturator.settle();
        context.set_latency_samples(saturator.latency() as u32);
        self.saturator = Some(saturator);
        true
    }

    fn reset(&mut self) {
        if let Some(saturator) = self.saturator.as_mut() {
            saturator.reset();
        }
        self.input_peak = [0.0; MAX_CHANNELS];
        self.output_peak = [0.0; MAX_CHANNELS];
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(saturator) = self.saturator.as_mut() else {
            return ProcessStatus::Normal;
        };
        if saturator.set_factor(self.params.oversampling.value().factor()) {
            context.set_latency_samples(saturator.latency() as u32);
        }
        saturator.set_curve(self.params.curve.value().curve());

        let mut since_update = CONTROL_BLOCK;
        for mut samples in buffer.iter_samples() {
            let settings = self.params.next_settings();
            if since_update >= CONTROL_BLOCK {
                saturator.update(&settings);
                since_update = 0;
            }
            since_update += 1;

            let channels = samples.len().min(MAX_CHANNELS);
            let mut frame = [0.0_f32; MAX_CHANNELS];
            for (ch, value) in frame.iter_mut().enumerate().take(channels) {
                *value = samples.get_mut(ch).map_or(0.0, |s| *s);
                self.input_peak[ch] = self.input_peak[ch].max(value.abs());
            }
            saturator.process(&mut frame[..channels], &settings);
            for (ch, &value) in frame.iter().enumerate().take(channels) {
                if let Some(s) = samples.get_mut(ch) {
                    *s = value;
                }
                self.output_peak[ch] = self.output_peak[ch].max(value.abs());
            }
            if channels == 1 {
                self.input_peak[1] = self.input_peak[0];
                self.output_peak[1] = self.output_peak[0];
            }
        }
        if self.editor_state.is_open() {
            self.publish_meters();
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for SaturatorPlugin {
    const CLAP_ID: &'static str = "com.hamelatoire.saturator";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Saturation and distortion with six curves and oversampling");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Distortion,
        ClapFeature::Mono,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for SaturatorPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"HamelatoireSatr_";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_clap!(SaturatorPlugin);
nice_export_vst3!(SaturatorPlugin);

#[cfg(test)]
mod tests {
    use super::*;
    use presets::{current, PRESETS};

    fn set_plain<P: Param>(param: &P, value: P::Plain) {
        // SAFETY: the parameter outlives the call, and nothing else reads it meanwhile.
        unsafe { param.as_ptr()._internal_set_normalized_value(param.preview_normalized(value)) };
    }

    /// Sets every parameter the preset sets, as applying it through the host would.
    fn load(params: &SaturatorParams, preset: &presets::Preset) {
        for (id, ptr, _) in params.param_map() {
            unsafe {
                if let Some(t) = preset.target(&id, ptr) {
                    ptr._internal_set_normalized_value(t);
                }
            }
        }
    }

    #[test]
    fn nan_free_through_every_preset() {
        for preset in &PRESETS {
            let params = SaturatorParams::default();
            load(&params, preset);
            let settings = params.settings();
            let mut saturator = Saturator::new(48_000.0, Factor::X2, params.curve.value().curve());
            saturator.update(&settings);
            saturator.settle();
            let mut out = Vec::new();
            for i in 0..48_000 {
                let t = i as f32 / 48_000.0;
                let l = 0.6 * (t * 110.0 * std::f32::consts::TAU).sin() + 0.3 * (t * 3_300.0 * std::f32::consts::TAU).sin();
                let r = 0.8 * (t * 55.0 * std::f32::consts::TAU).sin();
                let mut frame = [l, r];
                if i % CONTROL_BLOCK == 0 {
                    saturator.update(&settings);
                }
                saturator.process(&mut frame, &settings);
                out.extend(frame);
            }
            assert!(out.iter().all(|v| v.is_finite() && v.abs() < 8.0), "{}", preset.name);
            assert!(out.iter().any(|&v| v != 0.0), "{}", preset.name);
        }
    }

    #[test]
    fn presets_name_real_parameters_in_range() {
        let params = SaturatorParams::default();
        let map = params.param_map();
        let mut names: Vec<_> = PRESETS.iter().map(|p| p.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), PRESETS.len(), "preset names must be unique");
        for preset in &PRESETS {
            for &(id, plain) in preset.values {
                assert!(!presets::KEPT.contains(&id), "{}: sets kept parameter {id}", preset.name);
                let (_, ptr, _) = map.iter().find(|(i, _, _)| i == id).unwrap_or_else(|| panic!("{}: no parameter {id}", preset.name));
                let back = unsafe { ptr.preview_plain(ptr.preview_normalized(plain)) };
                assert!((back - plain).abs() <= plain.abs() * 1e-3 + 1e-3, "{}: {id} = {plain} comes back as {back}", preset.name);
            }
        }
    }

    #[test]
    fn an_applied_preset_is_recognised_until_a_knob_moves() {
        let params = SaturatorParams::default();
        assert!(current(&params).is_none());
        for preset in &PRESETS {
            load(&params, preset);
            assert_eq!(current(&params).map(|p| p.name), Some(preset.name));
            // The kept controls don't count.
            set_plain(&params.output, -6.0);
            set_plain(&params.oversampling, OversamplingFactor::X8);
            assert_eq!(current(&params).map(|p| p.name), Some(preset.name));
        }
        set_plain(&params.drive, 35.0);
        assert!(current(&params).is_none());
    }

    #[test]
    fn simple_view_flags_hidden_controls_that_shape_the_sound() {
        let params = SaturatorParams::default();
        assert!(params.hidden_changes().is_empty());
        // The emphasis pivot means nothing while the emphasis is flat.
        set_plain(&params.tilt_freq, 3_000.0);
        assert!(params.hidden_changes().is_empty());
        set_plain(&params.tilt, 6.0);
        set_plain(&params.dc_block, false);
        assert_eq!(params.hidden_changes(), ["Emphasis", "DC Filter"]);
        set_plain(&params.bias, 0.2);
        set_plain(&params.oversampling, OversamplingFactor::X8);
        assert_eq!(params.hidden_changes(), ["Bias", "Emphasis", "DC Filter", "Oversampling"]);
        // Controls the simple view shows don't count.
        set_plain(&params.drive, 20.0);
        set_plain(&params.curve, CurveType::Tube);
        set_plain(&params.auto_gain, false);
        assert_eq!(params.hidden_changes().len(), 4);
    }

    #[test]
    fn the_view_is_saved_with_the_session() {
        let params = SaturatorParams::default();
        params.advanced_view.store(true, Ordering::Relaxed);
        let saved = params.serialize_fields();
        let loaded = SaturatorParams::default();
        assert!(!loaded.advanced_view.load(Ordering::Relaxed));
        loaded.deserialize_fields(&saved);
        assert!(loaded.advanced_view.load(Ordering::Relaxed));
    }

    #[test]
    fn the_selected_user_preset_is_saved_with_the_session() {
        let params = SaturatorParams::default();
        *params.user_preset.write().unwrap() = "My Drive".to_owned();
        let saved = params.serialize_fields();
        let loaded = SaturatorParams::default();
        assert!(loaded.user_preset.read().unwrap().is_empty());
        loaded.deserialize_fields(&saved);
        assert_eq!(loaded.user_preset.read().unwrap().as_str(), "My Drive");
    }

    #[test]
    fn frequencies_parse_with_or_without_units() {
        assert_eq!(parse_hz("440"), Some(440.0));
        assert_eq!(parse_hz("2.5k"), Some(2500.0));
        assert_eq!(parse_hz(" 1.2 kHz"), Some(1200.0));
        assert_eq!(format_hz(1500.0), "1.50 kHz");
    }

    #[test]
    fn every_curve_type_maps_to_its_own_curve() {
        let curves: Vec<Curve> = (0..CurveType::variants().len())
            .map(|i| CurveType::from_index(i).curve())
            .collect();
        assert_eq!(curves, Curve::ALL);
        let factors: Vec<Factor> = (0..OversamplingFactor::variants().len())
            .map(|i| OversamplingFactor::from_index(i).factor())
            .collect();
        assert_eq!(factors, Factor::ALL);
    }

    #[test]
    fn parameter_ids_are_stable() {
        let params = SaturatorParams::default();
        let ids: Vec<String> = params.param_map().into_iter().map(|(id, _, _)| id).collect();
        for id in [
            "drive", "curve", "bias", "tilt", "tilt_freq", "dc", "auto_gain", "output", "mix",
            "oversampling",
        ] {
            assert!(ids.iter().any(|i| i == id), "{id} missing from {ids:?}");
        }
    }
}
