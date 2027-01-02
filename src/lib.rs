pub mod agent;
pub mod db;
pub mod diagnostics;
pub mod elapsed;
pub mod entra;
pub mod export;
#[cfg(test)]
#[expect(dead_code, reason = "Only the editor tests compare regions")]
mod fragments;
pub mod grid;
pub mod helper;
pub mod storage;

pub fn expand_home(path: std::path::PathBuf) -> storage::Result<std::path::PathBuf> {
    let Ok(relative) = path.strip_prefix("~") else {
        return Ok(path);
    };
    let home = std::env::home_dir()
        .filter(|dir| dir.is_absolute())
        .ok_or("Home unavailable. Use an absolute path.")?;
    Ok(home.join(relative))
}
