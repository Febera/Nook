import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { HashRouter, Route, Routes, useLocation } from "react-router-dom";
import { TopBar } from "./components/TopBar";
import { Toasts } from "./components/Toasts";
import { HomePage } from "./pages/HomePage";
import { ListsPage } from "./pages/ListsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { useFullscreenKey } from "./lib/fullscreen";
import { useUpdateEvents } from "./lib/updates";
import { MangaPage } from "./pages/MangaPage";
import { ReaderPage } from "./pages/ReaderPage";
import "./index.css";

const queryClient = new QueryClient({
  defaultOptions: { queries: { staleTime: 30_000, retry: 1, refetchOnWindowFocus: false } },
});

/** O leitor ocupa a tela toda: sem a barra do app (ele tem a própria). */
function Shell() {
  const { pathname } = useLocation();
  const inReader = /\/ler\//.test(pathname);
  // Toda página nova abre no topo (a janela guarda a rolagem da tela anterior).
  React.useLayoutEffect(() => {
    window.scrollTo(0, 0);
  }, [pathname]);
  useFullscreenKey();
  useUpdateEvents();
  return (
    <>
      {!inReader && <TopBar />}
      <Routes>
        <Route path="/" element={<HomePage />} />
        <Route path="/listas" element={<ListsPage />} />
        <Route path="/configuracoes" element={<SettingsPage />} />
        <Route path="/manga/:id" element={<MangaPage />} />
        <Route path="/manga/:id/ler/:number" element={<ReaderPage />} />
      </Routes>
      <Toasts />
    </>
  );
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <QueryClientProvider client={queryClient}>
      <HashRouter>
        <Shell />
      </HashRouter>
    </QueryClientProvider>
  </React.StrictMode>,
);
