use std::fs;
use std::path::PathBuf;

use crate::error::{TluError, TluResult};
use crate::models::SavedSession;

const APP_DIR_NAME: &str = "tlu_student_ios";
const SESSION_FILE: &str = "session.json";

fn session_path() -> TluResult<PathBuf> {
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| TluError::Storage("Không tìm thấy thư mục lưu dữ liệu".to_string()))?;
    let dir = base.join(APP_DIR_NAME);
    fs::create_dir_all(&dir).map_err(|e| TluError::Storage(e.to_string()))?;
    Ok(dir.join(SESSION_FILE))
}

/// Persist the current login session to app-local storage.
pub fn save_session(session: &SavedSession) -> TluResult<()> {
    let path = session_path()?;
    let json = serde_json::to_string_pretty(session)
        .map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))
}

/// Load a previously saved login session, if present.
pub fn load_session() -> TluResult<Option<SavedSession>> {
    let path = session_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|e| TluError::Storage(e.to_string()))?;
    let session =
        serde_json::from_str::<SavedSession>(&raw).map_err(|e| TluError::Storage(e.to_string()))?;
    Ok(Some(session))
}

/// Clear saved credentials/token on logout.
pub fn clear_session() -> TluResult<()> {
    let path = session_path()?;
    if path.exists() {
        fs::remove_file(path).map_err(|e| TluError::Storage(e.to_string()))?;
    }
    Ok(())
}
