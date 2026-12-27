use std::path::Path;

#[cfg(target_os = "linux")]
pub fn throw_away(path: &Path) -> Result<(), String> {
    use gtk::gio::prelude::FileExt;
    use gtk::gio::{Cancellable, File};

    File::for_path(path).trash(None::<&Cancellable>).map_err(|error| error.message().to_owned())
}

#[cfg(windows)]
pub fn throw_away(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW,
        SHFileOperationW,
    };

    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags = FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    let mut order =
        SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: from.as_ptr(), fFlags: flags as u16, ..SHFILEOPSTRUCTW::default() };
    let answer = unsafe { SHFileOperationW(&mut order) };
    if answer != 0 {
        return Err(format!("Windows answered {answer:#x}"));
    }
    if order.fAnyOperationsAborted != 0 { Err("it was cancelled".into()) } else { Ok(()) }
}
