//! Configurações globais do app (página "Configurações").

use serde::{Deserialize, Serialize};

use crate::ReaderPrefs;

/// Tudo tem padrão: um JSON antigo, sem campos novos, continua válido.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    /// Padrão do leitor para mangás sem ajustes próprios.
    pub reader: ReaderPrefs,
    /// Setas ← → trocam de capítulo no leitor.
    pub shortcuts: bool,
    /// Quantas páginas do próximo capítulo baixar antes (0 = desligado).
    pub preload_images: u8,
    /// Tamanho máximo do cache de imagens.
    pub cache_limit_mb: u32,
    /// Notificação do Windows quando sai capítulo de algo em "Acompanhando".
    pub notifications: bool,
    /// Intervalo da verificação automática de capítulos novos.
    pub check_interval_minutes: u32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            reader: ReaderPrefs::default(),
            shortcuts: true,
            preload_images: 3,
            cache_limit_mb: 100,
            notifications: true,
            check_interval_minutes: 30,
        }
    }
}

impl AppSettings {
    pub const CACHE_MB: (u32, u32) = (50, 5000);
    pub const INTERVAL_MIN: (u32, u32) = (10, 24 * 60);
    pub const PRELOAD_MAX: u8 = 10;

    /// Corrige valores fora da faixa (vindos da interface ou de um JSON editado).
    #[must_use]
    pub fn sanitized(mut self) -> Self {
        self.reader = self.reader.sanitized();
        self.preload_images = self.preload_images.min(Self::PRELOAD_MAX);
        self.cache_limit_mb = self.cache_limit_mb.clamp(Self::CACHE_MB.0, Self::CACHE_MB.1);
        self.check_interval_minutes = self
            .check_interval_minutes
            .clamp(Self::INTERVAL_MIN.0, Self::INTERVAL_MIN.1);
        self
    }

    pub const fn cache_limit_bytes(&self) -> u64 {
        self.cache_limit_mb as u64 * 1024 * 1024
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_json_gets_defaults_and_values_are_clamped() {
        let s: AppSettings = serde_json::from_str(r#"{"shortcuts":false}"#).unwrap();
        assert!(!s.shortcuts);
        assert_eq!(s.cache_limit_mb, 100);
        let s = AppSettings {
            cache_limit_mb: 1,
            check_interval_minutes: 1,
            preload_images: 99,
            ..s
        }
        .sanitized();
        assert_eq!(
            (s.cache_limit_mb, s.check_interval_minutes, s.preload_images),
            (50, 10, 10)
        );
    }
}
