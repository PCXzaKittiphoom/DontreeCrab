//! Windows-specific VST3 module loading
//!
//! According to VST3 specification:
//! - InitDll/ExitDll functions are OPTIONAL on Windows
//! - Should call InitDll after LoadLibrary and before GetPluginFactory (if present)
//! - Should call ExitDll before FreeLibrary or on program termination (if present)
//! - Windows already has DllMain functionality, so these are optional

use super::{ModuleLoader, VstModule};
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use vst3::Steinberg::IPluginFactory;

#[cfg(target_os = "windows")]
use libloading::{Library, Symbol};

/// Per-module instance count. `InitDll` runs once when the first instance
/// loads and `ExitDll` only when the last instance unloads. WaveShell keeps
/// shared module globals, so calling ExitDll for one of two live Waves
/// plug-ins tears down state the other one still uses.
fn module_refs() -> &'static Mutex<HashMap<PathBuf, usize>> {
    static REFS: OnceLock<Mutex<HashMap<PathBuf, usize>>> = OnceLock::new();
    REFS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn acquire_module_ref(key: &Path) -> bool {
    let mut map = module_refs()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let count = map.entry(key.to_path_buf()).or_insert(0);
    let first = *count == 0;
    *count += 1;
    first
}

fn release_module_ref(key: &Path) -> bool {
    let mut map = module_refs()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let last = match map.get_mut(key) {
        Some(count) if *count > 1 => {
            *count -= 1;
            false
        }
        Some(_) => {
            map.remove(key);
            true
        }
        None => true,
    };
    last
}

/// Function signature for InitDll
type InitDllFunc = unsafe extern "C" fn() -> bool;

/// Function signature for ExitDll
type ExitDllFunc = unsafe extern "C" fn() -> bool;

/// Function signature for GetPluginFactory
type GetPluginFactoryFunc = unsafe extern "C" fn() -> *mut IPluginFactory;

/// Windows VST3 module implementation
pub struct WindowsModule {
    /// libloading Library handle. Never read directly, but MUST outlive the transmuted
    /// `'static` symbols below, which point into it. Kept to own its lifetime.
    #[allow(dead_code)]
    library: Library,
    /// Path to the module
    path: std::path::PathBuf,
    /// Canonical key used by the module refcount map.
    key: PathBuf,
    /// ExitDll function pointer (for cleanup, if present)
    exit_dll: Option<Symbol<'static, ExitDllFunc>>,
    /// GetPluginFactory function pointer
    get_factory_fn: Symbol<'static, GetPluginFactoryFunc>,
}

/// Best-effort: read the plugin's PE header and, if its architecture differs from the host's,
/// return an actionable error sentence. `None` if the file can't be read/parsed or the arch
/// matches — the caller then falls back to the generic message.
fn arch_mismatch_detail(binary: &Path) -> Option<String> {
    use super::arch;
    let data = std::fs::read(binary).ok()?;
    let machine = arch::detect_pe_machine(&data)?;
    // An x64 process on Arm64 Windows loads Arm64X binaries, whose header says ARM64, so there
    // the header can't show a mismatch.
    if machine == arch::PE_MACHINE_ARM64 && runs_on_arm64_windows() {
        return None;
    }
    arch::mismatch_detail("DLL", arch::pe_machine_name(machine))
}

/// Whether this process runs on Arm64 Windows, where an x64 process is emulated and can load
/// Arm64EC and Arm64X binaries as well as x64 ones.
///
/// `IsWow64Process2` is looked up at run time: Windows before 10 1709 lacks it, and also
/// predates x64 emulation on Arm64, so its absence means "no".
pub(crate) fn runs_on_arm64_windows() -> bool {
    type IsWow64Process2 =
        unsafe extern "system" fn(*mut std::ffi::c_void, *mut u16, *mut u16) -> i32;
    let Ok(kernel32) = libloading::os::windows::Library::open_already_loaded("kernel32.dll") else {
        return false;
    };
    // SAFETY: the signature matches the documented `IsWow64Process2`, and `kernel32` is held
    // for the duration of the call.
    unsafe {
        let Ok(is_wow64_process2) = kernel32.get::<IsWow64Process2>(b"IsWow64Process2\0") else {
            return false;
        };
        let (mut process_machine, mut native_machine) = (0, 0);
        is_wow64_process2(
            winapi::um::processthreadsapi::GetCurrentProcess().cast(),
            &mut process_machine,
            &mut native_machine,
        ) != 0
            && native_machine == super::arch::PE_MACHINE_ARM64
    }
}

impl WindowsModule {
    /// Load a VST3 DLL using the correct Windows sequence
    fn load_internal(path: &Path) -> Result<Self> {
        unsafe {
            log::info!("=== Windows VST3 MODULE LOADING START ===");
            log::info!("Loading VST3 DLL: {}", path.display());

            // A modern VST3 is a bundle DIRECTORY (Contents/x86_64-win/Foo.vst3); resolve to the
            // inner DLL so LoadLibrary gets a file (and the arch diagnostic can read its header).
            // A bundle with no binary for this process's architecture fails here, saying so.
            // Anything else is the legacy single-file layout and loads as given.
            let binary = if path.is_dir() {
                crate::discovery::get_vst3_binary_path(path)?
            } else {
                path.to_path_buf()
            };

            // Step 1: Load the library
            log::debug!("Step 1: Loading DLL: {}", binary.display());
            let library = Library::new(&binary).map_err(|e| {
                // A common failure on the wrong host arch (e.g. an x86_64-only plugin on an
                // arm64 host). Diagnose it from the PE header so the error is actionable.
                let detail = arch_mismatch_detail(&binary)
                    .unwrap_or_else(|| format!("Failed to load DLL: {}", e));
                Error::PluginLoadFailed(detail)
            })?;
            log::debug!("DLL loaded successfully");
            let key = std::fs::canonicalize(&binary).unwrap_or_else(|_| binary.clone());
            let first_instance = acquire_module_ref(&key);

            // Step 2: Try to get InitDll function (OPTIONAL).
            // Note: `library.get` returns `libloading::Result`, not the crate's `Result`
            // alias — let it infer rather than annotating with the 1-arg alias.
            log::debug!("Step 2: Looking for InitDll function...");
            let init_dll_result = library.get::<InitDllFunc>(b"InitDll");
            match init_dll_result {
                Ok(init_dll) => {
                    log::debug!("InitDll function found, calling it...");
                    if first_instance {
                        let init_result = init_dll();
                        if init_result {
                            log::debug!("InitDll called successfully");
                        } else {
                            log::warn!("InitDll returned false");
                            release_module_ref(&key);
                            return Err(Error::PluginLoadFailed(
                                "InitDll function returned false".to_string(),
                            ));
                        }
                    }
                }
                Err(_) => {
                    log::debug!(
                        "InitDll function not found (this is OK, it's optional on Windows)"
                    );
                }
            }

            // Step 3: Try to get ExitDll function for cleanup (OPTIONAL)
            log::debug!("Step 3: Looking for ExitDll function...");
            let exit_dll = match library.get::<ExitDllFunc>(b"ExitDll") {
                Ok(func) => {
                    log::debug!("ExitDll function found (will be called on cleanup)");
                    // SAFETY: We extend the lifetime to 'static because we're storing this in the struct
                    // and will ensure it's dropped before the library is unloaded
                    Some(std::mem::transmute(func))
                }
                Err(_) => {
                    log::debug!(
                        "ExitDll function not found (this is OK, it's optional on Windows)"
                    );
                    None
                }
            };

            // Step 4: Get GetPluginFactory function (REQUIRED)
            log::debug!("Step 4: Getting GetPluginFactory function...");
            let get_factory_fn = match library.get::<GetPluginFactoryFunc>(b"GetPluginFactory") {
                Ok(function) => function,
                Err(e) => {
                    release_module_ref(&key);
                    return Err(Error::PluginLoadFailed(format!(
                        "Failed to find GetPluginFactory: {}",
                        e
                    )));
                }
            };

            log::debug!("GetPluginFactory function found");

            // SAFETY: We extend the lifetime to 'static because we're storing this in the struct
            // and will ensure it's dropped before the library is unloaded
            let get_factory_fn: Symbol<'static, GetPluginFactoryFunc> =
                std::mem::transmute(get_factory_fn);

            log::info!("=== Windows VST3 MODULE LOADING COMPLETE ===");
            log::info!("DLL loaded successfully: {}", path.display());

            Ok(WindowsModule {
                library,
                path: path.to_path_buf(),
                key,
                exit_dll,
                get_factory_fn,
            })
        }
    }
}

impl VstModule for WindowsModule {
    fn get_factory(&self) -> Result<*mut IPluginFactory> {
        let factory = unsafe { (self.get_factory_fn)() };
        if factory.is_null() {
            Err(Error::PluginLoadFailed(
                "GetPluginFactory returned null".to_string(),
            ))
        } else {
            Ok(factory)
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for WindowsModule {
    fn drop(&mut self) {
        unsafe {
            log::debug!("=== Windows VST3 MODULE CLEANUP START ===");

            // Only the final instance of a module calls ExitDll; another
            // live instance (for example a second Waves plug-in from the same
            // WaveShell) still relies on the module's shared state.
            if release_module_ref(&self.key) {
                if let Some(exit_dll) = self.exit_dll.take() {
                    log::debug!("Calling ExitDll...");
                    let exit_result = exit_dll();
                    if exit_result {
                        log::debug!("ExitDll called successfully");
                    } else {
                        log::warn!("ExitDll returned false");
                    }
                }
            }

            // Step 2: Library will be automatically unloaded when dropped
            log::debug!("Unloading DLL...");
            // The Drop implementation of Library handles FreeLibrary
            log::debug!("DLL unloaded");

            log::debug!("=== Windows VST3 MODULE CLEANUP COMPLETE ===");
        }
    }
}

/// Windows module loader implementation
pub struct WindowsModuleLoader;

impl ModuleLoader for WindowsModuleLoader {
    fn load(path: &Path) -> Result<Box<dyn VstModule>> {
        let module = WindowsModule::load_internal(path)?;
        Ok(Box::new(module))
    }
}
