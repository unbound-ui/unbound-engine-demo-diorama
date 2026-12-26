pub mod router;

pub use router::{AudioEventRouter, ProceduralAudioBackend, RoutedSfx, SfxChannel, SynthesizedCue};
pub use unbound_engine::audio::{
    AudioBackend, AudioEngine, AudioMixerState, AudioOutputHandle, DEFAULT_SAMPLE_RATE_HZ,
    Envelope, ProceduralSynth, SfxPatch, SfxVoiceSpec, Waveform, is_headless_ci_environment,
};

use crate::contracts::AudioEvent;

pub type DioramaAudioEngine = AudioEngine<AudioEvent, ProceduralAudioBackend>;

#[must_use]
pub fn headless_procedural_audio() -> DioramaAudioEngine {
    AudioEngine::new(ProceduralAudioBackend::new_headless_silent())
}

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
