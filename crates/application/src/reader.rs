//! Leitor: páginas de um capítulo, progresso e listas automáticas, ajustes por mangá.
//!
//! Regras das listas automáticas (só mexem em "Pretendo ler", "Lendo" e "Acompanhando";
//! "Concluído" e "Abandonado" são escolhas do usuário e nunca mudam sozinhas):
//! - Abrir um capítulo que não é o último gratuito → **Lendo**.
//! - Abrir o último, ou terminar o último → **Acompanhando**.
//! - Reler um capítulo já lido não muda a lista.
//!
//! Lido: só o capítulo que o usuário abriu e leu até o fim (pular capítulos não marca os pulados).
//! Progresso (carrossel, "continuar", não lidos): vale o **maior capítulo lido**.

use domain::{ChapterInfo, ChapterNumber, ChapterPages, LibraryEntry, MangaId, ReaderPrefs, ReadingList};
use serde::Serialize;

use crate::{AppError, LibraryService};

/// Ajustes efetivos do leitor + se vieram do mangá (`custom`) ou do padrão global.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ResolvedPrefs {
    pub prefs: ReaderPrefs,
    pub custom: bool,
}

const fn auto_managed(list: ReadingList) -> bool {
    matches!(
        list,
        ReadingList::PlanToRead | ReadingList::Reading | ReadingList::Following
    )
}

/// Lista nova ao abrir o capítulo `n` (ou `None` se não muda).
pub fn list_after_open(entry: &LibraryEntry, n: ChapterNumber) -> Option<ReadingList> {
    if !auto_managed(entry.list) {
        return None;
    }
    let rereading = entry.last_read.is_some_and(|lr| n <= lr);
    if rereading && entry.list != ReadingList::PlanToRead {
        return None;
    }
    let is_last = entry.latest_chapter.is_none_or(|latest| n >= latest);
    let target = if is_last {
        ReadingList::Following
    } else {
        ReadingList::Reading
    };
    (target != entry.list).then_some(target)
}

/// Lista nova ao terminar o capítulo `n`.
pub fn list_after_finish(entry: &LibraryEntry, n: ChapterNumber) -> Option<ReadingList> {
    let is_last = entry.latest_chapter.is_none_or(|latest| n >= latest);
    (auto_managed(entry.list) && is_last && entry.list != ReadingList::Following).then_some(ReadingList::Following)
}

fn find_chapter(chapters: &[ChapterInfo], n: ChapterNumber) -> Result<&ChapterInfo, AppError> {
    chapters
        .iter()
        .find(|c| c.number == n)
        .ok_or_else(|| AppError::ChapterNotFound(n.to_string()))
}

impl LibraryService {
    /// Lista de imagens do capítulo, na ordem de leitura.
    pub async fn pages(&self, id: MangaId, n: ChapterNumber) -> Result<ChapterPages, AppError> {
        let (entry, chapters) = self.get(id).await?;
        let chapter = find_chapter(&chapters, n)?;
        if chapter.locked {
            return Err(AppError::ChapterLocked(n.to_string()));
        }
        Ok(self.sources.get(entry.source).pages(&chapter.url).await?)
    }

    /// Usuário abriu o capítulo `n`: vira o capítulo atual e a lista pode mudar.
    pub async fn open_chapter(&self, id: MangaId, n: ChapterNumber) -> Result<LibraryEntry, AppError> {
        let (entry, chapters) = self.get(id).await?;
        find_chapter(&chapters, n)?;
        self.repo.set_current_chapter(id, n).await?;
        if let Some(list) = list_after_open(&entry, n) {
            tracing::info!(%id, chapter = %n, ?list, "lista automática");
            self.repo.set_list(id, list).await?;
        }
        Ok(self.get(id).await?.0)
    }

    /// Usuário chegou ao fim do capítulo `n`.
    pub async fn finish_chapter(&self, id: MangaId, n: ChapterNumber) -> Result<LibraryEntry, AppError> {
        let (entry, chapters) = self.get(id).await?;
        find_chapter(&chapters, n)?;
        self.repo.mark_read(id, n).await?;
        if let Some(list) = list_after_finish(&entry, n) {
            tracing::info!(%id, chapter = %n, ?list, "lista automática");
            self.repo.set_list(id, list).await?;
        }
        Ok(self.get(id).await?.0)
    }

    /// Botão do olho na lista de capítulos: marca/desmarca só este capítulo.
    /// Não mexe na lista (Lendo/Acompanhando); isso continua vindo da leitura.
    pub async fn set_chapter_read(&self, id: MangaId, n: ChapterNumber, read: bool) -> Result<(), AppError> {
        let (_, chapters) = self.get(id).await?;
        find_chapter(&chapters, n)?;
        if read {
            self.repo.mark_read(id, n).await?;
        } else {
            self.repo.unmark_read(id, n).await?;
        }
        Ok(())
    }

    /// Capítulos marcados como lidos (para os ✓ da página do mangá).
    pub async fn read_chapters(&self, id: MangaId) -> Result<Vec<ChapterNumber>, AppError> {
        self.get(id).await?;
        Ok(self.repo.read_chapters(id).await?)
    }

    pub async fn reader_prefs(&self, id: MangaId) -> Result<ResolvedPrefs, AppError> {
        self.get(id).await?;
        Ok(match self.repo.reader_prefs(id).await? {
            Some(prefs) => ResolvedPrefs { prefs, custom: true },
            None => ResolvedPrefs {
                prefs: self.settings().await?.reader,
                custom: false,
            },
        })
    }

    /// `None` = "Restaurar padrão".
    pub async fn save_reader_prefs(&self, id: MangaId, prefs: Option<ReaderPrefs>) -> Result<ResolvedPrefs, AppError> {
        self.get(id).await?;
        let prefs = prefs.map(ReaderPrefs::sanitized);
        self.repo.save_reader_prefs(id, prefs.as_ref()).await?;
        self.reader_prefs(id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{FakeSource, URL, service, service_with};

    fn n(v: f64) -> ChapterNumber {
        ChapterNumber::new(v).unwrap()
    }

    #[tokio::test]
    async fn opening_and_finishing_move_lists() {
        let svc = service(&[1.0, 2.0, 3.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        assert_eq!(e.list, ReadingList::PlanToRead);

        let e = svc.open_chapter(e.id, n(1.0)).await.unwrap();
        assert_eq!((e.list, e.current_chapter), (ReadingList::Reading, Some(n(1.0))));

        let e = svc.finish_chapter(e.id, n(1.0)).await.unwrap();
        assert_eq!((e.list, e.last_read), (ReadingList::Reading, Some(n(1.0))));

        let e = svc.open_chapter(e.id, n(3.0)).await.unwrap();
        assert_eq!(e.list, ReadingList::Following, "abrir o último → Acompanhando");
        assert_eq!(e.last_read, Some(n(1.0)), "pular para o 3 não marca o 2");
        assert_eq!((e.unread_count, e.next_unread), (2, Some(n(2.0))));

        // Relendo o capítulo 1 depois de ter lido até o 3: continua Acompanhando.
        svc.finish_chapter(e.id, n(3.0)).await.unwrap();
        let e = svc.open_chapter(e.id, n(1.0)).await.unwrap();
        assert_eq!(e.list, ReadingList::Following);
        assert_eq!(e.last_read, Some(n(3.0)));
    }

    #[tokio::test]
    async fn new_chapters_bring_following_back_to_reading() {
        let svc = service(&[1.0, 2.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        svc.open_chapter(e.id, n(2.0)).await.unwrap();
        svc.finish_chapter(e.id, n(2.0)).await.unwrap();
        // Saíram 3 e 4: abrir o 3 (não é o último) volta para Lendo.
        let mut entry = svc.get(e.id).await.unwrap().0;
        entry.latest_chapter = Some(n(4.0));
        assert_eq!(list_after_open(&entry, n(3.0)), Some(ReadingList::Reading));
        assert_eq!(list_after_open(&entry, n(4.0)), None, "já está em Acompanhando");
    }

    #[tokio::test]
    async fn jumping_to_latest_counts_everything_before() {
        let svc = service(&[1.0, 2.0, 3.0, 4.0, 5.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        let e = svc.open_chapter(e.id, n(5.0)).await.unwrap();
        assert_eq!((e.last_read, e.unread_count), (None, 5), "só abrir não marca nada");
        let e = svc.finish_chapter(e.id, n(5.0)).await.unwrap();
        // Progresso pelo maior lido: nada pendente, mas só o 5 está marcado.
        assert_eq!((e.last_read, e.unread_count), (Some(n(5.0)), 0));
        assert_eq!(svc.read_chapters(e.id).await.unwrap(), vec![n(5.0)]);
        // Reabrir um antigo não diminui o progresso.
        let e = svc.open_chapter(e.id, n(2.0)).await.unwrap();
        assert_eq!((e.last_read, e.unread_count), (Some(n(5.0)), 0));
    }

    #[tokio::test]
    async fn eye_toggle_marks_and_unmarks_one_chapter() {
        let svc = service(&[1.0, 2.0, 3.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        svc.set_chapter_read(e.id, n(2.0), true).await.unwrap();
        svc.set_chapter_read(e.id, n(3.0), true).await.unwrap();
        svc.set_chapter_read(e.id, n(3.0), false).await.unwrap();
        assert_eq!(svc.read_chapters(e.id).await.unwrap(), vec![n(2.0)]);
        let e = svc.get(e.id).await.unwrap().0;
        assert_eq!((e.last_read, e.list), (Some(n(2.0)), ReadingList::PlanToRead));
        assert_eq!(
            svc.set_chapter_read(e.id, n(9.0), true).await.unwrap_err().code(),
            "chapter_not_found"
        );
    }

    #[tokio::test]
    async fn manual_lists_are_never_touched() {
        let svc = service(&[1.0, 2.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        svc.set_list(e.id, ReadingList::Dropped).await.unwrap();
        let e = svc.open_chapter(e.id, n(2.0)).await.unwrap();
        let e = svc.finish_chapter(e.id, n(2.0)).await.unwrap();
        assert_eq!(e.list, ReadingList::Dropped);
    }

    #[tokio::test]
    async fn locked_and_missing_chapters() {
        let svc = service_with(FakeSource {
            locked_last: true,
            ..FakeSource::new(&[1.0, 2.0])
        });
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        assert_eq!(e.latest_chapter, Some(n(1.0)), "o pago não conta como último");
        assert_eq!(svc.pages(e.id, n(1.0)).await.unwrap().images.len(), 1);
        assert_eq!(svc.pages(e.id, n(2.0)).await.unwrap_err().code(), "chapter_locked");
        assert_eq!(svc.pages(e.id, n(9.0)).await.unwrap_err().code(), "chapter_not_found");
        // Abrir o capítulo 1 (último gratuito) já é Acompanhando.
        assert_eq!(
            svc.open_chapter(e.id, n(1.0)).await.unwrap().list,
            ReadingList::Following
        );
    }

    #[tokio::test]
    async fn prefs_default_custom_and_reset() {
        let svc = service(&[1.0]);
        let (e, _) = svc.add_by_url(URL).await.unwrap();
        let r = svc.reader_prefs(e.id).await.unwrap();
        assert!(!r.custom);
        assert_eq!(r.prefs, ReaderPrefs::default());

        let r = svc
            .save_reader_prefs(
                e.id,
                Some(ReaderPrefs {
                    zoom: 250,
                    ..ReaderPrefs::default()
                }),
            )
            .await
            .unwrap();
        assert!(r.custom);
        assert_eq!(r.prefs.zoom, 100, "zoom limitado");

        let r = svc.save_reader_prefs(e.id, None).await.unwrap();
        assert!(!r.custom);
    }
}
