//! Procedural sound-effect routing and headless-degrading audio engine assembly.

pub mod router;

pub use router::{AudioEventRouter, ProceduralAudioBackend, RoutedSfx, SfxChannel, SynthesizedCue};
pub use unbound_engine::audio::{
    AudioBackend, AudioEngine, AudioMixerState, AudioOutputHandle, DEFAULT_SAMPLE_RATE_HZ,
    Envelope, ProceduralSynth, SfxPatch, SfxVoiceSpec, Waveform, is_headless_ci_environment,
};

use crate::contracts::AudioEvent;

/// Procedural audio engine type alias used by the diorama demo.
pub type DioramaAudioEngine = AudioEngine<AudioEvent, ProceduralAudioBackend>;

/// Create a silent headless procedural audio engine (zero audio hardware dependency).
#[must_use]
pub fn headless_procedural_audio() -> DioramaAudioEngine {
    AudioEngine::new(ProceduralAudioBackend::new_headless_silent())
}

/// Auto-detect live desktop audio output or silently degrade in headless CI environments.
#[must_use]
pub fn auto_detect_procedural_audio() -> DioramaAudioEngine {
    if is_headless_ci_environment() {
        AudioEngine::new(ProceduralAudioBackend::new_headless_silent())
    } else {
        AudioEngine::new(ProceduralAudioBackend::new_live_output(
            DEFAULT_SAMPLE_RATE_HZ,
        ))
    }
}
