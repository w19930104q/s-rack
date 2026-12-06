use super::{
    AudioBuffer, AudioConfig, ControlVoltage, SharedSynthModule, SynthModule, TransitionDetector,
};
use serde::{Deserialize, Serialize};
use std::any::Any;

#[derive(Serialize, Deserialize, Clone)]
pub struct ADSRModule {
    id: String,
    a_sec: f32,
    d_sec: f32,
    s_val: ControlVoltage,
    r_sec: f32,
    phase: f32,
    mode: ADSRMode,
    r_val: ControlVoltage,
    from_a_val: ControlVoltage,
    sample_rate: f32,
    #[serde(skip)]
    gate_in: Option<(SharedSynthModule, u8)>,
    transition_detector: TransitionDetector,
    output_buffer: AudioBuffer,
    ui_dirty: bool,
}

#[derive(Serialize, Deserialize, Clone)]
enum ADSRMode {
    Attack,
    Decay,
    Sustain,
    Release,
    None,
}

impl ADSRModule {
    pub fn new(audio_config: &AudioConfig) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            a_sec: 0.0,
            d_sec: 0.5,
            s_val: 0.25,
            r_sec: 0.5,
            phase: 0.0,
            mode: ADSRMode::None,
            r_val: 0.0,
            from_a_val: 0.0,
            sample_rate: audio_config.sample_rate as f32,
            gate_in: None,
            transition_detector: TransitionDetector::new(),
            output_buffer: AudioBuffer::new(Some(audio_config.buffer_size)),
            ui_dirty: false,
        }
    }

    pub fn get_name() -> String {
        "ADSR".to_string()
    }
}

impl SynthModule for ADSRModule {
    fn get_id(&self) -> String {
        self.id.clone()
    }

    fn get_name(&self) -> String {
        Self::get_name()
    }

    fn set_audio_config(&mut self, audio_config: &AudioConfig) {
        self.sample_rate = audio_config.sample_rate as f32;
        self.output_buffer.resize(audio_config.buffer_size);
    }

    fn get_num_inputs(&self) -> u8 {
        1
    }

    fn get_input(&self, input_idx: u8) -> Result<Option<(SharedSynthModule, u8)>, ()> {
        match input_idx {
            0 => Ok(self.gate_in.clone()),
            _ => Err(()),
        }
    }

    fn set_input(
        &mut self,
        input_idx: u8,
        src_module: SharedSynthModule,
        src_port: u8,
    ) -> Result<(), ()> {
        match input_idx {
            0 => {
                self.gate_in = Some((src_module, src_port));
                Ok(())
            }
            _ => Err(()),
        }
    }

    fn disconnect_input(&mut self, input_idx: u8) -> Result<(), ()> {
        match input_idx {
            0 => {
                self.gate_in = None;
                Ok(())
            }
            _ => Err(()),
        }
    }

    fn get_input_label(&self, input_idx: u8) -> Result<Option<String>, ()> {
        match input_idx {
            0 => Ok(Some("Gate".to_string())),
            _ => Err(()),
        }
    }

    fn get_num_outputs(&self) -> u8 {
        1
    }

    fn get_output(&self, output_idx: u8) -> Result<AudioBuffer, ()> {
        match output_idx {
            0 => Ok(self.output_buffer.clone()),
            _ => Err(()),
        }
    }

    fn get_output_label(&self, output_idx: u8) -> Result<Option<String>, ()> {
        match output_idx {
            0 => Ok(None),
            _ => Err(()),
        }
    }

    fn calc(&mut self) {
        self.resolve_input(0).unwrap().with_read(|gate_in_buf| {
            self.output_buffer.with_write(|output_buffer| {
                let output_buffer = output_buffer.unwrap();
                for idx in 0..output_buffer.len() {
                    let is_transition = self.transition_detector.is_transition(match gate_in_buf {
                        Some(buf) => &buf[idx],
                        None => &0.0,
                    });
                    match self.mode {
                        ADSRMode::None => {
                            if gate_in_buf.is_some() && gate_in_buf.unwrap()[idx] > 0.0 {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Attack;
                                self.ui_dirty = true;
                            }
                        }
                        ADSRMode::Attack => {
                            self.phase += 1.0 / (self.sample_rate * self.a_sec);
                            if self.phase >= 1.0 {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Decay;
                                self.ui_dirty = true;
                            } else if is_transition {
                                self.phase = 0.0;
                                self.r_val = self.from_a_val;
                            }
                        }
                        ADSRMode::Decay => {
                            self.phase += 1.0 / (self.sample_rate * self.d_sec);
                            if self.phase >= 1.0 {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Sustain;
                                self.ui_dirty = true;
                            }
                            if is_transition {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Attack;
                                self.ui_dirty = true;
                            }
                        }
                        ADSRMode::Sustain => {
                            if gate_in_buf.is_none() || gate_in_buf.unwrap()[idx] <= 0.0 {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Release;
                                self.ui_dirty = true;
                            }
                            if is_transition {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Attack;
                                self.ui_dirty = true;
                            }
                        }
                        ADSRMode::Release => {
                            if gate_in_buf.is_some() && gate_in_buf.unwrap()[idx] > 0.0 {
                                self.phase = 0.0;
                                self.mode = ADSRMode::Attack;
                                self.ui_dirty = true;
                            }
                            self.phase += 1.0 / (self.sample_rate * self.r_sec);
                            if self.phase >= 1.0 {
                                self.phase = 0.0;
                                self.r_val = 0.0;
                                self.mode = ADSRMode::None;
                                self.ui_dirty = true;
                            }
                        }
                    }
                    output_buffer[idx] = match self.mode {
                        ADSRMode::None => 0.0,
                        ADSRMode::Attack => self.r_val + (1.0 - self.r_val) * self.phase,
                        ADSRMode::Decay => self.s_val + (1.0 - self.s_val) * (1.0 - self.phase),
                        ADSRMode::Sustain => self.s_val,
                        ADSRMode::Release => self.s_val * (1.0 - self.phase),
                    };
                    if !matches!(self.mode, ADSRMode::Attack) {
                        self.r_val = output_buffer[idx];
                    } else {
                        self.from_a_val = output_buffer[idx];
                    }
                }
            });
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.add(
                    egui::Slider::new(&mut self.a_sec, 0.0..=1.0)
                        .orientation(egui::SliderOrientation::Vertical),
                );
                if matches!(self.mode, ADSRMode::Attack) {
                    ui.colored_label(egui::Color32::RED, "A");
                } else {
                    ui.label("A");
                }
            });
            ui.vertical(|ui| {
                ui.add(
                    egui::Slider::new(&mut self.d_sec, 0.0..=1.0)
                        .orientation(egui::SliderOrientation::Vertical),
                );
                if matches!(self.mode, ADSRMode::Decay) {
                    ui.colored_label(egui::Color32::RED, "D");
                } else {
                    ui.label("D");
                }
            });
            ui.vertical(|ui| {
                ui.add(
                    egui::Slider::new(&mut self.s_val, 0.0..=1.0)
                        .orientation(egui::SliderOrientation::Vertical),
                );
                if matches!(self.mode, ADSRMode::Sustain) {
                    ui.colored_label(egui::Color32::RED, "S");
                } else {
                    ui.label("S");
                }
            });
            ui.vertical(|ui| {
                ui.add(
                    egui::Slider::new(&mut self.r_sec, 0.0..=1.0)
                        .orientation(egui::SliderOrientation::Vertical),
                );
                if matches!(self.mode, ADSRMode::Release) {
                    ui.colored_label(egui::Color32::RED, "R");
                } else {
                    ui.label("R");
                }
            });
        });
        self.ui_dirty = false;
    }

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn ui_dirty(&self) -> bool {
        self.ui_dirty
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::test_utils::ConstantModule;
    use std::sync::{Arc, RwLock};

    const A_SEC: f32 = 0.1;
    const D_SEC: f32 = 0.2;
    const S_VAL: f32 = 0.5;
    const R_SEC: f32 = 0.3;

    fn make_adsr(audio_config: &AudioConfig) -> (ADSRModule, SharedSynthModule, SharedSynthModule) {
        let mut adsr = ADSRModule::new(audio_config);
        adsr.a_sec = A_SEC;
        adsr.d_sec = D_SEC;
        adsr.s_val = S_VAL;
        adsr.r_sec = R_SEC;
        let gate_on: SharedSynthModule =
            Arc::new(RwLock::new(ConstantModule::new(audio_config, 1.0)));
        let gate_off: SharedSynthModule =
            Arc::new(RwLock::new(ConstantModule::new(audio_config, 0.0)));
        adsr.set_input(0, gate_on.clone(), 0).unwrap();
        (adsr, gate_on, gate_off)
    }

    fn output(adsr: &ADSRModule) -> Vec<ControlVoltage> {
        let mut samples = Vec::new();
        adsr.get_output(0)
            .unwrap()
            .with_read(|buf| samples.extend_from_slice(buf.unwrap()));
        samples
    }

    /// The envelope phase accumulates in f32, so allow a small relative
    /// error in addition to a few samples of absolute error.
    fn assert_timing(actual: usize, expected: f32, what: &str, sample_rate: u32) {
        assert!(
            (actual as f32 - expected).abs() <= 4.0 + 0.005 * expected,
            "sample rate {sample_rate}: {what} took {actual} samples, expected {expected}"
        );
    }

    /// Attack, decay and release times are given in seconds and must take the
    /// same number of seconds no matter which sample rate the audio device
    /// runs at.
    #[test]
    fn delay_times_consistent_across_sample_rates() {
        for sample_rate in [44100_u32, 48000, 96000] {
            let audio_config = AudioConfig {
                sample_rate,
                buffer_size: 512,
                channels: 2,
            };
            let (mut adsr, gate_on, gate_off) = make_adsr(&audio_config);
            let buffers_per_second = sample_rate as usize / audio_config.buffer_size + 1;
            let mut samples = Vec::new();
            // one second with the gate open
            for _ in 0..buffers_per_second {
                gate_on.write().unwrap().calc();
                adsr.calc();
                samples.extend(output(&adsr));
            }
            let gate_off_idx = samples.len();
            // half a second with the gate closed
            adsr.set_input(0, gate_off.clone(), 0).unwrap();
            for _ in 0..buffers_per_second / 2 {
                gate_off.write().unwrap().calc();
                adsr.calc();
                samples.extend(output(&adsr));
            }
            let sr = sample_rate as f32;
            let attack_end = samples
                .iter()
                .position(|&s| s >= 0.999)
                .expect("envelope never reached its peak");
            assert_timing(attack_end, A_SEC * sr, "attack", sample_rate);
            let decay_end = attack_end
                + samples[attack_end..]
                    .iter()
                    .position(|&s| s <= S_VAL + 0.0001)
                    .expect("envelope never reached sustain level");
            assert_timing(decay_end, (A_SEC + D_SEC) * sr, "decay", sample_rate);
            let release_end = gate_off_idx
                + samples[gate_off_idx..]
                    .iter()
                    .position(|&s| s <= 0.0001)
                    .expect("envelope never released");
            assert_timing(
                release_end - gate_off_idx,
                R_SEC * sr,
                "release",
                sample_rate,
            );
        }
    }

    /// Changing the sample rate while a note is playing must update the
    /// envelope's clock so that the remaining stages still take the same
    /// number of seconds.
    #[test]
    fn sample_rate_change_updates_clock() {
        let audio_config = AudioConfig {
            sample_rate: 48000,
            buffer_size: 512,
            channels: 2,
        };
        let (mut adsr, gate_on, _gate_off) = make_adsr(&audio_config);
        // run five buffers (2560 samples) at 48000 Hz
        let mut samples = Vec::new();
        for _ in 0..5 {
            gate_on.write().unwrap().calc();
            adsr.calc();
            samples.extend(output(&adsr));
        }
        let samples_before_switch = samples.len();
        // switch to 96000 Hz; the remaining attack must still take the
        // remaining fraction of A_SEC seconds
        let mut new_config = audio_config.clone();
        new_config.sample_rate = 96000;
        adsr.set_audio_config(&new_config);
        for _ in 0..20 {
            gate_on.write().unwrap().calc();
            adsr.calc();
            samples.extend(output(&adsr));
        }
        let attack_end = samples
            .iter()
            .position(|&s| s >= 0.999)
            .expect("envelope never reached its peak");
        let elapsed_before = samples_before_switch as f64 / 48000.0;
        let expected = samples_before_switch as f64 + (f64::from(A_SEC) - elapsed_before) * 96000.0;
        assert_timing(attack_end, expected as f32, "attack", 96000);
    }
}
