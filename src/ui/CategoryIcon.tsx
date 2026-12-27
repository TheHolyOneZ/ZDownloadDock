import {
  AppWindow,
  Archive,
  BookOpen,
  Briefcase,
  Code,
  Database,
  FileText,
  FilmSlate,
  Folder,
  GameController,
  Heart,
  type Icon,
  ImageSquare,
  MusicNotes,
  Star,
} from '@phosphor-icons/react';

export const CATEGORY_ICONS: Record<string, Icon> = {
  folder: Folder,
  video: FilmSlate,
  music: MusicNotes,
  image: ImageSquare,
  document: FileText,
  archive: Archive,
  program: AppWindow,
  game: GameController,
  book: BookOpen,
  code: Code,
  work: Briefcase,
  data: Database,
  heart: Heart,
  star: Star,
};

export function CategoryIcon({ name, size = 17 }: { name: string; size?: number }) {
  const Sign = CATEGORY_ICONS[name] ?? Folder;
  return <Sign size={size} />;
}
