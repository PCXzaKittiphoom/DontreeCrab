//! Small native-platform helpers that are not part of the song model.

/// Run a native picker.
///
/// Kept as a small wrapper so call sites do not need to change. Dialogs are
/// now parented to the player's main window by the window policy (and by
/// `FileDialog::set_parent`), which keeps them above the player without making
/// them globally always-on-top over other applications.
pub fn dialog_on_top<T>(show: impl FnOnce() -> T) -> T {
    show()
}
