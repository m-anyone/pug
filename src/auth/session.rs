use anyhow::Result;
use rand::RngCore;
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

use super::{Accounts, SESSION_SECONDS, password, validate_username};

#[cfg(test)]
mod tests;

fn digest(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

impl Accounts {
    pub async fn login(&self, username: &str, password: String) -> Result<Option<String>> {
        if validate_username(username).is_err() || password.len() > 1024 {
            return Ok(None);
        }
        let (user, hash, revision): (String, String, i64) = sqlx::query_as(
            "SELECT username, password_hash, revision FROM main.administrator WHERE id = 1",
        )
        .fetch_one(&self.0)
        .await?;
        if !password::verify(password, hash).await? || username != user {
            return Ok(None);
        }
        self.issue_session(revision).await
    }

    async fn issue_session(&self, revision: i64) -> Result<Option<String>> {
        let mut random = [0; 32];
        rand::rngs::OsRng.fill_bytes(&mut random);
        let token = hex::encode(random);
        // Reserve the account and local session stores while rechecking the
        // revision. A CLI reset may have completed during password verification.
        let mut tx = self.0.begin_with("BEGIN IMMEDIATE").await?;
        let result = sqlx::query(
            "INSERT INTO sessions.session (token_hash, expires, admin_revision)
             SELECT ?, unixepoch() + ?, revision FROM main.administrator
             WHERE id = 1 AND revision = ?",
        )
        .bind(digest(&token))
        .bind(SESSION_SECONDS)
        .bind(revision)
        .execute(&mut *tx)
        .await?;
        if result.rows_affected() == 0 {
            return Ok(None);
        }
        sqlx::query(
            "DELETE FROM sessions.session WHERE expires <= unixepoch() OR admin_revision <> ?",
        )
        .bind(revision)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(Some(token))
    }

    pub async fn session(&self, token: &str) -> Result<Option<String>> {
        let mut conn = self.0.acquire().await?;
        Self::session_on(&mut conn, token).await
    }

    // Task writes and account edits reuse their transaction to check revocation.
    pub(crate) async fn session_on(
        conn: &mut SqliteConnection,
        token: &str,
    ) -> Result<Option<String>> {
        if token.len() != 64 {
            return Ok(None);
        }
        Ok(sqlx::query_scalar(
            "SELECT a.username FROM sessions.session s
             JOIN main.administrator a ON a.id = 1 AND a.revision = s.admin_revision
             WHERE s.token_hash = ? AND s.expires > unixepoch()",
        )
        .bind(digest(token))
        .fetch_optional(conn)
        .await?)
    }

    pub async fn renew_session(&self, token: &str) -> Result<Option<String>> {
        if token.len() != 64 {
            return Ok(None);
        }
        // Extend only a live session issued for the current credentials.
        Ok(sqlx::query_scalar(
            "UPDATE sessions.session SET expires = unixepoch() + ?
             WHERE token_hash = ? AND expires > unixepoch()
               AND admin_revision = (SELECT revision FROM main.administrator WHERE id = 1)
             RETURNING (SELECT username FROM main.administrator WHERE id = 1)",
        )
        .bind(SESSION_SECONDS)
        .bind(digest(token))
        .fetch_optional(&self.0)
        .await?)
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        sqlx::query("DELETE FROM sessions.session WHERE token_hash = ?")
            .bind(digest(token))
            .execute(&self.0)
            .await?;
        Ok(())
    }
}
