import { useEffect, useState } from "react";
import { Link, NavLink } from "react-router-dom";
import { SearchOverlay } from "./SearchOverlay";

const navClass = ({ isActive }: { isActive: boolean }) =>
  `rounded-md px-3 py-1.5 ${isActive ? "bg-panel-2 text-white" : "text-muted hover:text-white"}`;

/** Barra do topo. O campo de busca só abre a sobreposição; a página atual não muda. */
export function TopBar() {
  const [searchOpen, setSearchOpen] = useState(false);

  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const typing = e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement;
      if ((e.ctrlKey && e.key.toLowerCase() === "k") || (e.key === "/" && !typing)) {
        e.preventDefault();
        setSearchOpen(true);
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <>
      <header className="sticky top-0 z-40 grid grid-cols-[minmax(max-content,1fr)_minmax(0,40rem)_1fr] items-center gap-4 border-b border-line bg-bg/90 px-6 py-3 backdrop-blur">
        <div className="flex items-center gap-4">
        <Link to="/" className="shrink-0 text-lg font-semibold tracking-tight">
          <span className="text-accent">Nook</span>
        </Link>
        <nav className="flex shrink-0 gap-1 text-sm">
          {[
            ["/", "Início"],
            ["/listas", "Listas"],
          ].map(([to, label]) => (
            <NavLink key={to} to={to} end className={navClass}>
              {label}
            </NavLink>
          ))}
        </nav>
        </div>
        <button
          onClick={() => setSearchOpen(true)}
          className="flex w-full items-center justify-between rounded-lg border border-line bg-panel px-4 py-2 text-left text-sm text-muted hover:border-accent"
        >
          <span>Buscar na biblioteca ou colar a URL de um mangá…</span>
          <kbd className="rounded border border-line px-1.5 py-0.5 text-[10px]">Ctrl K</kbd>
        </button>
        <NavLink to="/configuracoes" end className={(s) => `justify-self-end text-sm ${navClass(s)}`}>
          Configurações
        </NavLink>
      </header>
      <SearchOverlay open={searchOpen} onClose={() => setSearchOpen(false)} />
    </>
  );
}
