use std::num::NonZeroU32;
use std::path::Path;

use ring::pbkdf2;
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

const PBKDF2_ITERATIONS: u32 = 210_000;
const SALT_LEN: usize = 16;
const HASH_LEN: usize = 32;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Account {
    pub id: i64,
    pub username: String,
    pub created_at: String,
}

#[derive(Debug, PartialEq)]
pub enum AccountError {
    InvalidUsername,
    WeakPassword,
    AlreadyExists,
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
            Self::Database(err) => write!(f, "account database error: {err}"),
        }
    }
}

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
             created_at TEXT NOT NULL DEFAULT (datetime('now'))
         );",
    )
    .map_err(db_error)?;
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

pub fn create_account(path: &Path, username: &str, password: &str) -> Result<Account, AccountError> {
    let username = username.trim();
    if !valid_username(username) {
        return Err(AccountError::InvalidUsername);
    }
    if password.len() < 8 {
        return Err(AccountError::WeakPassword);
    }
    let hash = hash_password(password)?;
    let conn = open(path)?;
    let inserted = conn.execute(
        "INSERT INTO users (username, password_hash) VALUES (?1, ?2)",
        params![username, hash],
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
    let created_at: String = conn
        .query_row(
            "SELECT created_at FROM users WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    Ok(Account {
        id,
        username: username.to_string(),
        created_at,
    })
}

pub fn verify_account(path: &Path, username: &str, password: &str) -> bool {
    if !path.exists() {
        return false;
    }
    let Ok(conn) = open(path) else {
        return false;
    };
    let hash: Option<String> = conn
        .query_row(
            "SELECT password_hash FROM users WHERE username = ?1",
            params![username.trim()],
            |row| row.get(0),
        )
        .optional()
        .ok()
        .flatten();
    let Some(hash) = hash else {
        return false;
    };
    verify_password(&hash, password)
}

pub fn list_accounts(path: &Path) -> Result<Vec<Account>, AccountError> {
    let conn = open(path)?;
    let mut stmt = conn
        .prepare("SELECT id, username, created_at FROM users ORDER BY username")
        .map_err(db_error)?;
    let rows = stmt
        .query_map([], |row| {
            Ok(Account {
                id: row.get(0)?,
                username: row.get(1)?,
                created_at: row.get(2)?,
            })
        })
        .map_err(db_error)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(db_error)?);
    }
    Ok(out)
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
}
