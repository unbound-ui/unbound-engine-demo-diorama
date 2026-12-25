//! Procedural SFX patch router and silent-degrading audio backend for the diorama demo.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use unbound_engine::audio::AudioBackend;
use unbound_engine::audio::AudioMixerState;
use unbound_engine::audio::output::AudioOutputHandle;
use unbound_engine::audio::synth::{Envelope, ProceduralSynth, SfxPatch, SfxVoiceSpec, Waveform};

use crate::contracts::AudioEvent;

/// Logical sound channel grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SfxChannel {
    /// Character movement, jumping, and landing.
    Movement,
    /// Puzzle mechanisms (crate push, pressure plate, stone gate).
    Mechanism,
    /// Collectibles and victory fanfare.
    Fanfare,
    /// UI interaction clicks.
    Ui,
}

/// Routed procedural sound effect descriptor.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutedSfx {
    /// Target logical channel.
    pub channel: SfxChannel,
    /// Minimum debounce interval in seconds for live playback.
    pub min_interval_secs: f32,
    /// Voice priority (higher wins under polyphony limits).
    pub priority: u8,
    /// Procedural synthesis patch.
    pub patch: SfxPatch,
}

/// Stateless mapper from [`AudioEvent`] to [`RoutedSfx`].
#[derive(Debug, Default, Clone, Copy)]
pub struct AudioEventRouter;

impl AudioEventRouter {
    /// Map a gameplay/UI audio event to its procedural synth patch.
    #[must_use]
    pub fn route(event: AudioEvent) -> RoutedSfx {
        match event {
            AudioEvent::Jump => RoutedSfx {
                channel: SfxChannel::Movement,
                min_interval_secs: 0.08,
                priority: 5,
                patch: SfxPatch {
                    name: "diorama_jump",
                    voices: vec![SfxVoiceSpec {
                        waveform: Waveform::Triangle,
                        start_freq_hz: 240.0,
                        end_freq_hz: 520.0,
                        delay_secs: 0.0,
                        duration_secs: 0.11,
                        gain: 0.42,
                        envelope: Envelope::percussive(0.005, 0.08),
                    }],
                },
            },
            AudioEvent::Land => RoutedSfx {
                channel: SfxChannel::Movement,
                min_interval_secs: 0.08,
                priority: 3,
                patch: SfxPatch {
                    name: "diorama_land",
                    voices: vec![SfxVoiceSpec {
                        waveform: Waveform::Sine,
                        start_freq_hz: 150.0,
                        end_freq_hz: 68.0,
                        delay_secs: 0.0,
                        duration_secs: 0.08,
                        gain: 0.34,
                        envelope: Envelope::percussive(0.003, 0.06),
                    }],
                },
            },
            AudioEvent::CratePush => RoutedSfx {
                channel: SfxChannel::Mechanism,
                min_interval_secs: 0.16,
                priority: 4,
                patch: SfxPatch {
                    name: "diorama_crate_push",
                    voices: vec![SfxVoiceSpec {
                        waveform: Waveform::Noise,
                        start_freq_hz: 220.0,
                        end_freq_hz: 120.0,
                        delay_secs: 0.0,
                        duration_secs: 0.09,
                        gain: 0.28,
                        envelope: Envelope::percussive(0.006, 0.06),
                    }],
                },
            },
            AudioEvent::PlateActivated => RoutedSfx {
                channel: SfxChannel::Mechanism,
                min_interval_secs: 0.10,
                priority: 8,
                patch: SfxPatch {
                    name: "diorama_plate_activated",
                    voices: vec![
                        SfxVoiceSpec {
                            waveform: Waveform::Triangle,
                            start_freq_hz: 440.0,
                            end_freq_hz: 440.0,
                            delay_secs: 0.0,
                            duration_secs: 0.12,
                            gain: 0.50,
                            envelope: Envelope::chime(0.005, 0.06),
                        },
                        SfxVoiceSpec {
                            waveform: Waveform::Sine,
                            start_freq_hz: 659.25,
                            end_freq_hz: 659.25,
                            delay_secs: 0.06,
                            duration_secs: 0.16,
                            gain: 0.52,
                            envelope: Envelope::chime(0.005, 0.09),
                        },
                    ],
                },
            },
            AudioEvent::PlateReleased => RoutedSfx {
                channel: SfxChannel::Mechanism,
                min_interval_secs: 0.10,
                priority: 6,
                patch: SfxPatch {
                    name: "diorama_plate_released",
                    voices: vec![SfxVoiceSpec {
                        waveform: Waveform::Triangle,
                        start_freq_hz: 392.0,
                        end_freq_hz: 261.6,
                        delay_secs: 0.0,
                        duration_secs: 0.14,
                        gain: 0.38,
                        envelope: Envelope::percussive(0.005, 0.10),
                    }],
                },
            },
            AudioEvent::GateOpened => RoutedSfx {
                channel: SfxChannel::Mechanism,
                min_interval_secs: 0.25,
                priority: 9,
                patch: SfxPatch {
                    name: "diorama_gate_opened",
                    voices: vec![
                        SfxVoiceSpec {
                            waveform: Waveform::Sawtooth,
                            start_freq_hz: 110.0,
                            end_freq_hz: 165.0,
                            delay_secs: 0.0,
                            duration_secs: 0.34,
                            gain: 0.44,
                            envelope: Envelope::chime(0.02, 0.20),
                        },
                        SfxVoiceSpec {
                            waveform: Waveform::Sine,
                            start_freq_hz: 523.25,
                            end_freq_hz: 783.99,
                            delay_secs: 0.12,
                            duration_secs: 0.24,
                            gain: 0.48,
                            envelope: Envelope::chime(0.01, 0.14),
                        },
                    ],
                },
            },
            AudioEvent::RelicCollected => RoutedSfx {
                channel: SfxChannel::Fanfare,
                min_interval_secs: 0.15,
                priority: 9,
                patch: SfxPatch {
                    name: "diorama_relic_collected",
                    voices: vec![
                        SfxVoiceSpec {
                            waveform: Waveform::Sine,
                            start_freq_hz: 587.33,
                            end_freq_hz: 880.0,
                            delay_secs: 0.0,
                            duration_secs: 0.16,
                            gain: 0.55,
                            envelope: Envelope::chime(0.005, 0.09),
                        },
                        SfxVoiceSpec {
                            waveform: Waveform::Triangle,
                            start_freq_hz: 880.0,
                            end_freq_hz: 1_174.66,
                            delay_secs: 0.08,
                            duration_secs: 0.22,
                            gain: 0.55,
                            envelope: Envelope::chime(0.005, 0.12),
                        },
                    ],
                },
            },
            AudioEvent::Victory => RoutedSfx {
                channel: SfxChannel::Fanfare,
                min_interval_secs: 0.25,
                priority: 10,
                patch: SfxPatch {
                    name: "diorama_victory",
                    voices: vec![
                        SfxVoiceSpec {
                            waveform: Waveform::Sine,
                            start_freq_hz: 523.25,
                            end_freq_hz: 523.25,
                            delay_secs: 0.0,
                            duration_secs: 0.14,
                            gain: 0.55,
                            envelope: Envelope::chime(0.006, 0.07),
                        },
                        SfxVoiceSpec {
                            waveform: Waveform::Sine,
                            start_freq_hz: 659.25,
                            end_freq_hz: 659.25,
                            delay_secs: 0.11,
                            duration_secs: 0.15,
                            gain: 0.55,
                            envelope: Envelope::chime(0.006, 0.08),
                        },
                        SfxVoiceSpec {
                            waveform: Waveform::Triangle,
                            start_freq_hz: 783.99,
                            end_freq_hz: 1_046.5,
                            delay_secs: 0.22,
                            duration_secs: 0.30,
                            gain: 0.65,
                            envelope: Envelope::chime(0.008, 0.16),
                        },
                    ],
                },
            },
            AudioEvent::UiConfirm => RoutedSfx {
                channel: SfxChannel::Ui,
                min_interval_secs: 0.03,
                priority: 6,
                patch: SfxPatch {
                    name: "diorama_ui_confirm",
                    voices: vec![SfxVoiceSpec {
                        waveform: Waveform::Square,
                        start_freq_hz: 580.0,
                        end_freq_hz: 760.0,
                        delay_secs: 0.0,
                        duration_secs: 0.055,
                        gain: 0.32,
                        envelope: Envelope::percussive(0.003, 0.03),
                    }],
                },
            },
        }
    }
}

/// Recorded cue metadata and optional PCM samples for verification/playback.
#[derive(Debug, Clone, PartialEq)]
pub struct SynthesizedCue {
    /// Source gameplay/UI event.
    pub event: AudioEvent,
    /// Target logical channel.
    pub channel: SfxChannel,
    /// Patch identifier.
    pub patch_name: &'static str,
    /// Applied master/SFX gain.
    pub gain: f32,
    /// Synthesized mono PCM samples (empty when silently degraded or muted).
    pub pcm_samples: Vec<f32>,
}

/// Procedural audio backend with automatic headless silent degradation.
#[derive(Debug)]
pub struct ProceduralAudioBackend {
    synth: ProceduralSynth,
    silent_degraded: bool,
    max_rendered_cues: usize,
    rendered_cues: Vec<SynthesizedCue>,
    output: AudioOutputHandle,
    last_output_played_at: BTreeMap<&'static str, Instant>,
}

impl Default for ProceduralAudioBackend {
    fn default() -> Self {
        Self::new_headless_silent()
    }
}

impl ProceduralAudioBackend {
    /// Create a silent headless backend requiring zero audio hardware.
    #[must_use]
    pub fn new_headless_silent() -> Self {
        Self {
            synth: ProceduralSynth::new(unbound_engine::audio::DEFAULT_SAMPLE_RATE_HZ),
            silent_degraded: true,
            max_rendered_cues: 64,
            rendered_cues: Vec::new(),
            output: AudioOutputHandle::none(),
            last_output_played_at: BTreeMap::new(),
        }
    }

    /// Create a live desktop audio backend; gracefully degrades if no audio device exists.
    #[must_use]
    pub fn new_live_output(fallback_sample_rate_hz: u32) -> Self {
        Self::with_output_handle(
            AudioOutputHandle::try_open_default(),
            fallback_sample_rate_hz,
        )
    }

    /// Build a procedural backend backed by an explicit [`AudioOutputHandle`].
    #[must_use]
    pub fn with_output_handle(output: AudioOutputHandle, fallback_sample_rate_hz: u32) -> Self {
        let sample_rate_hz = output
            .device_sample_rate_hz()
            .unwrap_or(fallback_sample_rate_hz);
        Self {
            synth: ProceduralSynth::new(sample_rate_hz),
            silent_degraded: false,
            max_rendered_cues: 64,
            rendered_cues: Vec::new(),
            output,
            last_output_played_at: BTreeMap::new(),
        }
    }

    /// Return whether a live audio output handle is currently active.
    #[must_use]
    pub fn has_live_output(&self) -> bool {
        self.output.is_active()
    }

    /// Return how many synthesized voices have been pushed to the active output handle.
    #[must_use]
    pub fn pushed_voice_count(&self) -> u64 {
        self.output.pushed_voice_count()
    }

    /// Return whether silent headless degradation is active.
    #[must_use]
    pub const fn is_silent_degraded(&self) -> bool {
        self.silent_degraded
    }

    /// Return recently routed/synthesized cues.
    #[must_use]
    pub fn rendered_cues(&self) -> &[SynthesizedCue] {
        &self.rendered_cues
    }
}

impl AudioBackend<AudioEvent> for ProceduralAudioBackend {
    fn play_events(&mut self, events: &[AudioEvent], mixer: &AudioMixerState) {
        let gain = mixer.effective_sfx_gain();
        let now = Instant::now();
        let sample_rate_hz = self.synth.sample_rate_hz();

        for &event in events {
            let routed = AudioEventRouter::route(event);
            let pcm_samples = if self.silent_degraded || gain <= 0.0 {
                Vec::new()
            } else {
                self.synth.render_patch(&routed.patch, gain)
            };

            if self.output.is_active() && !pcm_samples.is_empty() {
                let min_interval = Duration::from_secs_f32(routed.min_interval_secs.max(0.0));
                let should_emit = self
                    .last_output_played_at
                    .get(routed.patch.name)
                    .is_none_or(|prev| now.saturating_duration_since(*prev) >= min_interval);
                if should_emit {
                    self.last_output_played_at.insert(routed.patch.name, now);
                    self.output
                        .push_pcm(pcm_samples.clone(), sample_rate_hz, routed.priority);
                }
            }

            if self.rendered_cues.len() >= self.max_rendered_cues {
                self.rendered_cues.remove(0);
            }
            self.rendered_cues.push(SynthesizedCue {
                event,
                channel: routed.channel,
                patch_name: routed.patch.name,
                gain,
                pcm_samples,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AudioBackend, AudioEvent, AudioMixerState, AudioOutputHandle, ProceduralAudioBackend,
    };
    use unbound_engine::audio::DEFAULT_SAMPLE_RATE_HZ;

    #[test]
    fn procedural_backend_pushes_pcm_to_active_kira_output_handle() {
        let output = AudioOutputHandle::try_open_mock();
        assert!(
            output.is_active(),
            "mock kira output handle should be active"
        );
        let mut backend =
            ProceduralAudioBackend::with_output_handle(output, DEFAULT_SAMPLE_RATE_HZ);
        assert!(backend.has_live_output());

        let mixer = AudioMixerState::default();
        backend.play_events(&[AudioEvent::UiConfirm, AudioEvent::Jump], &mixer);

        assert_eq!(backend.pushed_voice_count(), 2);
        assert_eq!(backend.rendered_cues().len(), 2);
        assert!(
            backend
                .rendered_cues()
                .iter()
                .all(|cue| !cue.pcm_samples.is_empty())
        );
    }
}
