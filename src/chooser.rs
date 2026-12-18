use super::*;
pub fn choose_json(target: &mut String) {
    choose(target, false, "JSON files\0*.json\0\0")
}
pub fn choose_asset(target: &mut String) {
    choose(target,false,"Theme assets\0*.ico;*.gif;*.png;*.jpg;*.jpeg;*.webp;*.ttf;*.otf;*.mp4;*.webm\0All files\0*.*\0\0")
}
fn choose(target: &mut String, save: bool, kind: &str) {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let mut buffer = vec![0u16; 32768];
    let filter: Vec<u16> = kind.encode_utf16().collect();
    let mut dialog = OPENFILENAMEW::default();
    dialog.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    dialog.lpstrFilter = filter.as_ptr();
    dialog.lpstrFile = buffer.as_mut_ptr();
    dialog.nMaxFile = buffer.len() as u32;
    dialog.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
    // The filter and writable result buffer live until the modal dialog returns.
    let ext: Vec<_> = "json\0".encode_utf16().collect();
    if unsafe {
        if save {
            dialog.lpstrDefExt = ext.as_ptr();
            dialog.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST;
            GetSaveFileNameW(&mut dialog)
        } else {
            GetOpenFileNameW(&mut dialog)
        }
    } != 0
    {
        let n = buffer.iter().position(|&x| x == 0).unwrap_or(buffer.len());
        *target = String::from_utf16_lossy(&buffer[..n]);
    }
}
pub fn choose_dir() -> Option<String> {
    use windows_sys::Win32::UI::Shell::*;
    let mut display = [0u16; 260];
    let title: Vec<u16> = "Choose folder\0".encode_utf16().collect();
    let mut info = BROWSEINFOW {
        hwndOwner: std::ptr::null_mut(),
        pidlRoot: std::ptr::null_mut(),
        pszDisplayName: display.as_mut_ptr(),
        lpszTitle: title.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: None,
        lParam: 0,
        iImage: 0,
    };
    unsafe {
        let pidl = SHBrowseForFolderW(&mut info);
        if pidl.is_null() {
            return None;
        }
        let mut path = [0u16; 260];
        if SHGetPathFromIDListW(pidl, path.as_mut_ptr()) == 0 {
            return None;
        }
        let n = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        Some(String::from_utf16_lossy(&path[..n]))
    }
}
pub fn save_json(v: &Value) -> String {
    let mut p = String::new();
    choose(&mut p, true, "JSON files\0*.json\0\0");
    if p.is_empty() {
        return String::new();
    }
    match std::fs::write(&p, serde_json::to_vec_pretty(v).unwrap()) {
        Ok(_) => format!("Saved {p}"),
        Err(e) => e.to_string(),
    }
}
pub fn load_json() -> Result<Option<(PathBuf, Value)>, String> {
    let mut p = String::new();
    choose_json(&mut p);
    if p.is_empty() {
        return Ok(None);
    }
    let buf = std::fs::read(&p).map_err(|e| e.to_string())?;
    let v = serde_json::from_slice(&buf).map_err(|e| e.to_string())?;
    Ok(Some((PathBuf::from(p), v)))
}
