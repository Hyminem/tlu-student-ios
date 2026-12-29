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

fn sanitize_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect()
}

fn pinned_path_for(student_code: Option<&str>) -> TluResult<PathBuf> {
    if let Some(code) = student_code {
        let clean = sanitize_code(code);
        if !clean.is_empty() {
            return Ok(app_dir()?.join(format!("pinned_{clean}.json")));
        }
    }
    Ok(app_dir()?.join(PINNED_FILE))
}

/// Persist the pinned registration list for a specific student account.
pub fn save_pinned_courses_for(student_code: Option<&str>, items: &[PinnedCourse]) -> TluResult<()> {
    let path = pinned_path_for(student_code)?;
    let json = serde_json::to_string(items).map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))
}

/// Load pinned classes for a specific student account (falling back to legacy `pinned_courses.json` once).
pub fn load_pinned_courses_for(student_code: Option<&str>) -> Vec<PinnedCourse> {
    if let Ok(path) = pinned_path_for(student_code) {
        if path.exists() {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(items) = serde_json::from_str::<Vec<PinnedCourse>>(&raw) {
                    return items;
                }
            }
        }
    }
    // Backward compatibility fallback for legacy single-account pinned_courses.json
    if student_code.is_some() {
        if let Ok(legacy) = pinned_path_for(None) {
            if legacy.exists() {
                if let Ok(raw) = fs::read_to_string(&legacy) {
                    if let Ok(items) = serde_json::from_str::<Vec<PinnedCourse>>(&raw) {
                        return items;
                    }
                }
            }
        }
    }
    Vec::new()
}

const LOG_FILE: &str = "app_logs.json";
const LAST_PROFILE_FILE: &str = "last_profile.json";
const LEGACY_SAVED_ACCOUNT_FILE: &str = "saved_account.json";
const SAVED_ACCOUNTS_FILE: &str = "saved_accounts.json";

/// Student account stored locally inside the iOS app sandbox so the user can switch
/// between multiple saved accounts with 1 tap and automatically renew tokens on 401 resets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedAccountCredentials {
    #[serde(default)]
    pub person_id: i64,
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

fn legacy_saved_account_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(LEGACY_SAVED_ACCOUNT_FILE))
}

fn saved_accounts_path() -> TluResult<PathBuf> {
    Ok(app_dir()?.join(SAVED_ACCOUNTS_FILE))
}

fn write_saved_accounts(accounts: &[SavedAccountCredentials]) -> TluResult<()> {
    let path = saved_accounts_path()?;
    let json = serde_json::to_string(accounts).map_err(|e| TluError::Storage(e.to_string()))?;
    fs::write(path, json).map_err(|e| TluError::Storage(e.to_string()))
}

/// Load all locally saved student accounts (migrating legacy single-account file automatically).
pub fn load_saved_accounts() -> Vec<SavedAccountCredentials> {
    if let Ok(path) = saved_accounts_path() {
        if path.exists() {
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(list) = serde_json::from_str::<Vec<SavedAccountCredentials>>(&raw) {
                    return list;
                }
            }
        }
    }
    if let Ok(legacy) = legacy_saved_account_path() {
        if legacy.exists() {
            if let Ok(raw) = fs::read_to_string(&legacy) {
                if let Ok(single) = serde_json::from_str::<SavedAccountCredentials>(&raw) {
                    let list = vec![single];
                    let _ = write_saved_accounts(&list);
                    let _ = fs::remove_file(&legacy);
                    return list;
                }
            }
        }
    }
    Vec::new()
}

/// Add or update a student account in the saved accounts list (moving it to the top)
/// WITHOUT overwriting or removing other saved accounts.
pub fn upsert_saved_account(mut creds: SavedAccountCredentials) -> TluResult<Vec<SavedAccountCredentials>> {
    let mut list = load_saved_accounts();
    if let Some(pos) = list.iter().position(|a| {
        a.student_code.eq_ignore_ascii_case(&creds.student_code)
            && a.base_url.eq_ignore_ascii_case(&creds.base_url)
    }) {
        let existing = list.remove(pos);
        if creds.class_name.is_empty() && !existing.class_name.is_empty() {
            creds.class_name = existing.class_name;
        }
        if creds.student_name.is_empty() && !existing.student_name.is_empty() {
            creds.student_name = existing.student_name;
        }
        if creds.person_id == 0 && existing.person_id > 0 {
            creds.person_id = existing.person_id;
        }
    }
    list.insert(0, creds);
    write_saved_accounts(&list)?;
    Ok(list)
}

/// Remove a single saved student account by `(student_code, base_url)`.
pub fn remove_saved_account(student_code: &str, base_url: &str) -> TluResult<Vec<SavedAccountCredentials>> {
    let mut list = load_saved_accounts();
    list.retain(|a| {
        !(a.student_code.eq_ignore_ascii_case(student_code)
            && (base_url.is_empty() || a.base_url.eq_ignore_ascii_case(base_url)))
    });
    write_saved_accounts(&list)?;
    Ok(list)
}

/// Delete all locally saved student accounts.
pub fn clear_saved_accounts() {
    for path_res in [saved_accounts_path(), legacy_saved_account_path()] {
        if let Ok(path) = path_res {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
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

/// Load last known `StudentUser` matching `student_code` (checks `saved_accounts.json` first, then `last_profile.json`).
pub fn load_last_profile(student_code: &str) -> Option<crate::models::StudentUser> {
    if let Some(acc) = load_saved_accounts()
        .into_iter()
        .find(|a| a.student_code.eq_ignore_ascii_case(student_code.trim()) && a.person_id > 0)
    {
        return Some(crate::models::StudentUser {
            person_id: acc.person_id,
            student_code: acc.student_code,
            full_name: acc.student_name,
            class_name: acc.class_name,
            email: String::new(),
        });
    }
    let path = last_profile_path().ok()?;
    let raw = fs::read_to_string(path).ok()?;
    let user = serde_json::from_str::<crate::models::StudentUser>(&raw).ok()?;
    if user.student_code.eq_ignore_ascii_case(student_code.trim()) && user.person_id > 0 {
        Some(user)
    } else {
        None
    }
}

/// Delete all locally cached application data (session, saved accounts, offline cache, pinned lists, profile cache, logs).
/// Required to satisfy App Store privacy & on-device data deletion controls.
pub fn clear_all_local_data() -> TluResult<()> {
    if let Ok(dir) = app_dir() {
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_file() {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
    Ok(())
}
