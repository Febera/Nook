use std::path::Path;
use std::str::FromStr;

use async_trait::async_trait;
use chrono::{DateTime, NaiveDate, Utc};
use domain::{
    AppSettings, ChapterInfo, ChapterNumber, ComickLink, ComickMeta, LibraryEntry, LibraryRepository, MangaId,
    ReaderPrefs, ReadingList, ReleaseDate, RepoError, SeriesInfo, SeriesStatus, SourceId,
};
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteRow};
use sqlx::{Row, SqlitePool};
use url::Url;

/// Migrations em `crates/infra-storage/migrations`, embutidas no binário.
static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");

#[derive(Clone)]
pub struct SqliteRepository {
    pool: SqlitePool,
}

fn db_err(e: impl std::fmt::Display) -> RepoError {
    RepoError(e.to_string())
}

impl SqliteRepository {
    /// Abre (ou cria) o banco no arquivo e aplica as migrations pendentes.
    pub async fn open(path: &Path) -> Result<Self, RepoError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(db_err)?;
        }
        let opts = SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(opts)
            .await
            .map_err(db_err)?;
        MIGRATOR.run(&pool).await.map_err(db_err)?;
        Ok(Self { pool })
    }

    /// Executa um UPDATE que precisa atingir exatamente o mangá `id`.
    async fn exec_one<'q>(
        &self,
        q: sqlx::query::Query<'q, sqlx::Sqlite, sqlx::sqlite::SqliteArguments<'q>>,
        id: MangaId,
    ) -> Result<(), RepoError> {
        if q.execute(&self.pool).await.map_err(db_err)?.rows_affected() == 0 {
            return Err(RepoError(format!("mangá {id} não existe")));
        }
        Ok(())
    }

    /// Banco em memória (testes).
    pub async fn in_memory() -> Result<Self, RepoError> {
        let opts = SqliteConnectOptions::from_str("sqlite::memory:")
            .map_err(db_err)?
            .foreign_keys(true);
        // Uma conexão só: cada conexão em memória seria um banco diferente.
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .map_err(db_err)?;
        MIGRATOR.run(&pool).await.map_err(db_err)?;
        Ok(Self { pool })
    }
}

/// SELECT comum às consultas de entradas, com agregados dos capítulos.
const ENTRY_SELECT: &str = "
    SELECT m.*,
           (SELECT MAX(number) FROM chapters c WHERE c.manga_id = m.id AND c.locked = 0) AS latest_chapter,
           (SELECT COUNT(*)    FROM chapters c WHERE c.manga_id = m.id)                AS chapter_count,
           (SELECT MAX(number) FROM read_chapters r WHERE r.manga_id = m.id)             AS last_read,
           (SELECT MAX(read_at) FROM read_chapters r WHERE r.manga_id = m.id)            AS last_read_at,
           (SELECT COUNT(*)    FROM chapters c
             WHERE c.manga_id = m.id AND c.locked = 0
               AND c.number > COALESCE((SELECT MAX(number) FROM read_chapters r WHERE r.manga_id = m.id), -1))
                                                                                         AS unread_count,
           (SELECT MIN(number) FROM chapters c
             WHERE c.manga_id = m.id AND c.locked = 0
               AND c.number > COALESCE((SELECT MAX(number) FROM read_chapters r WHERE r.manga_id = m.id), -1))
                                                                                         AS next_unread,
           (SELECT released    FROM chapters c WHERE c.manga_id = m.id AND c.locked = 0
             ORDER BY c.number DESC LIMIT 1)                                             AS latest_released,
           (SELECT released_approx FROM chapters c WHERE c.manga_id = m.id AND c.locked = 0
             ORDER BY c.number DESC LIMIT 1)                                             AS latest_released_approx,
           k.rating       AS comick_rating,
           k.rating_count AS comick_votes
    FROM mangas m
    LEFT JOIN comick_links k ON k.manga_id = m.id";

/// O app grava RFC 3339; também aceita o formato do `datetime('now')` do SQLite
/// (caso alguém edite o banco à mão), para uma linha não derrubar a biblioteca inteira.
fn parse_time(s: &str) -> Result<DateTime<Utc>, RepoError> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").map(|n| n.and_utc()))
        .map_err(|e| RepoError(format!("data inválida {s:?}: {e}")))
}

#[cfg(test)]
#[test]
fn parse_time_accepts_both_formats() {
    assert!(parse_time("2026-12-12T03:08:02.123+00:00").is_ok());
    assert!(parse_time("2026-12-12 03:08:02").is_ok());
    assert!(parse_time("ontem").is_err());
}

fn row_to_entry(row: &SqliteRow) -> Result<LibraryEntry, RepoError> {
    let get_str = |c: &str| row.try_get::<String, _>(c).map_err(db_err);
    let get_opt = |c: &str| row.try_get::<Option<String>, _>(c).map_err(db_err);

    let alt_titles: Vec<String> = serde_json::from_str(&get_str("alt_titles")?).unwrap_or_default();
    let number = |v: Option<f64>| v.and_then(ChapterNumber::new);
    Ok(LibraryEntry {
        id: MangaId(row.try_get("id").map_err(db_err)?),
        source: SourceId::from_str(&get_str("source")?).map_err(RepoError)?,
        url: Url::parse(&get_str("url")?).map_err(db_err)?,
        title: get_str("title")?,
        alt_titles,
        cover_url: get_opt("cover_url")?.and_then(|s| Url::parse(&s).ok()),
        status: get_opt("status")?.and_then(|s| SeriesStatus::from_str(&s).ok()),
        kind: get_opt("kind")?,
        list: ReadingList::from_str(&get_str("list")?).unwrap_or_default(),
        last_read: number(row.try_get("last_read").map_err(db_err)?),
        current_chapter: number(row.try_get("current_chapter").map_err(db_err)?),
        last_opened_at: row
            .try_get::<Option<String>, _>("last_opened_at")
            .map_err(db_err)?
            .map(|s| parse_time(&s))
            .transpose()?,
        last_read_at: row
            .try_get::<Option<String>, _>("last_read_at")
            .map_err(db_err)?
            .map(|s| parse_time(&s))
            .transpose()?,
        last_viewed_at: row
            .try_get::<Option<String>, _>("last_viewed_at")
            .map_err(db_err)?
            .map(|s| parse_time(&s))
            .transpose()?,
        next_unread: number(row.try_get("next_unread").map_err(db_err)?),
        unread_count: u32::try_from(row.try_get::<i64, _>("unread_count").map_err(db_err)?).unwrap_or(0),
        latest_release: release_from(row, "latest_released", "latest_released_approx")?,
        #[allow(clippy::cast_possible_truncation)]
        comick_rating: row
            .try_get::<Option<f64>, _>("comick_rating")
            .map_err(db_err)?
            .map(|r| r as f32),
        comick_votes: row
            .try_get::<Option<i64>, _>("comick_votes")
            .map_err(db_err)?
            .and_then(|n| u32::try_from(n).ok()),
        latest_chapter: number(row.try_get("latest_chapter").map_err(db_err)?),
        chapter_count: u32::try_from(row.try_get::<i64, _>("chapter_count").map_err(db_err)?).unwrap_or(0),
        added_at: parse_time(&get_str("added_at")?)?,
        updated_at: parse_time(&get_str("updated_at")?)?,
        checked_at: get_opt("checked_at")?.map(|s| parse_time(&s)).transpose()?,
    })
}

/// Substitui a lista de capítulos do mangá (dentro de uma transação).
async fn write_chapters(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    id: i64,
    chapters: &[ChapterInfo],
) -> Result<(), RepoError> {
    sqlx::query("DELETE FROM chapters WHERE manga_id = ?1")
        .bind(id)
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    for c in chapters {
        let (released, approx) = match c.released {
            Some(ReleaseDate::Exact(d)) => (Some(d.to_string()), 0),
            Some(ReleaseDate::Approximate(dt)) => (Some(dt.date_naive().to_string()), 1),
            None => (None, 0),
        };
        sqlx::query(
            "INSERT OR REPLACE INTO chapters (manga_id, number, title, url, released, released_approx, locked)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(id)
        .bind(c.number.value())
        .bind(&c.title)
        .bind(c.url.as_str())
        .bind(released)
        .bind(approx)
        .bind(i64::from(c.locked))
        .execute(&mut **tx)
        .await
        .map_err(db_err)?;
    }
    Ok(())
}

/// Lê a data de lançamento gravada como `YYYY-MM-DD` + flag de aproximada.
fn release_from(row: &SqliteRow, date_col: &str, approx_col: &str) -> Result<Option<ReleaseDate>, RepoError> {
    let approx = row.try_get::<Option<i64>, _>(approx_col).map_err(db_err)?.unwrap_or(0) == 1;
    Ok(row
        .try_get::<Option<String>, _>(date_col)
        .map_err(db_err)?
        .and_then(|s| NaiveDate::parse_from_str(&s, "%Y-%m-%d").ok())
        .map(|d| {
            if approx {
                ReleaseDate::Approximate(d.and_hms_opt(12, 0, 0).expect("hora válida").and_utc())
            } else {
                ReleaseDate::Exact(d)
            }
        }))
}

fn row_to_chapter(row: &SqliteRow) -> Result<ChapterInfo, RepoError> {
    let released = release_from(row, "released", "released_approx")?;
    Ok(ChapterInfo {
        number: ChapterNumber::new(row.try_get("number").map_err(db_err)?)
            .ok_or_else(|| RepoError("número de capítulo inválido no banco".into()))?,
        title: row.try_get("title").map_err(db_err)?,
        url: Url::parse(&row.try_get::<String, _>("url").map_err(db_err)?).map_err(db_err)?,
        released,
        locked: row.try_get::<i64, _>("locked").map_err(db_err)? != 0,
    })
}

#[async_trait]
impl LibraryRepository for SqliteRepository {
    async fn upsert_series(&self, s: &SeriesInfo) -> Result<MangaId, RepoError> {
        let now = Utc::now().to_rfc3339();
        let alt = serde_json::to_string(&s.alt_titles).map_err(db_err)?;
        let mut tx = self.pool.begin().await.map_err(db_err)?;

        // ON CONFLICT preserva `list`, progresso e `added_at` de quem já existe.
        let id: i64 = sqlx::query_scalar(
            "INSERT INTO mangas (source, url, title, alt_titles, cover_url, status, kind, added_at, updated_at, checked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?8)
             ON CONFLICT(url) DO UPDATE SET
                 title = excluded.title, alt_titles = excluded.alt_titles, cover_url = excluded.cover_url,
                 status = excluded.status, kind = excluded.kind,
                 updated_at = excluded.updated_at, checked_at = excluded.checked_at
             RETURNING id",
        )
        .bind(s.source.as_str())
        .bind(s.url.as_str())
        .bind(&s.title)
        .bind(&alt)
        .bind(s.cover_url.as_ref().map(Url::as_str))
        .bind(s.status.map(SeriesStatus::as_str))
        .bind(&s.kind)
        .bind(&now)
        .fetch_one(&mut *tx)
        .await
        .map_err(db_err)?;

        write_chapters(&mut tx, id, &s.chapters).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(MangaId(id))
    }

    async fn list(&self) -> Result<Vec<LibraryEntry>, RepoError> {
        let rows = sqlx::query(&format!("{ENTRY_SELECT} ORDER BY m.updated_at DESC"))
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        rows.iter().map(row_to_entry).collect()
    }

    async fn get(&self, id: MangaId) -> Result<Option<(LibraryEntry, Vec<ChapterInfo>)>, RepoError> {
        let Some(row) = sqlx::query(&format!("{ENTRY_SELECT} WHERE m.id = ?1"))
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?
        else {
            return Ok(None);
        };
        let entry = row_to_entry(&row)?;
        let chapters = sqlx::query("SELECT * FROM chapters WHERE manga_id = ?1 ORDER BY number DESC")
            .bind(id.0)
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?
            .iter()
            .map(row_to_chapter)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some((entry, chapters)))
    }

    async fn find_by_url(&self, url: &Url) -> Result<Option<MangaId>, RepoError> {
        let id: Option<i64> = sqlx::query_scalar("SELECT id FROM mangas WHERE url = ?1")
            .bind(url.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(id.map(MangaId))
    }

    async fn remove(&self, id: MangaId) -> Result<(), RepoError> {
        sqlx::query("DELETE FROM mangas WHERE id = ?1")
            .bind(id.0)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    async fn set_list(&self, id: MangaId, list: ReadingList) -> Result<(), RepoError> {
        let done = sqlx::query("UPDATE mangas SET list = ?2 WHERE id = ?1")
            .bind(id.0)
            .bind(list.as_str())
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        if done.rows_affected() == 0 {
            return Err(RepoError(format!("mangá {id} não existe")));
        }
        Ok(())
    }

    async fn comick_link(&self, id: MangaId) -> Result<Option<ComickLink>, RepoError> {
        let Some(row) = sqlx::query("SELECT * FROM comick_links WHERE manga_id = ?1")
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?
        else {
            return Ok(None);
        };
        let url_of = |c: &str| -> Result<Option<Url>, RepoError> {
            Ok(row
                .try_get::<Option<String>, _>(c)
                .map_err(db_err)?
                .and_then(|s| Url::parse(&s).ok()))
        };
        let gallery: Vec<Url> =
            serde_json::from_str(&row.try_get::<String, _>("gallery").map_err(db_err)?).unwrap_or_default();
        let rating: Option<f64> = row.try_get("rating").map_err(db_err)?;
        let rating_count: Option<i64> = row.try_get("rating_count").map_err(db_err)?;
        Ok(Some(ComickLink {
            meta: ComickMeta {
                url: url_of("url")?,
                title: row.try_get("title").map_err(db_err)?,
                #[allow(clippy::cast_possible_truncation)]
                rating: rating.map(|r| r as f32),
                rating_count: rating_count.and_then(|n| u32::try_from(n).ok()),
                cover_url: url_of("cover_url")?,
                gallery,
            },
            manual: row.try_get::<i64, _>("manual").map_err(db_err)? != 0,
            fetched_at: parse_time(&row.try_get::<String, _>("fetched_at").map_err(db_err)?)?,
        }))
    }

    async fn mark_viewed(&self, id: MangaId) -> Result<(), RepoError> {
        self.exec_one(
            sqlx::query("UPDATE mangas SET last_viewed_at = ?2 WHERE id = ?1")
                .bind(id.0)
                .bind(Utc::now().to_rfc3339()),
            id,
        )
        .await
    }

    async fn set_current_chapter(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError> {
        self.exec_one(
            sqlx::query(
                "UPDATE mangas SET current_chapter = ?2, last_opened_at = ?3, last_viewed_at = ?3 WHERE id = ?1",
            )
            .bind(id.0)
            .bind(chapter.value())
            .bind(Utc::now().to_rfc3339()),
            id,
        )
        .await
    }

    async fn mark_read(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError> {
        sqlx::query("INSERT OR IGNORE INTO read_chapters (manga_id, number, read_at) VALUES (?1, ?2, ?3)")
            .bind(id.0)
            .bind(chapter.value())
            .bind(Utc::now().to_rfc3339())
            .execute(&self.pool)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(d) if d.is_foreign_key_violation() => RepoError(format!("mangá {id} não existe")),
                _ => db_err(e),
            })?;
        Ok(())
    }

    async fn unmark_read(&self, id: MangaId, chapter: ChapterNumber) -> Result<(), RepoError> {
        sqlx::query("DELETE FROM read_chapters WHERE manga_id = ?1 AND number = ?2")
            .bind(id.0)
            .bind(chapter.value())
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    async fn read_chapters(&self, id: MangaId) -> Result<Vec<ChapterNumber>, RepoError> {
        let rows: Vec<f64> = sqlx::query_scalar("SELECT number FROM read_chapters WHERE manga_id = ?1 ORDER BY number")
            .bind(id.0)
            .fetch_all(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(rows.into_iter().filter_map(ChapterNumber::new).collect())
    }

    async fn switch_source(&self, id: MangaId, series: &SeriesInfo) -> Result<(), RepoError> {
        let taken: Option<i64> = sqlx::query_scalar("SELECT id FROM mangas WHERE url = ?1")
            .bind(series.url.as_str())
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        if taken.is_some_and(|other| other != id.0) {
            return Err(RepoError("essa URL já é de outro mangá da biblioteca".into()));
        }
        let now = Utc::now().to_rfc3339();
        let mut tx = self.pool.begin().await.map_err(db_err)?;
        // Título e títulos alternativos ficam (o vínculo do comick depende deles); o título da
        // nova fonte entra como alternativo.
        let alt: String = sqlx::query_scalar("SELECT alt_titles FROM mangas WHERE id = ?1")
            .bind(id.0)
            .fetch_optional(&mut *tx)
            .await
            .map_err(db_err)?
            .ok_or_else(|| RepoError(format!("mangá {id} não existe")))?;
        let mut alt: Vec<String> = serde_json::from_str(&alt).unwrap_or_default();
        for t in std::iter::once(&series.title).chain(&series.alt_titles) {
            if !alt.contains(t) {
                alt.push(t.clone());
            }
        }
        sqlx::query(
            "UPDATE mangas SET source = ?2, url = ?3, alt_titles = ?4,
                 cover_url = COALESCE(?5, cover_url), status = COALESCE(?6, status), kind = COALESCE(?7, kind),
                 updated_at = ?8, checked_at = ?8
             WHERE id = ?1",
        )
        .bind(id.0)
        .bind(series.source.as_str())
        .bind(series.url.as_str())
        .bind(serde_json::to_string(&alt).map_err(db_err)?)
        .bind(series.cover_url.as_ref().map(Url::as_str))
        .bind(series.status.map(SeriesStatus::as_str))
        .bind(&series.kind)
        .bind(&now)
        .execute(&mut *tx)
        .await
        .map_err(db_err)?;
        write_chapters(&mut tx, id.0, &series.chapters).await?;
        tx.commit().await.map_err(db_err)?;
        Ok(())
    }

    async fn settings(&self) -> Result<Option<AppSettings>, RepoError> {
        let json: Option<String> = sqlx::query_scalar("SELECT value FROM settings WHERE key = 'app'")
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
    }

    async fn save_settings(&self, settings: &AppSettings) -> Result<(), RepoError> {
        sqlx::query("INSERT OR REPLACE INTO settings (key, value) VALUES ('app', ?1)")
            .bind(serde_json::to_string(settings).map_err(db_err)?)
            .execute(&self.pool)
            .await
            .map_err(db_err)?;
        Ok(())
    }

    async fn reader_prefs(&self, id: MangaId) -> Result<Option<ReaderPrefs>, RepoError> {
        let json: Option<Option<String>> = sqlx::query_scalar("SELECT reader_prefs FROM mangas WHERE id = ?1")
            .bind(id.0)
            .fetch_optional(&self.pool)
            .await
            .map_err(db_err)?;
        // JSON inválido (versão antiga, edição manual) = sem ajustes próprios.
        Ok(json.flatten().and_then(|j| serde_json::from_str(&j).ok()))
    }

    async fn save_reader_prefs(&self, id: MangaId, prefs: Option<&ReaderPrefs>) -> Result<(), RepoError> {
        let json = prefs.map(serde_json::to_string).transpose().map_err(db_err)?;
        self.exec_one(
            sqlx::query("UPDATE mangas SET reader_prefs = ?2 WHERE id = ?1")
                .bind(id.0)
                .bind(json),
            id,
        )
        .await
    }

    async fn save_comick_link(&self, id: MangaId, link: &ComickLink) -> Result<(), RepoError> {
        let m = &link.meta;
        sqlx::query(
            "INSERT OR REPLACE INTO comick_links
                 (manga_id, url, title, rating, rating_count, cover_url, gallery, manual, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .bind(id.0)
        .bind(m.url.as_ref().map(Url::as_str))
        .bind(&m.title)
        .bind(m.rating.map(f64::from))
        .bind(m.rating_count.map(i64::from))
        .bind(m.cover_url.as_ref().map(Url::as_str))
        .bind(serde_json::to_string(&m.gallery).map_err(db_err)?)
        .bind(i64::from(link.manual))
        .bind(link.fetched_at.to_rfc3339())
        .execute(&self.pool)
        .await
        .map_err(db_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series(chapters: &[f64]) -> SeriesInfo {
        SeriesInfo {
            source: SourceId::DemonicScans,
            url: Url::parse("https://demonicscans.org/manga/X").unwrap(),
            title: "X".into(),
            alt_titles: vec!["Y".into()],
            cover_url: Url::parse("https://readermc.org/x.jpg").ok(),
            status: Some(SeriesStatus::Ongoing),
            kind: None,
            chapters: chapters
                .iter()
                .map(|&n| ChapterInfo {
                    number: ChapterNumber::new(n).unwrap(),
                    title: Some(format!("Chapter {n}")),
                    url: Url::parse(&format!("https://demonicscans.org/chaptered.php?manga=1&chapter={n}")).unwrap(),
                    released: Some(ReleaseDate::Exact(NaiveDate::from_ymd_opt(2026, 1, 1).unwrap())),
                    locked: false,
                })
                .collect(),
        }
    }

    #[tokio::test]
    async fn list_and_comick_link_survive_resync() {
        let repo = SqliteRepository::in_memory().await.unwrap();
        let id = repo.upsert_series(&series(&[1.0])).await.unwrap();
        repo.set_list(id, ReadingList::Completed).await.unwrap();
        let link = ComickLink {
            meta: ComickMeta {
                url: Url::parse("https://comick.dev/comic/x").ok(),
                title: Some("X".into()),
                rating: Some(9.19),
                rating_count: Some(18295),
                cover_url: None,
                gallery: vec![Url::parse("https://meo.comick.pictures/a.jpg").unwrap()],
            },
            manual: true,
            fetched_at: Utc::now(),
        };
        repo.save_comick_link(id, &link).await.unwrap();
        let listed = repo.list().await.unwrap();
        assert_eq!(
            (
                listed[0].comick_rating.map(|r| (r * 100.0).round()),
                listed[0].comick_votes
            ),
            (Some(919.0), Some(18295))
        );

        // Buscar a obra de novo na fonte não pode apagar lista nem vínculo.
        repo.upsert_series(&series(&[1.0, 2.0])).await.unwrap();
        let (entry, _) = repo.get(id).await.unwrap().unwrap();
        assert_eq!(entry.list, ReadingList::Completed);
        let back = repo.comick_link(id).await.unwrap().unwrap();
        assert!(back.manual);
        assert_eq!(back.meta.rating_count, Some(18295));
        assert_eq!(back.meta.gallery.len(), 1);

        repo.remove(id).await.unwrap();
        assert!(repo.comick_link(id).await.unwrap().is_none(), "apaga em cascata");
        assert!(repo.set_list(id, ReadingList::Reading).await.is_err());
    }

    #[tokio::test]
    async fn progress_and_reader_prefs() {
        let repo = SqliteRepository::in_memory().await.unwrap();
        let id = repo.upsert_series(&series(&[1.0, 2.0, 3.0])).await.unwrap();
        let n = |v| ChapterNumber::new(v).unwrap();

        repo.set_current_chapter(id, n(2.0)).await.unwrap();
        repo.mark_read(id, n(2.0)).await.unwrap();
        repo.mark_read(id, n(2.0)).await.unwrap(); // repetido é ignorado
        let (e, _) = repo.get(id).await.unwrap().unwrap();
        assert_eq!(e.current_chapter, Some(n(2.0)));
        assert_eq!(e.last_read, Some(n(2.0)));
        assert_eq!(repo.read_chapters(id).await.unwrap(), vec![n(2.0)], "o 1 não foi lido");
        repo.mark_read(id, n(3.0)).await.unwrap();
        repo.unmark_read(id, n(3.0)).await.unwrap();
        assert_eq!(
            repo.get(id).await.unwrap().unwrap().0.last_read,
            Some(n(2.0)),
            "desmarcar volta o progresso"
        );
        assert_eq!(e.unread_count, 1, "só o 3 falta");
        assert_eq!(e.next_unread, Some(n(3.0)));
        assert!(e.last_read_at.is_some(), "data do último capítulo lido");
        assert!(e.last_opened_at.is_some());
        assert_eq!(e.last_viewed_at, e.last_opened_at, "abrir capítulo conta como clique");
        repo.mark_viewed(id).await.unwrap();
        assert!(repo.get(id).await.unwrap().unwrap().0.last_viewed_at > e.last_viewed_at);
        assert!(matches!(e.latest_release, Some(ReleaseDate::Exact(_))));
        assert_eq!(e.comick_rating, None);

        assert!(repo.reader_prefs(id).await.unwrap().is_none());
        let prefs = ReaderPrefs {
            zoom: 80,
            ..ReaderPrefs::default()
        };
        repo.save_reader_prefs(id, Some(&prefs)).await.unwrap();
        assert_eq!(repo.reader_prefs(id).await.unwrap(), Some(prefs));
        repo.upsert_series(&series(&[1.0, 2.0, 3.0, 4.0])).await.unwrap();
        assert_eq!(
            repo.reader_prefs(id).await.unwrap(),
            Some(prefs),
            "sobrevive à atualização"
        );
        repo.save_reader_prefs(id, None).await.unwrap();
        assert!(repo.reader_prefs(id).await.unwrap().is_none());

        assert!(repo.mark_read(MangaId(999), n(1.0)).await.is_err());
    }

    #[tokio::test]
    async fn switch_source_keeps_progress_and_settings_roundtrip() {
        let repo = SqliteRepository::in_memory().await.unwrap();
        let id = repo.upsert_series(&series(&[1.0, 2.0])).await.unwrap();
        let other = repo
            .upsert_series(&SeriesInfo {
                url: Url::parse("https://www.webtoons.com/outro").unwrap(),
                ..series(&[1.0])
            })
            .await
            .unwrap();
        repo.set_list(id, ReadingList::Reading).await.unwrap();
        repo.mark_read(id, ChapterNumber::new(2.0).unwrap()).await.unwrap();

        let new = SeriesInfo {
            source: SourceId::Webtoons,
            url: Url::parse("https://www.webtoons.com/nova").unwrap(),
            title: "Outro Nome".into(),
            ..series(&[1.0, 2.0, 3.0])
        };
        repo.switch_source(id, &new).await.unwrap();
        let (e, ch) = repo.get(id).await.unwrap().unwrap();
        assert_eq!(
            (e.source, e.url.as_str()),
            (SourceId::Webtoons, "https://www.webtoons.com/nova")
        );
        assert_eq!(
            (e.list, e.last_read.map(|n| n.value())),
            (ReadingList::Reading, Some(2.0))
        );
        assert_eq!(ch.len(), 3);
        assert!(e.alt_titles.contains(&"Outro Nome".to_string()));

        let taken = SeriesInfo {
            url: Url::parse("https://www.webtoons.com/outro").unwrap(),
            ..new
        };
        assert!(repo.switch_source(id, &taken).await.is_err(), "URL de outro mangá");
        let _ = other;

        assert!(repo.settings().await.unwrap().is_none());
        let s = AppSettings {
            shortcuts: false,
            ..AppSettings::default()
        };
        repo.save_settings(&s).await.unwrap();
        assert_eq!(repo.settings().await.unwrap(), Some(s));
    }

    #[tokio::test]
    async fn upsert_list_get_remove() {
        let repo = SqliteRepository::in_memory().await.unwrap();
        let id = repo.upsert_series(&series(&[1.0, 2.0, 2.5])).await.unwrap();

        let list = repo.list().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].list, ReadingList::PlanToRead);
        assert_eq!(list[0].chapter_count, 3);
        assert_eq!(list[0].latest_chapter.unwrap().to_string(), "2.5");
        assert_eq!(list[0].alt_titles, ["Y"]);

        let (entry, chapters) = repo.get(id).await.unwrap().unwrap();
        assert_eq!(entry.title, "X");
        assert_eq!(
            chapters.first().unwrap().number.to_string(),
            "2.5",
            "mais novo primeiro"
        );

        // Reimportar atualiza capítulos sem duplicar a obra.
        let id2 = repo.upsert_series(&series(&[1.0, 2.0, 2.5, 3.0])).await.unwrap();
        assert_eq!(id, id2);
        assert_eq!(repo.list().await.unwrap()[0].chapter_count, 4);
        assert_eq!(repo.find_by_url(&entry.url).await.unwrap(), Some(id));

        repo.remove(id).await.unwrap();
        assert!(repo.get(id).await.unwrap().is_none());
        assert!(repo.list().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn opens_file_and_reapplies_migrations() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("library.db");
        {
            let repo = SqliteRepository::open(&path).await.unwrap();
            repo.upsert_series(&series(&[1.0])).await.unwrap();
        }
        let repo = SqliteRepository::open(&path).await.unwrap();
        assert_eq!(repo.list().await.unwrap().len(), 1, "dados persistem entre aberturas");
    }
}
