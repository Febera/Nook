import { Link } from "react-router-dom";
import { formatChapter, LIST_NAMES, type LibraryEntry } from "../lib/api";
import { CachedImage } from "./CachedImage";

/** Card da biblioteca. `detail` troca a linha de baixo (ex.: o dado usado na ordenação). */
export function MangaCard({ entry, detail }: { entry: LibraryEntry; detail?: string }) {
  return (
    <Link to={`/manga/${entry.id}`} className="group block">
      <CachedImage
        url={entry.cover_url}
        alt={entry.title}
        className="aspect-[2/3] rounded-lg ring-1 ring-line transition group-hover:ring-accent"
      />
      <div className="mt-2 line-clamp-2 text-sm font-medium leading-snug group-hover:text-accent-2">{entry.title}</div>
      <div className="mt-0.5 text-xs text-muted">
        {detail ?? `Cap. ${formatChapter(entry.latest_chapter)} · ${LIST_NAMES[entry.list]}`}
      </div>
    </Link>
  );
}
