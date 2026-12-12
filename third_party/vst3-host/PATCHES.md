# Local patches to vst3-host 0.11.1

This is an unmodified copy of [`vst3-host`](https://github.com/HelgeSverre/rust-vst3-host)
0.11.1 except for the changes below.

## Component↔controller messages from the audio thread

VST3 requires `IConnectionPoint::notify` to run on the host's UI thread. The
upstream `ConnectionProxy` refuses and **drops** any message that arrives from
another thread, which is where a processor usually sends its meter, gain
reduction and spectrum frames. FabFilter (and similar) plug-ins never fall
back to polling, so their editor stays frozen on the first frame even though
audio is flowing.

The local change in `src/internal/com_implementations.rs`:

* `ConnectionProxy` keeps a bounded (256 entry) queue of `ComPtr<IMessage>`.
* An off-thread `notify` pushes a reference with `try_lock` and returns
  `kResultOk` instead of dropping it. If the UI thread is mid-flush the
  message is still dropped rather than blocking the audio thread.
* `ConnectionPair::flush_pending()` delivers the queued messages on the UI
  thread, and `PluginImpl::service_run_loop()` calls it on Windows too (the
  upstream build is a no-op there because `IRunLoop` is Linux-only).

DontreeCrab calls `service_run_loop()` once per UI frame while an editor is
open, so the queue is drained continuously.

## Windows editor bridging for process isolation

Upstream only bridges editors for isolated plug-ins on macOS; on Windows the
helper rejects every GUI command. The local change adds a real Windows UI
thread to the helper and carries the editor across the process boundary:

* `HostCommand::CreateGui` carries the host window handle, and
  `HostCommand::ResizeGui` / `HostCommand::EditorIdle` were added.
  `HostResponse` gained `GuiCreated { can_resize }`, `Resized` and
  `EditorIdle { resize_* }`.
* The helper runs the stdin/audio worker on a second thread; its main thread
  initializes OLE/COM, pumps the Windows message queue, services the editor
  run loop and handles `CreateGui`/`ResizeGui`/`EditorIdle`/`CloseGui`. The
  plug-in's view attaches to the HWND the player passes, so the editor stays
  embedded in the player's own frame even though the view runs in the helper
  process.
* `PluginHostProcess::exchange` pumps native messages on Windows while waiting
  for an editor command's reply. A plug-in's `attached()` sends synchronous
  messages to the host window; without the pump the player thread (parked on
  the reply) and the helper deadlock.
* `IsolatedPluginImpl` implements the editor trait methods (`is_editor_open`,
  `attached_editor_size`, `editor_can_resize`, `resize_editor`,
  `take_editor_resize_request`, `service_run_loop`) through those commands.
* The helper raises its own priority (`ABOVE_NORMAL_PRIORITY_CLASS`), opts out
  of Windows 11 background power throttling (EcoQoS) and runs the command/audio
  worker at `THREAD_PRIORITY_TIME_CRITICAL`. Without this a hidden helper is
  throttled and every isolated plug-in drops buffers.
* The editor idle tick uses `try_lock` and is driven entirely by the helper;
  the player no longer sends a per-frame `EditorIdle` command, so a busy
  plug-in UI thread (dragging a knob) cannot freeze the player or the audio
  worker. Sizes the plug-in requests are applied to the host frame by the
  helper itself.

The upstream license (MIT) is in `LICENSE`; the rest of the crate is
unchanged.
