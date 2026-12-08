//! The composer's dictation toggle: the mic button's and keybinding's
//! actions, the install confirmation's answer, Esc's cancel and the error
//! codes' notices. The recording/install rules live in `gentle_core::voice`
//! (pure, tested); the RPC state in `state::desktop::voice`; the transcript
//! goes through `submit`'s paste path. Nothing here ever auto-sends.

use gentle_core::voice::VoiceError;
use gpui_kit::*;

use super::{SessionView, ToggleVoice};

impl SessionView {
    /// `ctrl-shift-space`: the mic toggle, only while the composer has the
    /// keyboard (any other focus keeps the keys for itself).
    pub(super) fn on_toggle_voice(
        &mut self,
        _: &ToggleVoice,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.composer_focused {
            cx.propagate();
            return;
        }
        self.toggle_voice(cx);
    }

    /// The mic toggle: start when idle, stop and transcribe when the mic is
    /// open, the install confirmation on first use.
    pub(super) fn toggle_voice(&mut self, cx: &mut Context<Self>) {
        if self.desktop.voice_toggle() {
            self.sync_voice(cx);
        }
        cx.notify();
    }

    /// The human approved the ~670 MB local download.
    pub(super) fn confirm_voice_install(&mut self, cx: &mut Context<Self>) {
        if self.desktop.voice_confirm_install() {
            self.sync_voice(cx);
        }
        cx.notify();
    }

    /// The human declined the download: nothing is sent.
    pub(super) fn dismiss_voice_install(&mut self, cx: &mut Context<Self>) {
        self.desktop.voice_dismiss_install();
        cx.notify();
    }

    /// Discard the recording without transcribing.
    pub(super) fn cancel_voice(&mut self, cx: &mut Context<Self>) {
        if self.desktop.voice_cancel() {
            self.sync_voice(cx);
        }
        cx.notify();
    }

    /// Esc while the mic is opening or open: the recording closes before
    /// anything else Esc would stop (the abort chain's close step).
    pub(super) fn voice_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.desktop.voice().recording() {
            self.cancel_voice(cx);
            true
        } else {
            false
        }
    }
}

/// The notice a voice error code is shown with: one locale key per code,
/// never the server's raw message.
pub(super) fn error_key(code: VoiceError) -> &'static str {
    match code {
        VoiceError::InvalidRequest => "session.voice.error.invalid_request",
        VoiceError::VoiceUnavailable => "session.voice.error.voice_unavailable",
        VoiceError::NotInstalled => "session.voice.error.not_installed",
        VoiceError::AlreadyInstalled => "session.voice.error.already_installed",
        VoiceError::AlreadyInstalling => "session.voice.error.already_installing",
        VoiceError::AlreadyRecording => "session.voice.error.already_recording",
        VoiceError::NotRecording => "session.voice.error.not_recording",
        VoiceError::CaptureFailed => "session.voice.error.capture_failed",
        VoiceError::NoSpeech => "session.voice.error.no_speech",
        VoiceError::DecodeFailed => "session.voice.error.decode_failed",
        VoiceError::InstallFailed => "session.voice.error.install_failed",
    }
}
