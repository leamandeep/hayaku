use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::path::Path;

use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

const PBKDF2_ITERATIONS: u32 = 210_000;
const SALT_LEN: usize = 16;
const HASH_LEN: usize = 32;

pub const DEFAULT_ADMIN_USER: &str = "admin";
pub const DEFAULT_ADMIN_PASSWORD: &str = "123456";

/// Services a user can be granted access to. Levels are hierarchical:
/// none < read < write < delete.
pub const SERVICES: &[&str] = &["wms", "wmts", "wfs", "wcs", "ogcapi", "tiles"];
const LEVELS: &[&str] = &["none", "read", "write", "delete"];

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Account {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub permissions: BTreeMap<String, String>,
    /// Workspaces this user may access. Empty means none (admins bypass).
    pub workspaces: Vec<String>,
    /// Layer restrictions as `workspace/layer`. Empty means every layer in allowed workspaces.
    pub layers: Vec<String>,
    pub created_at: String,
}

impl Account {
    pub fn is_admin(&self) -> bool {
        self.role == "admin"
    }

    /// Check whether this account may perform `action` (read/write/delete) on `service`.
    pub fn allows(&self, service: &str, action: &str) -> bool {
        if self.is_admin() {
            return true;
        }
        let granted = rank(self.permissions.get(service).map(String::as_str).unwrap_or("none"));
        let needed = match action {
            "read" => 1,
            "write" => 2,
            "delete" => 3,
            _ => return false,
        };
        granted >= needed
    }

    pub fn can_access_workspace(&self, workspace: &str) -> bool {
        self.is_admin() || self.workspaces.iter().any(|w| w == workspace)
    }

    pub fn can_access_layer(&self, workspace: &str, layer: &str) -> bool {
        if self.is_admin() {
            return true;
        }
        if !self.can_access_workspace(workspace) {
            return false;
        }
        if self.layers.is_empty() {
            return true;
        }
        self.layers
            .iter()
            .any(|entry| entry == &format!("{workspace}/{layer}"))
    }

    /// Check service permission plus workspace/layer access.
    pub fn allows_resource(
        &self,
        service: &str,
        action: &str,
        workspace: Option<&str>,
        layer: Option<&str>,
    ) -> bool {
        if !self.allows(service, action) {
            return false;
        }
        if self.is_admin() {
            return true;
        }
        let Some(workspace) = workspace else {
            return true;
        };
        if !self.workspaces.iter().any(|w| w == workspace) {
            return false;
        }
        let Some(layer) = layer else {
            return true;
        };
        if self.layers.is_empty() {
            return true;
        }
        self.layers
            .iter()
            .any(|entry| entry == &format!("{workspace}/{layer}"))
    }
}

fn rank(level: &str) -> u8 {
    match level {
        "read" => 1,
        "write" => 2,
        "delete" => 3,
        _ => 0,
    }
}

fn sanitize_permissions(input: BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (service, level) in input {
        if SERVICES.contains(&service.as_str()) && LEVELS.contains(&level.as_str()) && level != "none" {
            out.insert(service, level);
        }
    }
    out
}

fn sanitize_names(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = items
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.contains('\n'))
        .collect();
    out.sort();
    out.dedup();
    out
}

fn sanitize_layers(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = items
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| {
            let mut parts = s.split('/');
            matches!((parts.next(), parts.next(), parts.next()), (Some(a), Some(b), None) if !a.is_empty() && !b.is_empty())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

#[derive(Debug, PartialEq)]
pub enum AccountError {
    InvalidUsername,
    WeakPassword,
    AlreadyExists,
    NotFound,
    InvalidPassword,
    Database(String),
}

impl std::fmt::Display for AccountError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidUsername => write!(
                f,
                "username must be 3–32 characters: letters, digits, dot, dash or underscore"
            ),
            Self::WeakPassword => write!(f, "password must be at least 8 characters"),
            Self::AlreadyExists => write!(f, "an account with that username already exists"),
            Self::NotFound => write!(f, "account not found"),
            Self::InvalidPassword => write!(f, "current password is incorrect"),
            Self::Database(err) => write!(f, "account database error: {err}"),
        }
    }
}

impl std::error::Error for AccountError {}

fn db_error(err: rusqlite::Error) -> AccountError {
    AccountError::Database(err.to_string())
}

fn open(path: &Path) -> Result<Connection, AccountError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| AccountError::Database(e.to_string()))?;
        }
    }
    let conn = Connection::open(path).map_err(db_error)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         CREATE TABLE IF NOT EXISTS users (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             username TEXT NOT NULL UNIQUE COLLATE NOCASE,
             password_hash TEXT NOT NULL,
             role TEXT NOT NULL DEFAULT 'user',
             permissions TEXT NOT NULL DEFAULT '{}',
             workspaces TEXT NOT NULL DEFAULT '[]',
             layers TEXT NOT NULL DEFAULT '[]',
             created_at TEXT NOT NULL DEFAULT (datetime('now'))
         );",
    )
    .map_err(db_error)?;
    // Migrate databases created before roles/permissions existed.
    let mut stmt = conn.prepare("PRAGMA table_info(users)").map_err(db_error)?;
    let columns: Vec<String> = stmt
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(db_error)?
        .filter_map(Result::ok)
        .collect();
    drop(stmt);
    if !columns.iter().any(|c| c == "role") {
        conn.execute(
            "ALTER TABLE users ADD COLUMN role TEXT NOT NULL DEFAULT 'user'",
            [],
        )
        .map_err(db_error)?;
    }
    if !columns.iter().any(|c| c == "permissions") {
        conn.execute(
            "ALTER TABLE users ADD COLUMN permissions TEXT NOT NULL DEFAULT '{}'",
            [],
        )
        .map_err(db_error)?;
    }
    if !columns.iter().any(|c| c == "workspaces") {
        conn.execute(
            "ALTER TABLE users ADD COLUMN workspaces TEXT NOT NULL DEFAULT '[]'",
            [],
        )
        .map_err(db_error)?;
    }
    if !columns.iter().any(|c| c == "layers") {
        conn.execute(
            "ALTER TABLE users ADD COLUMN layers TEXT NOT NULL DEFAULT '[]'",
            [],
        )
        .map_err(db_error)?;
    }
    Ok(conn)
}

fn valid_username(username: &str) -> bool {
    let len = username.len();
    (3..=32).contains(&len)
        && username
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    let digit = |b: u8| -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    };
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
        out.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Some(out)
}

fn hash_password(password: &str) -> Result<String, AccountError> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt)
        .map_err(|_| AccountError::Database("cannot generate salt".into()))?;
    let mut hash = [0u8; HASH_LEN];
    let iterations = NonZeroU32::new(PBKDF2_ITERATIONS).expect("non-zero iterations");
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        &salt,
        password.as_bytes(),
        &mut hash,
    );
    Ok(format!("pbkdf2-sha256${PBKDF2_ITERATIONS}${}${}", hex_encode(&salt), hex_encode(&hash)))
}

fn verify_password(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some("pbkdf2-sha256"), Some(iter), Some(salt), Some(hash), None) =
        (parts.next(), parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let Ok(iterations) = iter.parse::<u32>() else {
        return false;
    };
    let Some(iterations) = NonZeroU32::new(iterations) else {
        return false;
    };
    let (Some(salt), Some(hash)) = (hex_decode(salt), hex_decode(hash)) else {
        return false;
    };
    pbkdf2::verify(
        pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        &salt,
        password.as_bytes(),
        &hash,
    )
    .is_ok()
}

pub fn new_session_token() -> String {
    let rng = SystemRandom::new();
    let mut bytes = [0u8; 32];
    rng.fill(&mut bytes).expect("system random available");
    hex_encode(&bytes)
}

fn created_at(conn: &Connection, id: i64) -> Result<String, AccountError> {
    conn.query_row(
        "SELECT created_at FROM users WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )
    .map_err(db_error)
}

fn insert_account(
    path: &Path,
    username: &str,
    password: &str,
    role: &str,
    permissions: BTreeMap<String, String>,
    workspaces: Vec<String>,
    layers: Vec<String>,
) -> Result<Account, AccountError> {
    insert_account_min_len(path, username, password, role, permissions, workspaces, layers, 8)
}

fn insert_account_min_len(
    path: &Path,
    username: &str,
    password: &str,
    role: &str,
    permissions: BTreeMap<String, String>,
    workspaces: Vec<String>,
    layers: Vec<String>,
    min_len: usize,
) -> Result<Account, AccountError> {
    let username = username.trim();
    if !valid_username(username) {
        return Err(AccountError::InvalidUsername);
    }
    if password.len() < min_len {
        return Err(AccountError::WeakPassword);
    }
    let permissions = sanitize_permissions(permissions);
    let workspaces = sanitize_names(workspaces);
    let layers = sanitize_layers(layers);
    let permissions_json = serde_json::to_string(&permissions)
        .map_err(|e| AccountError::Database(e.to_string()))?;
    let workspaces_json = serde_json::to_string(&workspaces)
        .map_err(|e| AccountError::Database(e.to_string()))?;
    let layers_json = serde_json::to_string(&layers)
        .map_err(|e| AccountError::Database(e.to_string()))?;
    let hash = hash_password(password)?;
    let conn = open(path)?;
    let inserted = conn.execute(
        "INSERT INTO users (username, password_hash, role, permissions, workspaces, layers) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![username, hash, role, permissions_json, workspaces_json, layers_json],
    );
    match inserted {
        Ok(_) => {}
        Err(rusqlite::Error::SqliteFailure(err, _))
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            return Err(AccountError::AlreadyExists);
        }
        Err(err) => return Err(db_error(err)),
    }
    let id = conn.last_insert_rowid();
    Ok(Account {
        id,
        username: username.to_string(),
        role: role.to_string(),
        permissions,
        workspaces,
        layers,
        created_at: created_at(&conn, id)?,
    })
}

#[cfg(test)]
pub fn create_account(path: &Path, username: &str, password: &str) -> Result<Account, AccountError> {
    insert_account(path, username, password, "user", BTreeMap::new(), Vec::new(), Vec::new())
}

pub fn create_user(
    path: &Path,
    username: &str,
    password: &str,
    permissions: BTreeMap<String, String>,
    workspaces: Vec<String>,
    layers: Vec<String>,
) -> Result<Account, AccountError> {
    insert_account(path, username, password, "user", permissions, workspaces, layers)
}

fn row_to_account(row: &rusqlite::Row<'_>) -> rusqlite::Result<Account> {
    let permissions_text: String = row.get(3)?;
    let workspaces_text: String = row.get(4)?;
    let layers_text: String = row.get(5)?;
    let permissions = serde_json::from_str(&permissions_text).unwrap_or_default();
    let workspaces = serde_json::from_str(&workspaces_text).unwrap_or_default();
    let layers = serde_json::from_str(&layers_text).unwrap_or_default();
    Ok(Account {
        id: row.get(0)?,
        username: row.get(1)?,
        role: row.get(2)?,
        permissions,
        workspaces,
        layers,
        created_at: row.get(6)?,
    })
}

/// Create the bootstrap admin account when no admin exists yet.
/// Returns the new account and its bootstrap password when it was created.
pub fn ensure_default_admin(path: &Path) -> Result<Option<(Account, String)>, AccountError> {
    let conn = open(path)?;
    let admins: i64 = conn
        .query_row("SELECT COUNT(*) FROM users WHERE role = 'admin'", [], |row| row.get(0))
        .map_err(db_error)?;
    if admins > 0 {
        // One-time upgrade for installs that still use the old published default password.
        let old_hash: Option<String> = conn
            .query_row(
                "SELECT password_hash FROM users WHERE username = ?1 AND role = 'admin'",
                params![DEFAULT_ADMIN_USER],
                |row| row.get(0),
            )
            .optional()
            .map_err(db_error)?;
        if let Some(hash) = old_hash {
            if verify_password(&hash, "hayaku123") {
                let new_hash = hash_password(DEFAULT_ADMIN_PASSWORD)?;
                conn.execute(
                    "UPDATE users SET password_hash = ?1 WHERE username = ?2",
                    params![new_hash, DEFAULT_ADMIN_USER],
                )
                .map_err(db_error)?;
            }
        }
        return Ok(None);
    }
    let existing: Option<i64> = conn
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            params![DEFAULT_ADMIN_USER],
            |row| row.get(0),
        )
        .optional()
        .map_err(db_error)?;
    if let Some(id) = existing {
        conn.execute("UPDATE users SET role = 'admin' WHERE id = ?1", params![id])
            .map_err(db_error)?;
        return Ok(None);
    }
    drop(conn);
    let password = std::env::var("HAYAKU_ADMIN_PASSWORD")
        .ok()
        .filter(|p| p.len() >= 6)
        .unwrap_or_else(|| DEFAULT_ADMIN_PASSWORD.to_string());
    let account = insert_account_min_len(
        path,
        DEFAULT_ADMIN_USER,
        &password,
        "admin",
        BTreeMap::new(),
        Vec::new(),
        Vec::new(),
        6,
    )?;
    Ok(Some((account, password)))
}

pub fn find_account(path: &Path, username: &str) -> Result<Option<Account>, AccountError> {
    if !path.exists() {
        return Ok(None);
    }
    let conn = open(path)?;
    conn.query_row(
        "SELECT id, username, role, permissions, workspaces, layers, created_at FROM users WHERE username = ?1",
        params![username.trim()],
        row_to_account,
    )
    .optional()
    .map_err(db_error)
}

pub fn authenticate(path: &Path, username: &str, password: &str) -> Option<Account> {
    if !path.exists() {
        return None;
    }
    let conn = open(path).ok()?;
    let hash: String = conn
        .query_row(
            "SELECT password_hash FROM users WHERE username = ?1",
            params![username.trim()],
            |row| row.get(0),
        )
        .optional()
        .ok()??;
    if !verify_password(&hash, password) {
        return None;
    }
    conn.query_row(
        "SELECT id, username, role, permissions, workspaces, layers, created_at FROM users WHERE username = ?1",
        params![username.trim()],
        row_to_account,
    )
    .optional()
    .ok()?
}

#[cfg(test)]
pub fn verify_account(path: &Path, username: &str, password: &str) -> bool {
    authenticate(path, username, password).is_some()
}

pub fn list_accounts(path: &Path) -> Result<Vec<Account>, AccountError> {
    let conn = open(path)?;
    let mut stmt = conn
        .prepare("SELECT id, username, role, permissions, workspaces, layers, created_at FROM users ORDER BY username")
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], row_to_account)
        .map_err(db_error)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(db_error)?);
    }
    Ok(out)
}

pub fn update_access(
    path: &Path,
    id: i64,
    permissions: Option<BTreeMap<String, String>>,
    workspaces: Option<Vec<String>>,
    layers: Option<Vec<String>>,
) -> Result<Account, AccountError> {
    let conn = open(path)?;
    let current: Option<Account> = conn
        .query_row(
            "SELECT id, username, role, permissions, workspaces, layers, created_at FROM users WHERE id = ?1",
            params![id],
            row_to_account,
        )
        .optional()
        .map_err(db_error)?;
    let Some(mut account) = current else {
        return Err(AccountError::NotFound);
    };
    if account.is_admin() {
        return Err(AccountError::NotFound);
    }
    if let Some(permissions) = permissions {
        account.permissions = sanitize_permissions(permissions);
    }
    if let Some(workspaces) = workspaces {
        account.workspaces = sanitize_names(workspaces);
    }
    if let Some(layers) = layers {
        account.layers = sanitize_layers(layers);
    }
    let permissions_json = serde_json::to_string(&account.permissions)
        .map_err(|e| AccountError::Database(e.to_string()))?;
    let workspaces_json = serde_json::to_string(&account.workspaces)
        .map_err(|e| AccountError::Database(e.to_string()))?;
    let layers_json = serde_json::to_string(&account.layers)
        .map_err(|e| AccountError::Database(e.to_string()))?;
    conn.execute(
        "UPDATE users SET permissions = ?1, workspaces = ?2, layers = ?3 WHERE id = ?4",
        params![permissions_json, workspaces_json, layers_json, id],
    )
    .map_err(db_error)?;
    Ok(account)
}

pub fn delete_user(path: &Path, id: i64) -> Result<String, AccountError> {
    let conn = open(path)?;
    let account: Option<Account> = conn
        .query_row(
            "SELECT id, username, role, permissions, workspaces, layers, created_at FROM users WHERE id = ?1",
            params![id],
            row_to_account,
        )
        .optional()
        .map_err(db_error)?;
    let Some(account) = account else {
        return Err(AccountError::NotFound);
    };
    if account.is_admin() {
        return Err(AccountError::InvalidUsername);
    }
    conn.execute("DELETE FROM users WHERE id = ?1", params![id])
        .map_err(db_error)?;
    Ok(account.username)
}

pub fn change_password(
    path: &Path,
    username: &str,
    current_password: &str,
    new_password: &str,
) -> Result<(), AccountError> {
    if new_password.len() < 8 {
        return Err(AccountError::WeakPassword);
    }
    if authenticate(path, username, current_password).is_none() {
        return Err(AccountError::InvalidPassword);
    }
    let hash = hash_password(new_password)?;
    let conn = open(path)?;
    let changed = conn
        .execute(
            "UPDATE users SET password_hash = ?1 WHERE username = ?2",
            params![hash, username.trim()],
        )
        .map_err(db_error)?;
    if changed == 0 {
        return Err(AccountError::NotFound);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hayaku-accounts-test-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("users.sqlite")
    }

    #[test]
    fn creates_verifies_and_lists_accounts() {
        let db = temp_db("basic");
        let account = create_account(&db, "alice", "correct-horse").unwrap();
        assert_eq!(account.username, "alice");
        assert_eq!(account.role, "user");
        assert!(verify_account(&db, "alice", "correct-horse"));
        assert!(verify_account(&db, "ALICE", "correct-horse"));
        assert!(!verify_account(&db, "alice", "wrong-password"));
        assert!(!verify_account(&db, "bob", "correct-horse"));
        assert_eq!(list_accounts(&db).unwrap().len(), 1);
        let _ = std::fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn rejects_duplicates_bad_names_and_weak_passwords() {
        let db = temp_db("validation");
        create_account(&db, "alice", "correct-horse").unwrap();
        assert_eq!(
            create_account(&db, "Alice", "correct-horse"),
            Err(AccountError::AlreadyExists)
        );
        assert_eq!(
            create_account(&db, "a", "correct-horse"),
            Err(AccountError::InvalidUsername)
        );
        assert_eq!(
            create_account(&db, "bad name", "correct-horse"),
            Err(AccountError::InvalidUsername)
        );
        assert_eq!(
            create_account(&db, "bob", "short"),
            Err(AccountError::WeakPassword)
        );
        let _ = std::fs::remove_dir_all(db.parent().unwrap());
    }

    #[test]
    fn grants_hierarchical_service_access() {
        let db = temp_db("permissions");
        let mut perms = BTreeMap::new();
        perms.insert("wms".to_string(), "write".to_string());
        perms.insert("wfs".to_string(), "read".to_string());
        perms.insert("unknown".to_string(), "delete".to_string());
        let workspaces = vec!["demo".to_string()];
        let layers = vec!["demo/roads".to_string()];
        let user = create_user(&db, "bob", "correct-horse", perms, workspaces, layers).unwrap();
        assert_eq!(user.permissions.len(), 2);
        assert!(user.allows("wms", "read"));
        assert!(user.allows("wms", "write"));
        assert!(!user.allows("wms", "delete"));
        assert!(user.allows("wfs", "read"));
        assert!(!user.allows("wfs", "write"));
        assert!(!user.allows("wmts", "read"));
        assert!(user.allows_resource("wms", "read", Some("demo"), Some("roads")));
        assert!(!user.allows_resource("wms", "read", Some("demo"), Some("rivers")));
        assert!(!user.allows_resource("wms", "read", Some("other"), Some("roads")));
        assert!(user.allows_resource("wms", "read", Some("demo"), None));
        let updated = update_access(&db, user.id, None, Some(vec!["demo".into()]), Some(vec![])).unwrap();
        assert!(updated.layers.is_empty());
        assert!(updated.allows_resource("wms", "read", Some("demo"), Some("rivers")));

        let (admin, password) = ensure_default_admin(&db).unwrap().unwrap();
        assert_eq!(password, DEFAULT_ADMIN_PASSWORD);
        assert!(authenticate(&db, DEFAULT_ADMIN_USER, &password).is_some());
        assert!(admin.is_admin());
        assert!(admin.allows("wms", "delete"));
        assert!(ensure_default_admin(&db).unwrap().is_none());
        let _ = std::fs::remove_dir_all(db.parent().unwrap());
    }
}
