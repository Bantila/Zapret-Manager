use std::io;
use winreg::{RegKey, enums::*};
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "ZapretManager";
fn command() -> io::Result<String> {
    let exe = std::env::current_exe()?;
    Ok(format!("\"{}\" --login", exe.display()))
}
pub fn enabled() -> bool {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN);
    key.and_then(|k| k.get_value::<String, _>(NAME))
        .is_ok_and(|v| Some(v) == command().ok())
}
fn change(key: &RegKey, on: bool) -> io::Result<()> {
    if on {
        let cmd = command()?;
        if cmd.encode_utf16().count() >= 260 {
            return Err(io::Error::other("Слишком длинный путь для автозапуска"));
        }
        key.set_value(NAME, &cmd)
    } else if key
        .get_value::<String, _>(NAME)
        .ok()
        .is_some_and(|s| Some(s) == command().ok())
    {
        key.delete_value(NAME)
    } else {
        Ok(())
    }
}
pub fn set(on: bool) -> io::Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    change(&key, on)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn isolated_registry() {
        let hk = RegKey::predef(HKEY_CURRENT_USER);
        let tmp = format!(r"Software\ZapretManagerTest-{}", std::process::id());
        let (key, _) = hk.create_subkey(&tmp).unwrap();
        change(&key, true).unwrap();
        assert_eq!(
            key.get_value::<String, _>(NAME).unwrap(),
            command().unwrap()
        );
        change(&key, false).unwrap();
        assert!(key.get_value::<String, _>(NAME).is_err());
        drop(key);
        hk.delete_subkey(tmp).unwrap();
    }
}
