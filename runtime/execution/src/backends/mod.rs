#[cfg(target_os = "linux")]
pub mod linux;
pub mod macos;
pub mod oci;
pub mod wasm;
#[cfg(target_os = "windows")]
pub mod windows;

/// Return the real platform backend for the current operating system.
/// Unsupported platforms fail closed by returning `None`.
pub fn default_backend() -> Option<Box<dyn crate::core::PlatformBackend>> {
    #[cfg(target_os = "linux")]
    {
        Some(Box::new(linux::LinuxBackend::new()))
    }
    #[cfg(target_os = "windows")]
    {
        Some(Box::new(windows::WindowsBackend::new()))
    }
    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    {
        None
    }
}
