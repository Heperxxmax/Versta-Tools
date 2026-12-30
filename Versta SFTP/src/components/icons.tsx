import {
  ArrowDown,
  ArrowUp,
  ChevronDown,
  Clock3,
  Code2,
  Copy,
  Eye,
  File,
  FilePlus2,
  Film,
  FolderOpen,
  FolderPlus,
  Image,
  Info,
  ListChecks,
  Pencil,
  Plus,
  RefreshCw,
  Search,
  Settings2,
  ShieldCheck,
  Trash2,
  X,
  type LucideProps,
} from 'lucide-react';
import type { ComponentType } from 'react';

type IconProps = Pick<LucideProps, 'size' | 'className'>;

function icon(Component: ComponentType<LucideProps>, defaultSize = 15) {
  return function LucideIcon({ size = defaultSize, className }: IconProps) {
    return <Component size={size} className={className} strokeWidth={1.7} aria-hidden="true" />;
  };
}

export function IconFolder({ size = 20, className }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 20 20" fill="currentColor" className={className} aria-hidden="true">
      <path d="M3 3h4l2 2h7a2 2 0 0 1 2 2v3H1V5a2 2 0 0 1 2-2Z" fillOpacity=".64" />
      <rect x="1" y="7" width="18" height="10" rx="2" />
    </svg>
  );
}

export const IconFile = icon(File, 17);
export const IconImage = icon(Image, 17);
export const IconVideo = icon(Film, 17);
export const IconCode = icon(Code2, 17);
export const IconChevronDown = icon(ChevronDown, 10);
export const IconUp = icon(ArrowUp, 15);
export const IconDown = icon(ArrowDown, 15);
export const IconRefresh = icon(RefreshCw, 15);
export const IconRename = icon(Pencil, 15);
export const IconCopy = icon(Copy, 15);
export const IconInfo = icon(Info, 15);
export const IconNewFolder = icon(FolderPlus, 15);
export const IconNewFile = icon(FilePlus2, 15);
export const IconDelete = icon(Trash2, 15);
export const IconOpen = icon(FolderOpen, 15);
export const IconEye = icon(Eye, 15);
export const IconX = icon(X, 12);
export const IconShield = icon(ShieldCheck, 13);
export const IconClock = icon(Clock3, 13);
export const IconQueueList = icon(ListChecks, 15);
export const IconGear = icon(Settings2, 15);
export const IconSearch = icon(Search, 13);
export const IconPlus = icon(Plus, 13);
