//! The System Media Transport Controls' shuffle and repeat settings.
//!
//! souvlaki owns the playback status and the metadata, but neither its
//! `MediaControls` nor its events reach `ShuffleEnabled` or
//! `AutoRepeatMode`, so the media overlay offered neither button and a press
//! in the overlay could not come back. Both properties live on the same
//! control object for the same window, so this holds a second handle to it
//! and trades two messages with the app: the state to show, and the state a
//! press asks for.

// The WinRT controls are COM.
#![allow(unsafe_code)]

use std::sync::mpsc::Sender;

use windows::Foundation::TypedEventHandler;
use windows::Media::{
    AutoRepeatModeChangeRequestedEventArgs, MediaPlaybackAutoRepeatMode,
    ShuffleEnabledChangeRequestedEventArgs, SystemMediaTransportControls,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{Ref, factory};

use crate::{Command, Repeat, State, Wake};

/// The controls for the window the playback controls belong to, so both
/// handles drive one session.
fn controls(hwnd: *mut std::ffi::c_void) -> windows::core::Result<SystemMediaTransportControls> {
    let interop: ISystemMediaTransportControlsInterop =
        factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
    // SAFETY: the window outlives the controls' thread, and this runs on
    // that thread, inside its COM apartment.
    unsafe { interop.GetForWindow(HWND(hwnd)) }
}

/// The shuffle and repeat shown, remembered so only a change is sent.
pub(crate) struct Settings {
    controls: SystemMediaTransportControls,
    shuffle: Option<bool>,
    repeat: Option<Repeat>,
    shuffle_token: i64,
    repeat_token: i64,
}

impl Settings {
    /// A handle to the window's controls, whose shuffle and repeat presses
    /// arrive as commands to the app.
    pub(crate) fn new(
        hwnd: *mut std::ffi::c_void,
        sender: Sender<Command>,
        wake: Wake,
    ) -> Result<Self, String> {
        let controls = controls(hwnd).map_err(|error| format!("{error:?}"))?;
        let shuffle_sender = sender.clone();
        let shuffle_wake = wake.clone();
        let shuffle_token = controls
            .ShuffleEnabledChangeRequested(&TypedEventHandler::new(
                move |_, args: Ref<'_, ShuffleEnabledChangeRequestedEventArgs>| {
                    if let Ok(args) = args.ok()
                        && let Ok(shuffle) = args.RequestedShuffleEnabled()
                        && shuffle_sender.send(Command::SetShuffle(shuffle)).is_ok()
                    {
                        shuffle_wake();
                    }
                    Ok(())
                },
            ))
            .map_err(|error| format!("{error:?}"))?;
        let repeat_token = controls
            .AutoRepeatModeChangeRequested(&TypedEventHandler::new(
                move |_, args: Ref<'_, AutoRepeatModeChangeRequestedEventArgs>| {
                    if let Ok(args) = args.ok()
                        && let Ok(mode) = args.RequestedAutoRepeatMode()
                        && let Some(repeat) = from_auto_repeat(mode)
                        && sender.send(Command::SetRepeat(repeat)).is_ok()
                    {
                        wake();
                    }
                    Ok(())
                },
            ))
            .map_err(|error| format!("{error:?}"))?;
        Ok(Self {
            controls,
            shuffle: None,
            repeat: None,
            shuffle_token,
            repeat_token,
        })
    }

    /// Shows the state's shuffle and repeat, when it has them.
    pub(crate) fn apply(&mut self, state: &State) {
        if let Some(shuffle) = state.shuffle
            && self.shuffle != Some(shuffle)
        {
            match self.controls.SetShuffleEnabled(shuffle) {
                Ok(()) => self.shuffle = Some(shuffle),
                Err(error) => {
                    log::debug!("the media controls refused the shuffle state: {error:?}")
                }
            }
        }
        if let Some(repeat) = state.repeat
            && self.repeat != Some(repeat)
        {
            match self.controls.SetAutoRepeatMode(auto_repeat(repeat)) {
                Ok(()) => self.repeat = Some(repeat),
                Err(error) => log::debug!("the media controls refused the repeat mode: {error:?}"),
            }
        }
    }
}

impl Drop for Settings {
    fn drop(&mut self) {
        let _ = self
            .controls
            .RemoveShuffleEnabledChangeRequested(self.shuffle_token);
        let _ = self
            .controls
            .RemoveAutoRepeatModeChangeRequested(self.repeat_token);
    }
}

/// Windows' repeat mode for the app's.
pub(crate) fn auto_repeat(repeat: Repeat) -> MediaPlaybackAutoRepeatMode {
    match repeat {
        Repeat::Off => MediaPlaybackAutoRepeatMode::None,
        Repeat::Track => MediaPlaybackAutoRepeatMode::Track,
        Repeat::Playlist => MediaPlaybackAutoRepeatMode::List,
    }
}

/// The app's repeat mode for Windows', or `None` for one it does not have.
pub(crate) fn from_auto_repeat(mode: MediaPlaybackAutoRepeatMode) -> Option<Repeat> {
    match mode {
        MediaPlaybackAutoRepeatMode::None => Some(Repeat::Off),
        MediaPlaybackAutoRepeatMode::Track => Some(Repeat::Track),
        MediaPlaybackAutoRepeatMode::List => Some(Repeat::Playlist),
        _ => None,
    }
}
