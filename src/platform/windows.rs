use super::*;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, *},
    Storage::FileSystem::*,
    System::{Threading::*, WindowsProgramming::GetComputerNameW},
};
pub fn hostname() -> String {
    let mut buf = [0u16; 256];
    let mut n = 256;
    // SAFETY: n is the capacity of the writable UTF-16 buffer in code units.
    if unsafe { GetComputerNameW(buf.as_mut_ptr(), &mut n) } == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..n as usize])
}
pub fn cpus() -> u32 {
    // SAFETY: 0xffff requests the total across all processor groups.
    unsafe { GetActiveProcessorCount(0xffff) }
}
pub fn rss() -> u64 {
    // SAFETY: The current process pseudo-handle remains valid during the RSS query.
    crate::memory::windows::rss(unsafe { GetCurrentProcess() })
}
pub fn disks(_: &str) -> Vec<Value> {
    ('A'..='Z')
        .filter_map(|c| {
            let path = format!("{c}:\\");
            let wide: Vec<_> = path.encode_utf16().chain([0]).collect();
            let (mut available, mut total) = (0, 0);
            // SAFETY: wide is NUL-terminated and both output integers are live and disjoint.
            unsafe {
                if GetDriveTypeW(wide.as_ptr()) != 3
                    || GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, null_mut())
                        == 0
                {
                    return None;
                }
            }
            Some(json!({"path":path,"available":available,"total":total}))
        })
        .collect()
}
pub fn ports() -> Vec<Port> {
    let Ok(out) = std::process::Command::new("netstat").arg("-ano").output() else {
        return vec![];
    };
    super::netstat(&String::from_utf8_lossy(&out.stdout))
}
pub(crate) fn owned(path: &std::path::Path, m: &std::fs::Metadata) -> bool {
    use std::os::windows::{ffi::OsStrExt, fs::MetadataExt};
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return false;
    }
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: The NUL-terminated path, aligned token buffer and security descriptor
    // stay live through EqualSid. Only successful queries supply SID pointers.
    unsafe {
        let mut token = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut bytes = 0;
        GetTokenInformation(token, TokenUser, null_mut(), 0, &mut bytes);
        let mut buf = vec![0usize; (bytes as usize).div_ceil(size_of::<usize>())];
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), bytes, &mut bytes);
        CloseHandle(token);
        if ok == 0 {
            return false;
        }
        let mut owner = null_mut();
        let mut sd = null_mut();
        if GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut sd,
        ) != 0
        {
            return false;
        }
        let user = &*buf.as_ptr().cast::<TOKEN_USER>();
        let same = !owner.is_null() && EqualSid(owner, user.User.Sid) != 0;
        LocalFree(sd);
        same
    }
}
