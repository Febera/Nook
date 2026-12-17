//! Verificação de capítulos novos (ao abrir o app e a cada 30 min, mais o botão "Verificar agora").
//!
//! Busca de novo a lista de capítulos de cada obra (menos as de "Abandonado"), poucas de cada vez
//! para não sobrecarregar os sites, e devolve o que mudou. Falha numa obra não para as outras.

use chrono::{DateTime, Utc};
use domain::{ChapterNumber, LibraryEntry, MangaId, ReadingList};
use futures::{StreamExt, stream};
use serde::Serialize;

use crate::{AppError, LibraryService};

/// Quantas obras são consultadas ao mesmo tempo.
const PARALLEL: usize = 3;

#[derive(Debug, Clone, Serialize)]
pub struct NewChapters {
    pub id: MangaId,
    pub title: String,
    pub list: ReadingList,
    /// Último capítulo gratuito antes e depois da verificação.
    pub before: Option<ChapterNumber>,
    pub latest: ChapterNumber,
    /// Capítulos gratuitos ainda não lidos depois da verificação.
    pub unread: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateReport {
    pub checked: usize,
    pub failed: Vec<(MangaId, String)>,
    pub new: Vec<NewChapters>,
    pub finished_at: DateTime<Utc>,
}

impl UpdateReport {
    /// Só as obras que entram no carrossel/notificação: "Acompanhando" com capítulo novo.
    pub fn following(&self) -> impl Iterator<Item = &NewChapters> {
        self.new.iter().filter(|n| n.list == ReadingList::Following)
    }
}

impl LibraryService {
    pub async fn check_updates(&self) -> Result<UpdateReport, AppError> {
        let entries: Vec<LibraryEntry> = self
            .list()
            .await?
            .into_iter()
            .filter(|e| e.list != ReadingList::Dropped)
            .collect();
        let checked = entries.len();

        let results: Vec<(LibraryEntry, Result<LibraryEntry, AppError>)> = stream::iter(entries)
            .map(|before| async move {
                let after = self.refresh(before.id).await.map(|(e, _)| e);
                (before, after)
            })
            .buffer_unordered(PARALLEL)
            .collect()
            .await;

        let mut report = UpdateReport {
            checked,
            failed: vec![],
            new: vec![],
            finished_at: Utc::now(),
        };
        for (before, after) in results {
            match after {
                Ok(after) => {
                    if let Some(latest) = after.latest_chapter
                        && before.latest_chapter.is_none_or(|b| latest > b)
                    {
                        report.new.push(NewChapters {
                            id: after.id,
                            title: after.title.clone(),
                            list: after.list,
                            before: before.latest_chapter,
                            latest,
                            unread: after.unread_count,
                        });
                    }
                }
                Err(e) => {
                    tracing::warn!(id = %before.id, title = %before.title, error = %e, "atualização falhou");
                    report.failed.push((before.id, e.to_string()));
                }
            }
        }
        tracing::info!(
            checked = report.checked,
            new = report.new.len(),
            failed = report.failed.len(),
            "verificação de atualizações concluída"
        );
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::{FakeSource, URL, sources_and_service};
    use domain::{ChapterNumber, ReadingList};

    #[tokio::test]
    async fn reports_new_chapters_and_failures() {
        let (main, _, svc) = sources_and_service(FakeSource::new(&[1.0, 2.0]), FakeSource::vortex("x", &[]));
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        svc.set_list(e.id, ReadingList::Following).await.unwrap();

        let r = svc.check_updates().await.unwrap();
        assert_eq!((r.checked, r.new.len(), r.failed.len()), (1, 0, 0), "nada novo");

        main.set_chapters(&[1.0, 2.0, 3.0, 4.0]);
        let r = svc.check_updates().await.unwrap();
        assert_eq!(r.following().count(), 1);
        let n = &r.new[0];
        assert_eq!(
            (n.before, n.latest),
            (ChapterNumber::new(2.0), ChapterNumber::new(4.0).unwrap())
        );
        assert_eq!(n.unread, 4);

        main.set_fail(true);
        let r = svc.check_updates().await.unwrap();
        assert_eq!((r.new.len(), r.failed.len()), (0, 1));
    }

    #[tokio::test]
    async fn skips_dropped() {
        let (_, _, svc) = sources_and_service(FakeSource::new(&[1.0]), FakeSource::vortex("x", &[]));
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        svc.set_list(e.id, ReadingList::Dropped).await.unwrap();
        assert_eq!(svc.check_updates().await.unwrap().checked, 0);
    }
}
