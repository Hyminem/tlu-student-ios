use std::fs;
use std::path::PathBuf;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::error::{TluError, TluResult};
use crate::models::{RegistrationPeriodData, SavedSession};

const APP_DIR_NAME: &str = "tlu_student_ios";
const SESSION_FILE: &str = "session.json";
const REG_CACHE_FILE: &str = "registration_cache.json";

/// Offline cached registration period data so the student can queue and submit
/// courses even when `findByPeriod` is congested or returning 502/504.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CachedRegistration {
    pub saved_at_ms: i64,
    pub period_id: i64,
    pub data: RegistrationPeriodData,
}

fn app_dir() -> TluResult<PathBuf> {
    let base = dirs::data_local_dir()
        .or_else(dirs::home_dir)
        .ok_or_else(|| TluError::Storage("Không tìm thấy thư mục lưu dữ liệu".to_string()))?;
    let dir = base.join(APP_DIR_NAME);
    fs::create_dir_all(&dir).map_err(|e| TluError::Storage(e.to_string()))?;
    Ok(dir)
}

fn session_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(SESSION_FILE))
}

fn reg_cache_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(REG_CACHE_FILE))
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

/// Cache registration period data locally for instant access during portal congestion.
pub fn save_registration_cache(data: &RegistrationPeriodData) -> TluResult<CachedRegistration> {
    let cached = CachedRegistration {
        saved_at_ms: Utc::now().timestamp_millis(),
        period_id: data.period_id,
        data: data.clone(),
    };
    let path = reg_cache_path()?;
    let json =
        serde_json::to_string(&cached).map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))?;
    Ok(cached)
}

/// Load the most recently cached registration data (matching `period_id` if specified).
pub fn load_registration_cache(period_id: Option<i64>) -> TluResult<Option<CachedRegistration>> {
    let path = reg_cache_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|e| TluError::Storage(e.to_string()))?;
    let cached = serde_json::from_str::<CachedRegistration>(&raw)
        .map_err(|e| TluError::Storage(e.to_string()))?;
    if let Some(pid) = period_id {
        if pid != 0 && cached.period_id != pid {
            return Ok(None);
        }
    }
    Ok(Some(cached))
}

const PINNED_FILE: &str = "pinned_courses.json";

/// A course class pinned by the student (typically the day before registration opens),
/// storing its complete `RegistrationClass` + `raw_json` so hunting works even if the portal is congested.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PinnedCourse {
    pub period_id: i64,
    pub class: crate::models::RegistrationClass,
}

fn pinned_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(PINNED_FILE))
}

/// Persist the user's pinned registration list to local device storage.
pub fn save_pinned_courses(items: &[PinnedCourse]) -> TluResult<()> {
    let path = pinned_path()?;
    let json = serde_json::to_string(items).map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))
}

/// Load previously pinned classes from local device storage.
pub fn load_pinned_courses() -> TluResult<Vec<PinnedCourse>> {
    let path = pinned_path()?;
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path).map_err(|e| TluError::Storage(e.to_string()))?;
    let items = serde_json::from_str::<Vec<PinnedCourse>>(&raw)
        .map_err(|e| TluError::Storage(e.to_string()))?;
    Ok(items)
}


const LOG_FILE: &str = "app_logs.json";
const LAST_PROFILE_FILE: &str = "last_profile.json";
const SAVED_ACCOUNT_FILE: &str = "saved_account.json";

/// Student account stored locally inside the iOS app sandbox so the app remembers
/// student name, class, student code, and can automatically renew tokens on 401 session resets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAccountCredentials {
    pub student_code: String,
    pub student_name: String,
    #[serde(default)]
    pub class_name: String,
    pub password: String,
    pub base_url: String,
}

/// Path for persisted diagnostic log file inside the app sandbox.
pub fn log_file_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(LOG_FILE))
}

fn last_profile_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(LAST_PROFILE_FILE))
}

fn saved_account_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(SAVED_ACCOUNT_FILE))
}

/// Persist student account (name, class, student code, password, portal URL) locally inside app sandbox.
pub fn save_saved_account(creds: &SavedAccountCredentials) -> TluResult<()> {
    let path = saved_account_path()?;
    let json = serde_json::to_string(creds).map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))
}

/// Load locally saved student account (name, class, student code, password, portal URL), if present.
pub fn load_saved_account() -> Option<SavedAccountCredentials> {
    let path = saved_account_path().ok()?;
    let raw = fs::read_to_string(path).ok()?;
    serde_json::from_str::<SavedAccountCredentials>(&raw).ok()
}

/// Delete locally saved student account file.
pub fn clear_saved_account() {
    if let Ok(path) = saved_account_path() {
        if path.exists() {
            let _ = fs::remove_file(path);
        }
    }
}

/// Save last known `StudentUser` (including `person_id`) locally so rush-hour re-login
/// can jump straight into course registration without waiting on `getCurrentUser`.
pub fn save_last_profile(user: &crate::models::StudentUser) -> TluResult<()> {
    let path = last_profile_path()?;
    let json = serde_json::to_string(user).map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))
}

/// Load last known `StudentUser` if its `student_code` matches.
pub fn load_last_profile(student_code: &str) -> Option<crate::models::StudentUser> {
    let path = last_profile_path().ok()?;
    let raw = fs::read_to_string(path).ok()?;
    let user = serde_json::from_str::<crate::models::StudentUser>(&raw).ok()?;
    if user.student_code.eq_ignore_ascii_case(student_code.trim()) && user.person_id > 0 {
        Some(user)
    } else {
        None
    }
}

/// Delete all locally cached application data (session, saved account, offline registration cache, pinned list, profile cache, logs).
/// Required to satisfy App Store privacy & on-device data deletion controls.
pub fn clear_all_local_data() -> TluResult<()> {
    for path_res in [
        session_path(),
        saved_account_path(),
        reg_cache_path(),
        pinned_path(),
        last_profile_path(),
        log_file_path(),
    ] {
        if let Ok(path) = path_res {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
        }
    }
    Ok(())
}
