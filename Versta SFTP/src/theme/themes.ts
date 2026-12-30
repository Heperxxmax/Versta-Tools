import type { ThemeDefinition } from '../../shared/types';

/** Neutral black and warm, low-glare white palettes shared across the complete interface. */
export const themes: ThemeDefinition[] = [
  {
    id: 'black',
    label: 'Black',
    isDark: true,
    colors: {
      bg: '#000000',
      bgElevated: '#0c0c0c',
      bgPanel: '#141414',
      bgInput: '#0a0a0a',
      border: '#262626',
      borderStrong: '#3d3d3d',
      text: '#f7f7f7',
      textMuted: '#bdbdbd',
      accent: '#d9cebb',
      accentSecondary: '#c8bba6',
      accentText: '#0a0a0a',
      accentHover: '#e8dece',
      hover: '#1f1f1f',
      selection: '#2e2e2e',
      selectionRemote: '#2e2e2e',
      danger: '#f28b7f',
      success: '#a3c9a8',
      warning: '#d4b98a',
    },
  },
  {
    id: 'white',
    label: 'White',
    isDark: false,
    colors: {
      bg: '#efede7',
      bgElevated: '#f6f4ee',
      bgPanel: '#fcfaf5',
      bgInput: '#fffefa',
      border: '#ded9cf',
      borderStrong: '#c9c2b5',
      text: '#292720',
      textMuted: '#625e54',
      accent: '#75664d',
      accentSecondary: '#657254',
      accentText: '#fffdf8',
      accentHover: '#62553f',
      hover: '#e9e5dc',
      selection: '#e8e0d2',
      selectionRemote: '#e4e8dc',
      danger: '#a9544d',
      success: '#54724d',
      warning: '#896d3e',
    },
  },
];

// Map old saved choices to one of the two supported palettes.
const LEGACY_THEME_IDS: Record<string, string> = {
  midnight: 'black',
  graphite: 'black',
  plum: 'black',
  frost: 'black',
  indigo: 'black',
  slate: 'black',
  amber: 'black',
  lime: 'black',
  magenta: 'black',
  contrast: 'black',
  'termius-dark': 'black',
  dracula: 'black',
  nord: 'black',
  'tokyo-night': 'black',
  'one-dark': 'black',
  'gruvbox-dark': 'black',
  monokai: 'black',
  synthwave: 'black',
  'high-contrast': 'black',
  sand: 'white',
  light: 'white',
  cloud: 'white',
  'solarized-light': 'white',
  'github-light': 'white',
  daylight: 'white',
};

/** Resolves any stored id (current or legacy) to a supported theme. */
export function resolveThemeId(id: string): string {
  const mapped = LEGACY_THEME_IDS[id] ?? id;
  return themes.some((theme) => theme.id === mapped) ? mapped : 'black';
}

export function getTheme(id: string): ThemeDefinition {
  const resolved = resolveThemeId(id);
  return themes.find((theme) => theme.id === resolved) ?? themes[0];
}

export function themeVariables(theme: ThemeDefinition): Record<string, string> {
  return Object.fromEntries(Object.entries(theme.colors).map(([name, value]) => [
    `--color-${name.replace(/([a-z0-9])([A-Z])/g, '$1-$2').toLowerCase()}`,
    value,
  ]));
}
